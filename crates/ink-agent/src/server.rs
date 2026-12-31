mod chat;
mod lint;
mod live;
mod reach;
mod verification;
pub(crate) use chat::Chat;
pub use chat::{ChatAccess, ChatCall, ChatGrant, DeclinedProposal, Proposal, ProposalReview};
pub use live::LivePreview;
pub use reach::{Addition, AdditionKind};
pub use verification::Verification;

use crate::naming::{self, Identity, Naming, Taken};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result};
use ink_model::{Batch, Camera, Command, Document, Point, Presence, Rect};
use ink_owner::{ExternalChange, Owner, Reading, Snapshot};
use ink_scene::film::Cancel;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::runtime::Runtime;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout, timeout_at};
use uuid::Uuid;

use crate::access::{self, Access, Level};
use crate::credit::Names;
use crate::receipts::Receipts;
use crate::reservations::{self, Reservations};
use crate::wire::{self, Fault, Hello, Outcome, PROTOCOL, Request, Response, Welcome};
use crate::{
    checks, comments, compare, direction, effects, export, film, guard, libraries, notes, pipe,
    read, scripts, shader_costs, shaders, space, systems, vectors,
};

const SESSION_NAMESPACE: Uuid = Uuid::from_u128(0x8d2c_51f7_3b0e_4c6a_9a41_6e0b_72d5_c913);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_WAIT: u64 = 50;
const MAX_CONCURRENT_READS: usize = 16;
const MAX_SELECTION: usize = 256;

/// Serves one document until dropped. Drop it outside async code, because stopping blocks briefly.
pub struct Server {
    host: Arc<Host>,
    pipe: String,
    stop: Arc<AtomicBool>,
    pump: Option<JoinHandle<()>>,
    runtime: Option<Runtime>,
}

impl Server {
    pub fn paused(&self) -> bool {
        self.host.access.paused(&self.host.owner)
    }

    pub fn set_naming(&self, next: Naming) {
        let mut sessions = self.host.sessions();
        let Sessions { members, naming } = &mut *sessions;
        if *naming == next {
            return;
        }
        let mut taken = Taken::default();
        let mut changed = Vec::new();
        for session in members.values_mut() {
            if session.identity.explicit(&next).is_some()
                && session.identity.explicit(&next) == session.identity.explicit(naming)
            {
                taken.add(&session.presence.name);
            } else {
                changed.push(session);
            }
        }
        changed.sort_by_key(|s| (s.identity.explicit(&next).is_none(), s.joined));
        for session in changed {
            self.host.update_name(session, &next, &taken);
            taken.add(&session.presence.name);
        }
        *naming = next;
    }

    pub fn rename(&self, id: &str, name: &str) {
        self.host.rename(id, name, false);
    }

    pub fn client_name(&self, id: &str) -> Option<String> {
        self.host
            .sessions()
            .members
            .get(id)
            .map(|s| s.identity.client.clone())
    }

    pub fn pipe(&self) -> &str {
        &self.pipe
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.host.access.close(&self.host.owner);
        self.host.revoke_chats();
        self.stop.store(true, Ordering::Relaxed);
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(1));
        }
        if let Some(pump) = self.pump.take() {
            let _ = pump.join();
        }
    }
}

/// Makes `owner`'s document available to `ink-mcp` for the current user.
///
/// `logical` groups owners that should be found together. Pass `"ink"` unless you need an
/// isolated group. Agents cannot write any other file; see [`serve_with`].
pub fn serve(owner: Owner, logical: &str) -> Result<Server> {
    serve_with(owner, logical, Access::default())
}

/// Like [`serve`], with the permissions in `access`. Changes to them apply immediately.
pub fn serve_with(owner: Owner, logical: &str, access: Access) -> Result<Server> {
    let name = pipe::unique(logical)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("ink-agent")
        .enable_all()
        .build()
        .context("could not start the agent runtime")?;
    let listener = {
        let _guard = runtime.enter();
        pipe::Listener::bind(&name).context("could not create the agent pipe")?
    };

    let (events, _) = broadcast::channel(256);
    let stop = Arc::new(AtomicBool::new(false));
    let changes = owner.subscribe();
    let host = Arc::new(Host {
        id: Uuid::new_v4().to_string(),
        owner,
        events,
        access,
        receipts: Receipts::default(),
        names: Names::default(),
        sessions: Mutex::default(),
        chats: Mutex::default(),
        previews: Mutex::default(),
        reservations: Mutex::default(),
    });
    let pump = std::thread::Builder::new()
        .name("ink-agent-events".into())
        .spawn({
            let (host, stop) = (host.clone(), stop.clone());
            move || {
                while !stop.load(Ordering::Relaxed) {
                    match changes.recv_timeout(Duration::from_millis(250)) {
                        Ok(change) => {
                            host.release_finished_requests();
                            host.redraw_live();
                            let _ = host.events.send(Event {
                                revision: change.revision,
                                change: read::describe(&host.owner, &host.names, &change),
                            });
                        }
                        Err(RecvTimeoutError::Timeout) => host.release_finished_requests(),
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    host.sweep();
                }
            }
        })?;
    runtime.spawn(accept(host.clone(), listener));
    Ok(Server {
        host,
        pipe: name,
        stop,
        pump: Some(pump),
        runtime: Some(runtime),
    })
}

async fn accept(host: Arc<Host>, mut listener: pipe::Listener) {
    loop {
        let pipe = listener.accept().await;
        tokio::spawn(connection(host.clone(), pipe));
    }
}

#[derive(Clone)]
struct Event {
    revision: u64,
    change: Value,
}

struct Host {
    id: String,
    owner: Owner,
    access: Access,
    receipts: Receipts,
    names: Names,
    events: broadcast::Sender<Event>,
    sessions: Mutex<Sessions>,
    chats: Mutex<HashMap<String, std::sync::Weak<Chat>>>,
    previews: Mutex<Vec<std::sync::Weak<chat::Placement>>>,
    /// Locked after `sessions`.
    reservations: Mutex<Reservations>,
}

#[derive(Default)]
struct Sessions {
    members: HashMap<String, Session>,
    naming: Naming,
}

struct Session {
    joined: Instant,
    identity: Identity,
    connections: usize,
    presence: Presence,
    /// Reassigning a named request to anyone should also release its previous holder.
    request_recipient: Option<String>,
}

impl Host {
    fn release_finished_requests(&self) {
        let mut sessions = self.sessions();
        let mut held = sessions
            .members
            .values_mut()
            .filter(|s| s.presence.request.is_some())
            .peekable();
        if held.peek().is_none() {
            return;
        }
        let snapshot = self.owner.snapshot();
        for session in held {
            let p = &mut session.presence;
            if !snapshot.document.comments.iter().any(|c| {
                Some(&c.id) == p.request.as_ref()
                    && (c.variation.is_none() || self.owner.variation_prefix(&p.session).is_some())
                    && c.request_to == session.request_recipient
                    && c.offered_to(&p.session)
                    && c.node_id
                        .as_deref()
                        .is_some_and(|id| snapshot.scene.get(id).is_some())
            }) {
                p.request = None;
                session.request_recipient = None;
                self.owner.present(p.clone());
            }
        }
    }

    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn claims(&self) -> MutexGuard<'_, Reservations> {
        self.reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `work` on the reservations that still hold, one caller at a time, and shows the result
    /// in everyone's presence.
    fn reservations<T>(&self, work: impl FnOnce(&mut Reservations, &Snapshot) -> T) -> T {
        let mut sessions = self.sessions();
        let mut claims = self.claims();
        let snapshot = self.owner.snapshot();
        claims.settle(&snapshot.document);
        let result = work(&mut claims, &snapshot);
        for (id, session) in sessions.members.iter_mut() {
            let reserved = claims.frames_of(id);
            if session.presence.reserved != reserved {
                session.presence.reserved = reserved;
                self.owner.present(session.presence.clone());
            }
        }
        result
    }

    /// Takes reservations off the canvas soon after they end.
    fn sweep(&self) {
        let idle = self.claims().is_empty();
        if !idle {
            self.reservations(|_, _| ());
        }
    }

    fn join(self: &Arc<Self>, hello: &Hello) -> Result<Member, Fault> {
        let epoch = self.access.generation(&self.owner);
        if epoch % 2 == 1 {
            return Err(paused());
        }
        let id = session_id(&hello.secret);
        let grant = if hello.secret.starts_with("chat:") {
            Some(self.chat(&id)?)
        } else {
            None
        };
        let mut sessions = self.sessions();
        if !sessions.members.contains_key(&id) {
            if grant.is_none() {
                self.access.join(&id);
            }
            let identity = Identity::new(hello);
            let name = sessions.naming.pick(&identity, &sessions.taken_except(&id));
            let presence = Presence {
                session: id.clone(),
                name,
                accepts_requests: grant.is_none(),
                ..Presence::default()
            };
            self.names.learn(&id, &presence.name);
            sessions.members.insert(
                id.clone(),
                Session {
                    joined: Instant::now(),
                    identity,
                    connections: 0,
                    presence,
                    request_recipient: None,
                },
            );
        }
        let session = sessions.members.get_mut(&id).expect("inserted above");
        session.connections += 1;
        self.owner.present(session.presence.clone());
        let (editor, chat) = match grant {
            Some(grant) if grant.edits() => (Some(grant), None),
            grant => (None, grant),
        };
        Ok(Member {
            epoch,
            owner: self.owner.clone(),
            verification: Arc::default(),
            captures: Arc::default(),
            host: self.clone(),
            session: id,
            chat,
            editor,
        })
    }
}

impl Sessions {
    fn taken_except(&self, id: &str) -> Taken {
        let mut taken = Taken::default();
        for (other, session) in &self.members {
            if other != id {
                taken.add(&session.presence.name);
            }
        }
        taken
    }
}

impl Host {
    fn rename(&self, id: &str, name: &str, by_agent: bool) -> bool {
        let mut sessions = self.sessions();
        if by_agent && !sessions.naming.allow_agent {
            return false;
        }
        let taken = sessions.taken_except(id);
        let Sessions { members, naming } = &mut *sessions;
        if let Some(session) = members.get_mut(id) {
            if by_agent {
                session.identity.chosen = naming::clean(name);
            } else {
                session.identity.manual = naming::clean(name);
            }
            self.update_name(session, naming, &taken);
        }
        true
    }

    fn update_name(&self, session: &mut Session, naming: &Naming, taken: &Taken) {
        let name = naming.pick(&session.identity, taken);
        let presence = &mut session.presence;
        if presence.name != name {
            presence.name = name;
            self.names.learn(&presence.session, &presence.name);
            self.owner.present(presence.clone());
        }
    }
}

#[derive(Clone)]
struct Member {
    epoch: u64,
    owner: Owner,
    verification: Arc<Mutex<Vec<Verification>>>,
    captures: Arc<read::Captures>,
    host: Arc<Host>,
    session: String,
    /// A chat that can only inspect or propose.
    chat: Option<Arc<Chat>>,
    /// The conversation of a chat that edits like other agents.
    editor: Option<Arc<Chat>>,
}

fn paused() -> Fault {
    Fault::new(
        "not_allowed",
        "Agent access to this design was paused. Wait for the user to resume it in Settings → Agents.",
    )
}

fn session_id(secret: &str) -> String {
    format!(
        "agent-{}",
        Uuid::new_v5(&SESSION_NAMESPACE, secret.as_bytes())
    )
}

impl Member {
    fn check_access(&self) -> Result<(), Fault> {
        if self.epoch % 2 == 1 || self.epoch != self.host.access.generation(&self.host.owner) {
            return Err(paused());
        }
        Ok(())
    }

    /// A pause withholds what was read. An edit that landed is still reported, or the agent would
    /// make it again.
    fn answer(&self, result: Result<Value, Fault>) -> Result<Value, Fault> {
        match result {
            Ok(value) if value["change"].is_object() => Ok(value),
            result => self.check_access().and(result),
        }
    }

    fn generation(&self) -> Value {
        json!([
            self.owner.edit_permit().map(|p| p.generation().to_string()),
            self.owner.request_prefix()
        ])
    }

    fn for_request(&self) -> Self {
        Self {
            epoch: self.host.access.generation(&self.host.owner),
            owner: self.host.access.for_member(&self.session, &self.host.owner),
            ..self.clone()
        }
    }

    fn owner(&self) -> &Owner {
        self.chat
            .as_ref()
            .and_then(|chat| chat.preview.as_ref().map(|(owner, _)| owner))
            .unwrap_or(&self.owner)
    }

    fn take_request(&self, request: Option<String>) -> Result<Value, Fault> {
        self.host.release_finished_requests();
        // Check and publish under the same lock as disconnect and other presence changes.
        let mut sessions = self.host.sessions();
        let owner = &self.host.owner;
        let snapshot = owner.snapshot();
        let mut variation = false;
        let recipient = if let Some(id) = &request {
            let comment = snapshot
                .document
                .comments
                .iter()
                .find(|c| &c.id == id)
                .ok_or_else(|| Fault::new("not_found", "this request no longer exists"))?;
            if !comment.offered_to(&self.session) {
                return Err(Fault::new("not_yours", "this request is not open to you"));
            }
            if !comment
                .node_id
                .as_deref()
                .is_some_and(|node| snapshot.scene.get(node).is_some())
            {
                return Err(Fault::new("not_found", "the requested layer is missing"));
            }
            if let Some(held) = sessions.members.values().map(|s| &s.presence).find(|p| {
                p.session != self.session
                    && p.request.as_ref() == Some(id)
                    && comment.offered_to(&p.session)
            }) {
                return Err(Fault::new(
                    "not_yours",
                    format!("{} took this request", held.name),
                ));
            }
            variation = comment.variation.is_some();
            comment.request_to.clone()
        } else {
            None
        };
        let session = sessions
            .members
            .get_mut(&self.session)
            .ok_or_else(|| Fault::new("not_allowed", "This session disconnected."))?;
        let presence = &mut session.presence;
        if request.is_some() && presence.request.is_some() && request != presence.request {
            return Err(Fault::new(
                "busy",
                "reply to or release your current request first",
            ));
        }
        let mut result = json!({});
        if variation && let Some(id) = &request {
            let allowed = self
                .owner
                .edit_permit()
                .filter(|permit| permit.variation().is_none_or(|assigned| assigned == id))
                .ok_or_else(|| {
                    Fault::new(
                        "not_allowed",
                        "Ask the designer to assign you this variation.",
                    )
                })?
                .clone();
            let prefix = owner
                .claim_variation(
                    presence,
                    id,
                    format!("ink-var:{}:", Uuid::new_v4().simple()),
                    allowed,
                )
                .ok_or_else(|| Fault::new("not_yours", "the variation changed, read it again"))?;
            result["request_id_prefix"] = json!(prefix);
        }
        presence.request = request;
        session.request_recipient = recipient;
        if !variation {
            owner.present(presence.clone());
        }
        result["presence"] = json!(owner.snapshot().presence);
        Ok(result)
    }

    fn present(&self, update: impl FnOnce(&mut Presence)) {
        let mut sessions = self.host.sessions();
        if let Some(session) = sessions.members.get_mut(&self.session) {
            let page = session.presence.page_id.clone();
            update(&mut session.presence);
            // A selection or cursor left over from another page would point at the wrong place.
            let snapshot = self.host.owner.snapshot();
            let presence = &mut session.presence;
            if presence.page_id != page {
                let on_page = |id: &String| {
                    let authored = id.split('/').next().unwrap_or(id);
                    snapshot.document.page_of(authored) == Some(presence.page_id.as_str())
                };
                presence.selection.retain(on_page);
            }
            presence.selection.retain(|id| exists(&snapshot, id));
            self.host.owner.present(presence.clone());
        }
    }

    fn presence(&self) -> Presence {
        self.host
            .sessions()
            .members
            .get(&self.session)
            .map(|session| session.presence.clone())
            .unwrap_or_default()
    }

    /// Moves the agent's cursor to the first of `ids` that has a place on the canvas.
    fn point_at<'a>(&self, snapshot: &Snapshot, ids: impl IntoIterator<Item = &'a String>) {
        let found = ids.into_iter().find_map(|id| {
            let bounds = snapshot.scene.get(id)?.bounds;
            let page = read::node_page(snapshot, id, None).ok()?;
            Some((page, center(bounds)))
        });
        if let Some((page, cursor)) = found {
            self.present(|presence| {
                presence.page_id = page;
                presence.cursor = Some(cursor);
            });
        }
    }

    /// Points at the layers this agent just read and tells the editor, so the user can see it.
    fn looked_at(&self, snapshot: &Snapshot, ids: Vec<String>) {
        let mut pages: Vec<(String, Vec<String>)> = vec![];
        for id in ids.into_iter().take(ink_script::MAX_READ) {
            // A dry run can also read layers that only it has.
            let Ok(page) = read::node_page(snapshot, &id, None) else {
                continue;
            };
            match pages.iter_mut().find(|(known, _)| *known == page) {
                Some((_, layers)) => layers.push(id),
                None => pages.push((page, vec![id])),
            }
        }
        // A read of several pages is no reason to leave the one the agent is on.
        let current = self.presence().page_id;
        let at = pages.iter().find(|(page, _)| *page == current);
        if let Some((_, layers)) = at.or(pages.first()) {
            self.point_at(snapshot, layers);
        }
        for (page_id, layers) in pages {
            self.host.owner.note_reading(Reading {
                session: self.session.clone(),
                page_id,
                revision: snapshot.document.revision,
                layers,
            });
        }
    }

    /// Runs a request that changes the document or a file, if the user lets this agent do that.
    /// A repeated request still gets its first result after the permission is gone.
    fn edit(
        &self,
        method: &str,
        params: Value,
        work: impl FnOnce(Value) -> Result<Value, Fault>,
    ) -> Result<Value, Fault> {
        self.once(method, params, |params| {
            access::check_edit(self.owner())?;
            self.watched(|| work(params))
        })
    }

    /// Runs an edit and warns if it changed something in a frame another agent reserved.
    fn watched(&self, work: impl FnOnce() -> Result<Value, Fault>) -> Result<Value, Fault> {
        let host = &self.host;
        let others = || {
            host.reservations(|claims, snapshot| {
                (claims.of_others(&self.session), snapshot.document.clone())
            })
        };
        let (mut frames, before) = others();
        let mut result = work()?;
        let Some(revision) = result["change"]["revision"].as_u64() else {
            return Ok(result);
        };
        // A script can run long enough for someone to reserve a frame meanwhile.
        frames.extend(others().0);
        let after = host.owner.snapshot();
        let mut changes = after.changes.iter();
        if let Some(change) = changes.find(|change| change.revision == revision) {
            let documents = [&*before, &*after.document];
            let warnings = reservations::overlaps(&frames, documents, change, &host.names);
            if !warnings.is_empty() {
                result["reservation_warnings"] = json!(warnings);
            }
        }
        Ok(result)
    }

    /// Runs a request that changes something at most once.
    fn once(
        &self,
        method: &str,
        params: Value,
        work: impl FnOnce(Value) -> Result<Value, Fault>,
    ) -> Result<Value, Fault> {
        let request_id = params["request_id"]
            .as_str()
            .ok_or_else(|| Fault::invalid("request_id is required"))?
            .to_owned();
        check_request_id(&request_id)?;
        let copy = params.clone();
        self.host
            .receipts
            .once(&self.session, &request_id, method, &params, self.owner.edit_permit(), || {
                let prefix = self.host.owner.variation_prefix(&self.session);
                if (prefix.is_some() || request_id.starts_with("ink-var:"))
                    && (!prefix.as_ref().is_some_and(|p| request_id.starts_with(p))
                        || !matches!(method, "apply" | "script" | "comment" | "path" | "icon" | "undo" | "redo" | "begin_task"))
                {
                    return Err(Fault::new("not_allowed", "Use the current variation request_id_prefix for edits and replies. Release the request before unrelated work."));
                }
                let mut value=work(copy)?;
                self.track(method,&mut value);
                Ok(value)
            })
    }
}

/// Detached workers must not extend a connection's lifetime.
struct Connection(Member);

impl Drop for Connection {
    fn drop(&mut self) {
        let member = &self.0;
        let mut sessions = member.host.sessions();
        if let Some(session) = sessions.members.get_mut(&member.session) {
            session.connections -= 1;
            if session.connections == 0 {
                sessions.members.remove(&member.session);
                member.host.claims().leave(&member.session);
                member.host.access.disconnect(
                    &member.session,
                    &member.host.owner,
                    member.chat.is_some() || member.editor.is_some(),
                );
                member.host.owner.disconnect(&member.session);
            }
        }
    }
}

type Output = mpsc::Sender<Vec<u8>>;

async fn connection(host: Arc<Host>, pipe: pipe::Incoming) {
    let (reader, mut writer) = tokio::io::split(pipe);
    let (output, mut queue) = mpsc::channel::<Vec<u8>>(64);
    let mut tasks = JoinSet::new();
    let writing = tokio::spawn(async move {
        while let Some(frame) = queue.recv().await {
            if writer.write_all(&frame).await.is_err() || writer.flush().await.is_err() {
                break;
            }
        }
    });
    converse(host, BufReader::new(reader), &output, &mut tasks).await;
    tasks.shutdown().await;
    drop(output);
    let abort = writing.abort_handle();
    if timeout(Duration::from_secs(1), writing).await.is_err() {
        abort.abort();
    }
}

async fn converse(
    host: Arc<Host>,
    mut reader: BufReader<tokio::io::ReadHalf<pipe::Incoming>>,
    output: &Output,
    tasks: &mut JoinSet<()>,
) {
    let mut line = Vec::new();
    let greeting = timeout(HELLO_TIMEOUT, wire::read_line(&mut reader, &mut line)).await;
    let Ok(Ok(Some(()))) = greeting else { return };
    let Ok(request) = serde_json::from_slice::<Request>(&line) else {
        return;
    };
    let connection = match greet(&host, &request) {
        Ok(member) => Connection(member),
        Err(fault) => {
            respond(output, request.id, Err(fault)).await;
            // Closing a pipe discards unread bytes, so let the client read this and leave first.
            let _ = timeout(HELLO_TIMEOUT, wire::read_line(&mut reader, &mut line)).await;
            return;
        }
    };
    let member = &connection.0;
    let document = member.owner().snapshot().document;
    let welcome = Welcome {
        host: host.id.clone(),
        session: member.session.clone(),
        document_id: document.id.clone(),
        revision: document.revision,
    };
    respond(
        output,
        request.id,
        member.check_access().map(|_| json!(welcome)),
    )
    .await;

    // Keep reading while a write waits on the engine. A disconnect drops the
    // connection guard even if a blocking worker hasn't returned.
    let (queue, mut requests) = mpsc::channel(1);
    let receive = async {
        while let Ok(Some(())) = wire::read_line(&mut reader, &mut line).await {
            let Ok(request) = serde_json::from_slice::<Request>(&line) else {
                return;
            };
            if queue.send((member.for_request(), request)).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = receive => {},
        () = dispatch(&host, &mut requests, output, tasks) => {},
    }
}

async fn dispatch(
    host: &Arc<Host>,
    requests: &mut mpsc::Receiver<(Member, Request)>,
    output: &Output,
    tasks: &mut JoinSet<()>,
) {
    let mut subscribed = false;
    while let Some((
        member,
        Request {
            id,
            method,
            mut params,
        },
    )) = requests.recv().await
    {
        while tasks.try_join_next().is_some() {}
        let (member, output) = (Arc::new(member), output.clone());
        if let Err(fault) = member.check_access() {
            respond(&output, id, Err(fault)).await;
            continue;
        }
        if let Some(expected) = params
            .as_object_mut()
            .and_then(|fields| fields.remove("_ink_generation"))
            && expected != member.generation()
        {
            respond(
                &output,
                id,
                Err(Fault::new(
                    "not_allowed",
                    "Access changed while this call was waiting. Check the document and try again.",
                )),
            )
            .await;
            continue;
        }
        match method.as_str() {
            "subscribe" if member.chat.is_some() => {
                // Scoped reads pull the granted view. Never stream the live tab into a preview.
                respond(&output, id, Ok(json!({}))).await;
            }
            "subscribe" if subscribed => {
                respond(&output, id, Err(Fault::invalid("already subscribed"))).await;
            }
            "subscribe" => match parse::<Subscribe>(params) {
                Ok(params) => {
                    subscribed = true;
                    let events = host.events.subscribe();
                    respond(&output, id, Ok(json!({}))).await;
                    tasks.spawn(forward(host.clone(), events, params.since, output));
                }
                Err(fault) => respond(&output, id, Err(fault)).await,
            },
            // Slow reads run beside later requests. Everything else keeps its order.
            "changes" | "capture" | "preview_frame" | "compare" | "svg" | "export" | "effect"
            | "motion" | "script" | "shader" | "shader_costs" | "library" | "lint" | "web_open"
            | "web_inspect" | "web_capture" => {
                if tasks.len() > MAX_CONCURRENT_READS {
                    let busy = Fault::new("busy", "too many reads are already running");
                    respond(&output, id, Err(busy)).await;
                    continue;
                }
                tasks.spawn(async move {
                    let request = member.clone();
                    let stop = film::Stop::default();
                    let cancel = stop.0.clone();
                    let result = if method.starts_with("web_") {
                        match member.chat.as_ref().or(member.editor.as_ref()) {
                            Some(chat) => chat.read_page(&method, params).await,
                            None => Err(chat::denied(
                                "Only Ink Chat can read a shared browser page.",
                            )),
                        }
                    } else if method == "changes" && member.chat.is_none() {
                        changes(&member, params).await
                    } else if method == "export" && member.chat.is_none() {
                        blocking(move || exported(&member, params, &cancel)).await
                    } else if method == "motion" && member.chat.is_none() {
                        blocking(move || checked(&member, params, &cancel)).await
                    } else {
                        blocking(move || call(&member, &method, params, &cancel)).await
                    };
                    respond(&output, id, request.answer(result)).await;
                });
            }
            _ => {
                let request = member.clone();
                let result =
                    blocking(move || call(&member, &method, params, &Cancel::default())).await;
                respond(&output, id, request.answer(result)).await;
            }
        }
    }
}

fn greet(host: &Arc<Host>, request: &Request) -> Result<Member, Fault> {
    if request.method != "hello" {
        return Err(Fault::invalid("the first request must be hello"));
    }
    let hello: Hello = parse(request.params.clone())?;
    if hello.protocol != PROTOCOL {
        return Err(Fault::new(
            "unsupported_protocol",
            format!("this owner speaks Ink protocol {PROTOCOL}; use the ink-mcp built with it"),
        ));
    }
    if hello.secret.len() < 32 {
        return Err(Fault::invalid("secret must be at least 32 characters"));
    }
    host.join(&hello)
}

async fn respond(output: &Output, id: u64, result: Result<Value, Fault>) {
    let outcome = match result {
        Ok(mut value) => {
            read::tidy(&mut value);
            Outcome::Result(value)
        }
        Err(mut fault) => {
            for conflict in &mut fault.conflicts {
                read::tidy(&mut conflict.conflict.current);
            }
            Outcome::Error(fault)
        }
    };
    let mut frame = wire::encode(&Response { id, outcome });
    if frame.len() > wire::MAX_FRAME {
        let outcome = Outcome::Error(Fault::new("too_large", "the result is larger than 64 MiB"));
        frame = wire::encode(&Response { id, outcome });
    }
    let _ = output.send(frame).await;
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Fault> + Send + 'static,
) -> Result<T, Fault> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| Err(Fault::new("internal", "the request failed inside Ink")))
}

fn parse<T: DeserializeOwned>(params: Value) -> Result<T, Fault> {
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(Fault::invalid)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subscribe {
    since: Option<u64>,
}

/// Replays what the client missed, then follows live commits.
async fn forward(
    host: Arc<Host>,
    mut events: broadcast::Receiver<Event>,
    since: Option<u64>,
    output: Output,
) {
    let mut sent = match since {
        Some(since) => match replay(&host, since, &output).await {
            Some(revision) => revision,
            None => return,
        },
        None => host.owner.revision(),
    };
    loop {
        match events.recv().await {
            Ok(event) if event.revision <= sent => {}
            Ok(event) => {
                if host.access.paused(&host.owner) {
                    continue;
                }
                if event.revision != sent + 1 {
                    let Some(revision) = replay(&host, sent, &output).await else {
                        return;
                    };
                    sent = revision;
                    continue;
                }
                sent = event.revision;
                let mut frame = json!({ "event": "change", "change": event.change });
                read::tidy(&mut frame);
                if output.send(wire::encode(&frame)).await.is_err() {
                    return;
                }
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                match replay(&host, sent, &output).await {
                    Some(revision) => sent = revision,
                    None => return,
                }
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

async fn replay(host: &Host, since: u64, output: &Output) -> Option<u64> {
    let epoch = host.access.generation(&host.owner);
    if epoch % 2 == 1 {
        return Some(since);
    }
    let result = read::changes(&host.owner, &host.names, since).ok()?;
    let revision = result["revision"].as_u64()?;
    let frames = match result["changes"].as_array() {
        Some(changes) => changes
            .iter()
            .map(|change| json!({ "event": "change", "change": change }))
            .collect(),
        None => vec![json!({ "event": "reset", "revision": revision })],
    };
    for mut frame in frames {
        if epoch != host.access.generation(&host.owner) {
            return Some(since);
        }
        read::tidy(&mut frame);
        output.send(wire::encode(&frame)).await.ok()?;
    }
    Some(revision)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    since: u64,
    #[serde(default)]
    wait_seconds: u64,
}

async fn changes(member: &Arc<Member>, params: Value) -> Result<Value, Fault> {
    let params: Changes = parse(params)?;
    let host = &member.host;
    let deadline = Instant::now() + Duration::from_secs(params.wait_seconds.min(MAX_WAIT));
    let mut events = host.events.subscribe();
    while host.owner.revision() == params.since {
        match timeout_at(deadline, events.recv()).await {
            Ok(Err(broadcast::error::RecvError::Closed)) | Err(_) => break,
            Ok(_) => {}
        }
    }
    let member = member.clone();
    blocking(move || {
        let owner = &member.host.owner;
        let mut result = read::changes(owner, &member.host.names, params.since)?;
        mention_notes(&mut result, &owner.snapshot(), &member);
        Ok(result)
    })
    .await
}

fn mention_notes(result: &mut Value, snapshot: &Snapshot, member: &Member) {
    let session = &member.session;
    let requests = comments::waiting(snapshot, session, member.owner.edit_permit());
    if requests > 0 {
        result["requests_waiting"] = json!(requests);
    }
    let waiting = notes::waiting(snapshot, session);
    if waiting > 0 {
        result["notes_waiting"] = json!(waiting);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Apply {
    page_id: Option<String>,
    task_id: Option<String>,
    base_revision: u64,
    request_id: String,
    #[serde(default)]
    label: String,
    commands: Vec<Value>,
    direction: Option<direction::Direction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    request_id: String,
    target: Option<u64>,
    task_id: Option<String>,
    base_revision: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BeginTask {
    request_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskPreview {
    task_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Present {
    reviewed: Option<verification::Review>,
    #[serde(default, deserialize_with = "given")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    request: Option<Option<String>>,
    page_id: Option<String>,
    selection: Option<Vec<String>>,
    camera: Option<Camera>,
    /// The outer level says whether it was given. Null hides the cursor.
    #[serde(default, deserialize_with = "given")]
    cursor: Option<Option<Point>>,
}

fn given<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    value: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(value).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveCopy {
    #[serde(rename = "request_id")]
    _request_id: String,
    folder: String,
    file_name: String,
}

#[derive(Deserialize)]
struct CommentEdit {
    request_id: String,
    #[serde(flatten)]
    edit: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentInfo {
    page_id: Option<String>,
    focus: Option<String>,
    #[serde(default)]
    include_outline: bool,
    #[serde(default)]
    summary: bool,
}

fn call(member: &Member, method: &str, params: Value, cancel: &Cancel) -> Result<Value, Fault> {
    member.check_access()?;
    if let Some(chat) = &member.chat {
        return chat.call(member, method, params, cancel);
    }
    logged(member, method, params, |params| {
        direct(member, method, params, cancel)
    })
}

/// Shows the call in the conversation of a chat that can edit, and refuses it once that stopped.
fn logged(
    member: &Member,
    method: &str,
    params: Value,
    run: impl FnOnce(Value) -> Result<Value, Fault>,
) -> Result<Value, Fault> {
    let Some(chat) = &member.editor else {
        return run(params);
    };
    if !chat.has_grant() {
        return Err(chat::denied(chat::EXPIRED));
    }
    let call = chat::Call::new(method, &params);
    let result = run(params);
    chat.record(call, &result)?;
    result
}

fn tracked(member: &Member, method: &str, params: Value, cancel: &Cancel) -> Result<Value, Fault> {
    let mut value = perform(member, method, params, cancel)?;
    if matches!(method, "document" | "capture" | "lint") {
        member.track(method, &mut value);
    }
    Ok(value)
}

fn direct(member: &Member, method: &str, params: Value, cancel: &Cancel) -> Result<Value, Fault> {
    tracked(member, method, params, cancel).map_err(|mut fault| {
        if !fault.conflicts.is_empty() {
            let host = &member.host;
            let snapshot = host.owner.snapshot();
            host.names.explain(&mut fault, &snapshot, &member.session);
            guard::hide_sources(&mut fault);
        }
        fault
    })
}

fn exported(member: &Member, params: Value, cancel: &Cancel) -> Result<Value, Fault> {
    logged(member, "export", params, |params| {
        let snapshot = member.owner().snapshot();
        let drawn = named(&snapshot, &params);
        let result = export::export(&snapshot, parse(params)?, cancel)?;
        member.looked_at(&snapshot, drawn);
        Ok(result)
    })
}

fn checked(member: &Member, params: Value, cancel: &Cancel) -> Result<Value, Fault> {
    logged(member, "motion", params, |params| {
        let snapshot = member.owner().snapshot();
        let drawn = named(&snapshot, &params);
        let result = checks::check(&snapshot, parse(params)?, cancel)?;
        member.looked_at(&snapshot, drawn);
        Ok(result)
    })
}

fn perform(member: &Member, method: &str, params: Value, cancel: &Cancel) -> Result<Value, Fault> {
    let owner = member.owner();
    match method {
        "edit_generation" => {
            access::check_edit(owner)?;
            Ok(member.generation())
        }
        "document" => {
            let options: DocumentInfo = parse(params)?;
            let snapshot = owner.snapshot();
            if options.summary {
                let mut info = read::summary(&snapshot, file_name(owner).as_deref());
                if let Some(chat) = member.chat.as_ref().or(member.editor.as_ref()) {
                    info["shared_web_page"] = json!(chat.browser().is_some());
                }
                if member.chat.is_none() {
                    mention_notes(&mut info, &snapshot, member);
                }
                return Ok(info);
            }
            let mut info = if let Some(id) = &options.focus {
                read::focus(&snapshot, id, options.page_id.as_deref(), &member.session)?
            } else {
                let mut info = read::document(&snapshot, file_name(owner).as_deref());
                if options.include_outline {
                    let page =
                        options
                            .page_id
                            .or_else(|| match snapshot.document.pages.as_slice() {
                                [only] => Some(only.id.clone()),
                                _ => None,
                            });
                    if let Some(page) = page {
                        info["outline_tree"] = read::inspect(
                            &snapshot,
                            read::Inspect::of(Some(page), None, Some(1), Some(400)),
                        )?;
                    }
                }
                info["directions"] = json!(direction::list(&snapshot.document));
                info["design_guidance"] = json!(direction::guidance(&snapshot.document));
                info
            };
            info["your_session"] = json!(member.session);
            if let Some(grant) = member
                .host
                .access
                .grant(&member.session, &member.host.owner)
            {
                info["edit_access"] = json!({
                    "variation": grant.variation,
                    "active": grant.active,
                    "remaining_seconds": grant.remaining.map(|time| time.as_secs()),
                });
            }
            if let Some(chat) = &member.chat {
                info["you_can"] = json!(
                    chat.description(
                        member
                            .host
                            .access
                            .level_for(&member.session, &member.host.owner)
                    )
                );
                return Ok(info);
            }
            if let Some(prefix) = owner.variation_prefix(&member.session) {
                info["request_id_prefix"] = json!(prefix);
            }
            info["you_can"] = json!(match member.host.access.level_for(&member.session, owner) {
                Level::Edit => "edit",
                Level::Review => "review",
            });
            if options.focus.is_some() {
                return Ok(info);
            }
            info["copy_folders"] = json!(member.host.access.aliases());
            info["reservations"] = json!(reserved(member));
            let files = member.host.access.library_files().into_iter();
            info["library_files"] = files
                .map(|file| json!({ "file": file.id, "name": file.name }))
                .collect();
            mention_notes(&mut info, &snapshot, member);
            Ok(info)
        }
        "inspect" => {
            let snapshot = owner.snapshot();
            let params: read::Inspect = parse(params)?;
            // get_state lists a page this way each time an agent looks around.
            let outline = params.node_ids.is_empty() && params.depth <= 1;
            let result = read::inspect(&snapshot, params)?;
            if !outline {
                member.looked_at(&snapshot, ids(&result["nodes"]));
            }
            Ok(result)
        }
        "read_frame" | "preview_frame" => {
            let snapshot = owner.snapshot();
            let result = if method == "read_frame" {
                read::frame::read(&snapshot, parse(params)?)?
            } else {
                read::frame::preview(&snapshot, &member.session, parse(params)?)?
            };
            if let Some(id) = result["node_id"].as_str() {
                member.looked_at(&snapshot, vec![id.to_owned()]);
            }
            Ok(result)
        }
        "find" => {
            let snapshot = owner.snapshot();
            let result = read::find(&snapshot, parse(params)?)?;
            member.looked_at(&snapshot, ids(&result["nodes"]));
            Ok(result)
        }
        "space" => space::find(&owner.snapshot(), parse(params)?),
        "capture" => {
            let snapshot = owner.snapshot();
            let query = params.get("query").is_some();
            let check_revision =
                query || params["numbered"] == true || params.get("responsive").is_some();
            let named =
                (!query && params["user_selection"] != true).then(|| named(&snapshot, &params));
            let editor =
                (member.chat.is_none() && (query || params["numbered"] == true)).then_some(owner);
            let result =
                member
                    .captures
                    .run(&snapshot, params, &snapshot.document, None, editor)?;
            if check_revision && !Arc::ptr_eq(&owner.snapshot().document, &snapshot.document) {
                return Err(read::stale());
            }
            if query {
                return Ok(result);
            }
            let drawn = named.unwrap_or_else(|| captured(&result));
            member.looked_at(&snapshot, drawn);
            Ok(result)
        }
        "compare" => {
            let snapshot = owner.snapshot();
            let params: compare::Compare = parse(params)?;
            let drawn = vec![params.node_id.clone()];
            let result = compare::compare(&snapshot, params)?;
            member.looked_at(&snapshot, drawn);
            Ok(result)
        }
        "export" => exported(member, params, &Cancel::default()),
        "motion" => checked(member, params, &Cancel::default()),
        "lint" => lint::run(member, parse(params)?, cancel),
        "css" => {
            parse::<Empty>(params)?;
            Ok(systems::css(&owner.snapshot()))
        }
        "tokens" => {
            parse::<Empty>(params)?;
            Ok(systems::tokens(&owner.snapshot()))
        }
        "components" => systems::components(&owner.snapshot(), parse(params)?),
        "uses" => systems::uses(&owner.snapshot(), &parse(params)?),
        "design" => member.edit(method, params, |params| {
            let (change, report) = systems::edit(owner, &member.session, parse(params)?)?;
            Ok(reported(member, &change, report))
        }),
        "libraries" => {
            parse::<Empty>(params)?;
            Ok(libraries::list(owner, &member.host.access))
        }
        "library" => libraries::review(owner, &member.host.access, &parse(params)?),
        "update_library" => member.edit(method, params, |params| {
            let access = &member.host.access;
            let (change, report) =
                libraries::update(owner, access, &member.session, parse(params)?)?;
            Ok(reported(member, &change, report))
        }),
        "svg" => {
            let snapshot = owner.snapshot();
            let drawn = named(&snapshot, &params);
            let result = read::svg(&snapshot, parse(params)?)?;
            member.looked_at(&snapshot, drawn);
            Ok(result)
        }
        "notes" => notes::list(&owner.snapshot(), &member.session, parse(params)?),
        "comments" => comments::list(
            &owner.snapshot(),
            &member.session,
            parse(params)?,
            member.owner.edit_permit(),
        ),
        "comment" => member.once(method, params, |params| {
            let CommentEdit { request_id, edit } = parse(params)?;
            let owner = if request_id.starts_with("ink-var:") {
                owner
            } else {
                &member.host.owner
            };
            let (change, comment) =
                comments::edit(owner, &member.presence(), &request_id, &parse(edit)?)?;
            member.host.release_finished_requests();
            let position: Option<Point> =
                serde_json::from_value(comment["comment"]["position"].clone()).unwrap_or_default();
            if let Some(cursor) = position {
                member.present(|presence| {
                    presence.page_id = change.page_id.clone();
                    presence.cursor = Some(cursor);
                });
            }
            let mut result = receipt(member, &change);
            result["comment"] = comment["comment"].clone();
            result["comment_id"] = comment["id"].clone();
            Ok(result)
        }),
        "apply" if member.chat.is_some() => {
            member.once(method, params, |params| apply(member, parse(params)?))
        }
        "apply" => member.edit(method, params, |params| apply(member, parse(params)?)),
        "path" => member.edit(method, params, |params| {
            let change = vectors::edit_path(owner, &member.session, parse(params)?)?;
            Ok(committed(member, &change))
        }),
        "icons" => vectors::search_icons(parse(params)?),
        "icon" => member.edit(method, params, |params| {
            let change = vectors::insert_icon(owner, &member.session, parse(params)?)?;
            Ok(committed(member, &change))
        }),
        "scripts" => scripts::list(parse(params)?),
        "shader" => shaders::check(&owner.snapshot().document, parse(params)?),
        "shader_costs" => {
            let snapshot = owner.snapshot();
            let read = named(&snapshot, &params);
            let result = shader_costs::list(&snapshot, &parse(params)?)?;
            member.looked_at(&snapshot, read);
            Ok(result)
        }
        "effect" => {
            let snapshot = owner.snapshot();
            let id = params["node_id"].as_str().map(str::to_owned);
            let result = effects::export(&snapshot, parse(params)?)?;
            member.looked_at(&snapshot, Vec::from_iter(id));
            Ok(result)
        }
        "script" => {
            let source = params["source"].as_str().map(str::to_owned);
            let result = run_script(member, method, params);
            // The program has its own result now, so what was drawn while it was written goes.
            let waits = matches!(&result, Err(fault) if fault.code == scripts::PENDING);
            if let (Some(chat), Some(source), false) = (
                member.chat.as_ref().or(member.editor.as_ref()),
                source,
                waits,
            ) {
                chat.live_ran(&source);
            }
            result
        }
        "begin_task" => member.edit(method, params, |params| {
            let BeginTask { request_id } = parse(params)?;
            let id = owner.begin_task(&member.session, &request_id)?;
            Ok(json!({ "task_id": id }))
        }),
        "task_preview" => {
            let TaskPreview { task_id } = parse(params)?;
            Ok(json!(owner.task_preview(&task_id, &member.session)?))
        }
        "undo" | "redo" => member.edit(method, params, |params| {
            let History {
                request_id,
                target,
                task_id,
                base_revision,
            } = parse(params)?;
            let change = if let Some(id) = task_id {
                if target.is_some() {
                    return Err(Fault::invalid("Choose either task_id or target"));
                }
                let base = base_revision.ok_or_else(|| {
                    Fault::invalid("Use the revision from task_preview as base_revision")
                })?;
                let action = if method == "undo" {
                    ink_engine::TaskAction::Undo
                } else {
                    ink_engine::TaskAction::Redo
                };
                owner.replay_task(&member.session, &request_id, &id, base, action, false)
            } else if method == "undo" {
                owner.undo(&member.session, &request_id, target, false)
            } else {
                owner.redo(&member.session, &request_id, target, false)
            }?;
            Ok(committed(member, &change))
        }),
        "present" => present(member, parse(params)?),
        "reservations" => {
            parse::<Empty>(params)?;
            Ok(json!({ "reservations": reserved(member) }))
        }
        "reserve" => {
            access::check_document(owner)?;
            let (names, params) = (&member.host.names, parse(params)?);
            member.host.reservations(|claims, snapshot| {
                access::check_document(owner)?;
                claims.reserve(snapshot, names, &member.session, params)
            })
        }
        "renew" => {
            access::check_document(owner)?;
            let (names, params) = (&member.host.names, parse(params)?);
            member.host.reservations(|claims, snapshot| {
                access::check_document(owner)?;
                claims.renew(snapshot, names, &member.session, params)
            })
        }
        "release" => {
            let params = parse(params)?;
            member
                .host
                .reservations(|claims, _| claims.release(&member.session, params))
        }
        "save" => {
            parse::<Empty>(params)?;
            if owner.variation_prefix(&member.session).is_some() {
                return Err(Fault::new(
                    "not_allowed",
                    "release the variation before saving",
                ));
            }
            access::check_document(owner)?;
            let Some(file) = file_name(owner) else {
                return Err(Fault::new(
                    "no_file",
                    "this document has no file yet; ask the user to save it from Ink first",
                ));
            };
            let revision = owner.save_revision().map_err(|error| {
                if let Some(change) = error.downcast_ref::<ExternalChange>() {
                    let what = if change.missing {
                        "was moved or deleted"
                    } else {
                        "was changed"
                    };
                    return Fault::new(
                        "file_changed",
                        format!("'{file}' {what} outside Ink; the user has to choose in Ink what to keep"),
                    );
                }
                // The details can include the file's location, which agents must not see.
                eprintln!("ink-agent: could not save: {error:#}");
                Fault::new(
                    "save_failed",
                    "Ink could not write the file; ask the user to save it from Ink",
                )
            })?;
            Ok(json!({ "file": file, "saved_revision": revision }))
        }
        "save_copy" => member.edit(method, params, |params| {
            let SaveCopy {
                folder, file_name, ..
            } = parse(params)?;
            access::save_copy(owner, &member.host.access, &folder, &file_name)
        }),
        _ => Err(Fault::new(
            "unknown_method",
            format!("unknown method '{method}'"),
        )),
    }
}

fn reserved(member: &Member) -> Vec<Value> {
    let host = &member.host;
    host.reservations(|claims, snapshot| claims.list(snapshot, &host.names, &member.session))
}

/// The layers an answer lists.
fn ids(nodes: &Value) -> Vec<String> {
    let nodes = nodes.as_array().into_iter().flatten();
    nodes
        .filter_map(|node| Some(node["id"].as_str()?.to_owned()))
        .collect()
}

fn captured(result: &Value) -> Vec<String> {
    let captures = result["captures"].as_array().into_iter().flatten();
    captures
        .filter_map(|capture| Some(capture["node_id"].as_str()?.to_owned()))
        .collect()
}

/// The layers a request to draw names, or the top level of what it draws without any.
fn named(snapshot: &Snapshot, params: &Value) -> Vec<String> {
    let several = params["node_ids"].as_array().into_iter().flatten();
    let named: Vec<_> = several
        .chain([&params["node_id"]])
        .filter_map(|id| Some(id.as_str()?.to_owned()))
        .collect();
    if !named.is_empty() {
        return named;
    }
    let document = &snapshot.document;
    let page = params["page_id"].as_str();
    let on_page = |id: &&String| {
        let node = document.nodes.get(*id);
        node.is_some_and(|node| page.is_none_or(|page| node.page_id == page))
    };
    document.roots.iter().filter(on_page).cloned().collect()
}

fn run_script(member: &Member, method: &str, params: Value) -> Result<Value, Fault> {
    // A dry run commits nothing, and its preview is too large to keep for a retry.
    if params["dry_run"] == true {
        check_request_id(params["request_id"].as_str().unwrap_or_default())?;
        return script(member, params);
    }
    if member.chat.is_some() {
        return member.once(method, params, |params| script(member, params));
    }
    member.once(method, params, |mut params| {
        // The agent decided on what it saw before it began to write. What the user changed in
        // the same layers since is a conflict, not something to write over.
        if params["base_revision"].is_null()
            && let Some(started) = member
                .editor
                .as_ref()
                .and_then(|chat| chat.live_started(params["source"].as_str().unwrap_or_default()))
        {
            params["base_revision"] = json!(started);
        }
        member.watched(|| script(member, params))
    })
}

fn script(member: &Member, params: Value) -> Result<Value, Fault> {
    let owner = member.owner();
    let generation = member.generation();
    let scripts::Ran {
        change,
        selection,
        read,
        mut result,
        direction,
    } = scripts::run(owner, &member.session, member.chat.as_ref(), parse(params)?)?;
    if result["after"]
        .as_array()
        .is_some_and(|calls| !calls.is_empty())
    {
        result["_ink_generation"] = generation;
    }
    if let Some(change) = change {
        // Reads on the way to an edit would only distract from it.
        let commit = committed(member, &change);
        result["change"] = commit["change"].clone();
        record_direction(member, &mut result, direction);
    } else {
        member.looked_at(&owner.snapshot(), read);
    }
    if let Some(selection) = selection {
        let snapshot = owner.snapshot();
        member.point_at(&snapshot, &selection);
        member.present(|presence| {
            presence.selection = selection.into_iter().take(MAX_SELECTION).collect();
        });
    }
    result["current_revision"] = json!(owner.revision());
    Ok(result)
}

fn present(member: &Member, params: Present) -> Result<Value, Fault> {
    let owner = &member.host.owner;
    let snapshot = owner.snapshot();
    let Present {
        reviewed,
        name,
        request,
        page_id,
        selection,
        camera,
        cursor,
    } = params;
    if let Some(review) = reviewed {
        if name.is_some()
            || request.is_some()
            || page_id.is_some()
            || selection.is_some()
            || camera.is_some()
            || cursor.is_some()
        {
            return Err(Fault::invalid(
                "Send reviewed separately from other presence fields.",
            ));
        }
        return member.reviewed(review);
    }
    if let Some(name) = name {
        if request.is_some()
            || page_id.is_some()
            || selection.is_some()
            || camera.is_some()
            || cursor.is_some()
        {
            return Err(Fault::invalid(
                "set name separately from other presence fields",
            ));
        }
        if !member
            .host
            .rename(&member.session, name.as_deref().unwrap_or_default(), true)
        {
            return Err(Fault::new(
                "not_allowed",
                "Agent naming is disabled in Settings",
            ));
        }
        return Ok(json!({ "presence": owner.snapshot().presence }));
    }
    if let Some(request) = request {
        if page_id.is_some() || selection.is_some() || camera.is_some() || cursor.is_some() {
            return Err(Fault::invalid(
                "set request separately from other presence fields",
            ));
        }
        return member.take_request(request);
    }
    let page = match selection.as_deref().unwrap_or_default() {
        [] => read::resolve_page(&snapshot.document, page_id.as_deref())?,
        ids => {
            if ids.len() > MAX_SELECTION {
                return Err(Fault::invalid(format!(
                    "selection is limited to {MAX_SELECTION} nodes"
                )));
            }
            let page = read::node_page(&snapshot, &ids[0], page_id.as_deref())?;
            for id in ids {
                read::node_page(&snapshot, id, Some(&page))?;
            }
            page
        }
    };
    if camera
        .is_some_and(|c| !(c.x.is_finite() && c.y.is_finite() && c.zoom.is_finite() && c.zoom > 0.))
    {
        return Err(Fault::invalid("camera zoom must be greater than 0"));
    }
    if cursor
        .flatten()
        .is_some_and(|point| !(point.x.abs() <= 10_000_000. && point.y.abs() <= 10_000_000.))
    {
        return Err(Fault::invalid("the cursor is outside the canvas"));
    }
    if cursor.is_none()
        && let Some(ids) = &selection
    {
        member.point_at(&snapshot, ids);
    }
    member.present(|presence| {
        if presence.page_id != page {
            presence.page_id = page;
            presence.cursor = None;
        }
        if let Some(selection) = selection {
            presence.selection = selection;
        }
        if let Some(camera) = camera {
            presence.camera = camera;
        }
        if let Some(cursor) = cursor {
            presence.cursor = cursor;
        }
    });
    Ok(json!({ "presence": owner.snapshot().presence }))
}

fn apply(member: &Member, params: Apply) -> Result<Value, Fault> {
    if params.commands.is_empty() {
        return Err(Fault::invalid("commands must not be empty"));
    }
    let commands = params
        .commands
        .into_iter()
        .enumerate()
        .map(|(index, command)| {
            serde_json::from_value::<Command>(command)
                .map_err(|error| Fault::invalid(format!("Command {}: {error}", index + 1)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let owner = member.owner();
    let snapshot = owner.snapshot();
    let page = batch_page(&snapshot.document, &commands, params.page_id.as_deref())?;
    guard::check(&snapshot.document, &member.session, &commands)?;
    if let Some(chat) = &member.chat {
        // A chat that cannot edit hears that, not that its direction is missing.
        chat.check_script(&commands, &[])?;
        access::check_document(owner)?;
    }
    let kept = direction::check(&snapshot.document, &commands, params.direction.as_ref())?;
    let batch = Batch {
        author: member.session.clone(),
        request_id: params.request_id,
        base_revision: params.base_revision,
        label: params.label,
        commands,
    };
    if let Some(chat) = &member.chat {
        let (proposal, _) = chat.stage(owner, &snapshot.document, &page, batch, None)?;
        return Ok(json!({"proposal":chat.direct(proposal, kept), "committed":false}));
    }
    let (change, _) = owner.apply_in_task(&page, batch, params.task_id.as_deref())?;
    let mut result = committed(member, &change);
    record_direction(member, &mut result, kept);
    Ok(result)
}

/// Pins the direction of a new design that was just committed.
fn record_direction(member: &Member, result: &mut Value, kept: Option<direction::Kept>) {
    if let Some(kept) = kept {
        let name = member.presence().name;
        result["direction"] = direction::record(member.owner(), &member.session, &name, kept);
        result["current_revision"] = json!(member.owner().revision());
    }
}

/// The page a batch is for. It may be one the batch creates.
fn batch_page(
    document: &Document,
    commands: &[Command],
    page: Option<&str>,
) -> Result<String, Fault> {
    let created = |page: &str| {
        commands.iter().any(|command| match command {
            Command::CreatePage { id, .. } => id == page,
            Command::DuplicatePage { new_id, .. } => new_id == page,
            _ => false,
        })
    };
    if let Some(page) = page.filter(|page| created(page)) {
        return Ok(page.into());
    }
    // Commands about pages or the document name what they change themselves.
    let mut target = None;
    let about_document = commands.iter().all(|command| {
        let named = match command {
            Command::CreatePage { id, .. }
            | Command::DuplicatePage { new_id: id, .. }
            | Command::RenamePage { id, .. }
            | Command::ReorderPage { id, .. } => Some(id),
            Command::DeletePage { .. }
            | Command::SetDocument { .. }
            | Command::DocumentScope
            | Command::PutAsset { .. } => None,
            _ => return false,
        };
        target = target.or(named);
        true
    });
    if page.is_none() && about_document {
        let remains = |page: &&ink_model::Page| {
            !commands
                .iter()
                .any(|command| matches!(command, Command::DeletePage { id } if *id == page.id))
        };
        return target
            .or_else(|| Some(&document.pages.iter().find(remains)?.id))
            .cloned()
            .ok_or_else(|| Fault::new("rejected", "a document needs at least one page"));
    }
    read::resolve_page(document, page)
}

/// Reports a commit and shows the edited layers as the agent's selection.
fn committed(member: &Member, change: &ink_model::Change) -> Value {
    let owner = &member.host.owner;
    let snapshot = owner.snapshot();
    let page = change.page_id.as_str();
    let pages = read::pages(&snapshot.document);
    let selection: Vec<_> = change
        .affected
        .iter()
        .filter(|id| snapshot.document.nodes.contains_key(*id))
        .filter(|id| pages.get(id.as_str()) == Some(&page))
        .take(MAX_SELECTION)
        .cloned()
        .collect();
    let cursor = selection
        .iter()
        .find_map(|id| Some(center(snapshot.scene.get(id)?.bounds)));
    if snapshot.document.has_page(page) {
        member.present(|presence| {
            presence.page_id = page.into();
            presence.selection = selection;
            presence.cursor = cursor.or(presence.cursor);
        });
    }
    receipt(member, change)
}

/// A commit with what the operation has to say about it.
fn reported(member: &Member, change: &ink_model::Change, report: Map<String, Value>) -> Value {
    let mut result = committed(member, change);
    for (key, value) in report {
        result[key] = value;
    }
    result
}

fn receipt(member: &Member, change: &ink_model::Change) -> Value {
    let host = &member.host;
    json!({
        "change": read::describe(&host.owner, &host.names, change),
        "current_revision": host.owner.revision(),
    })
}

fn center(bounds: Rect) -> Point {
    Point {
        x: bounds.x + bounds.width / 2.,
        y: bounds.y + bounds.height / 2.,
    }
}

fn exists(snapshot: &Snapshot, id: &str) -> bool {
    snapshot.document.nodes.contains_key(id) || snapshot.scene.get(id).is_some()
}

fn check_request_id(id: &str) -> Result<(), Fault> {
    if id.is_empty() || id.len() > 128 {
        return Err(Fault::invalid("request_id must be 1 to 128 characters"));
    }
    Ok(())
}

/// Agents see the file name only, never where it is.
fn file_name(owner: &Owner) -> Option<String> {
    Some(owner.path()?.file_name()?.to_string_lossy().into_owned())
}
