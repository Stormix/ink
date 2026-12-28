//! A chat grant belongs to the tab, not to the lifetime of an MCP transport.
use std::sync::Weak;

use anyhow::ensure;
use ink_engine::Engine;

use super::live::Live;
use super::reach::{self, Addition, Reach};
use super::*;
use crate::direction::{self, Kept};
use crate::shader_proof::ShaderProof;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatAccess {
    #[default]
    Plan,
    ReviewOnly,
    AskToEdit,
    /// Edits the tab like any other agent. Nothing waits for approval.
    Edit,
}

#[derive(Clone, Debug)]
pub struct ChatCall {
    pub name: String,
    pub input: String,
    pub output: String,
    pub duration_ms: u64,
    pub failed: bool,
}

/// A tool call as the conversation shows it.
pub(super) struct Call {
    method: String,
    input: String,
    outline: bool,
    started: Instant,
}

impl Call {
    pub(super) fn new(method: &str, params: &Value) -> Self {
        // get_state also reads the page outline in a second request.
        let outline = method == "inspect"
            && params["depth"] == 1
            && params["limit"] == 400
            && params["node_ids"].is_null();
        // Never echo source, inputs, logs, images or credentials into the activity stream.
        let input = match method {
            "apply" => format!(
                "{} commands",
                params["commands"].as_array().map_or(0, Vec::len)
            ),
            "script" if params["dry_run"] == true => "Dry run".into(),
            "script" => match params["label"].as_str() {
                Some(label) if !label.is_empty() => label.chars().take(80).collect(),
                _ => "Canvas script".into(),
            },
            "shader" => "Shader source".into(),
            "motion" => "Contrast, flashing and reduced motion".into(),
            "document" => "Current document".into(),
            _ if params["node_id"].is_null() && params["node_ids"].is_null() => {
                "Current page".into()
            }
            _ => format!(
                "{} layer IDs",
                params["node_ids"]
                    .as_array()
                    .map_or_else(|| usize::from(params["node_id"].is_string()), Vec::len)
            ),
        };
        Self {
            method: method.into(),
            input,
            outline,
            started: Instant::now(),
        }
    }
}

pub struct ChatGrant {
    token: String,
    chat: Arc<Chat>,
}

pub(crate) struct Chat {
    host: Weak<Host>,
    session: String,
    author: String,
    access: ChatAccess,
    pub(super) preview: Option<Owner>,
    state: Mutex<Option<State>>,
    live: Mutex<Live>,
}

#[derive(Default)]
struct State {
    pending: HashMap<String, Pending>,
    proposals: Vec<Proposal>,
    calls: Vec<ChatCall>,
}

struct Pending {
    version: Uuid,
    permission: Arc<AtomicBool>,
    page: String,
    targets: Vec<String>,
    batch: Batch,
    view: Arc<Document>,
    placement: Arc<Placement>,
    comparison: scripts::Comparison,
    new_frames: bool,
    /// Adds a top-level layer, whose place depends on the space around it.
    placed: bool,
    /// The frame of a new design and its direction, to pin when the user accepts.
    direction: Option<(String, String)>,
}

pub(super) struct Placement {
    page: String,
    area: Rect,
    permission: Arc<AtomicBool>,
}

#[derive(Clone)]
pub struct Proposal {
    /// Stays the same when the agent replaces a pending proposal.
    pub id: String,
    version: Uuid,
    pub author: String,
    pub label: String,
    pub page_id: String,
    pub revision: u64,
    pub targets: Vec<String>,
    pub names: Vec<String>,
    pub area: Rect,
    pub new_frames: bool,
    pub original: Arc<[u8]>,
    pub proposed: Arc<[u8]>,
    /// What it adds for the whole design.
    pub adds: Vec<Addition>,
    /// How the shaders it changes look over time.
    pub shader: Option<Arc<ShaderProof>>,
    chat: Weak<Chat>,
}

pub(super) const EXPIRED: &str = "This chat no longer has canvas access.";
const DECIDED: &str = "This proposal is no longer pending.";

pub(super) fn denied(message: &str) -> Fault {
    Fault::new("not_allowed", message)
}

fn decided() -> Fault {
    Fault::new(
        "not_pending",
        "This proposal is no longer pending. The user may have accepted or rejected it. Read the document again before you propose anything else.",
    )
}

impl State {
    /// The edit this proposal shows, unless it was decided or replaced.
    fn pending(&self, proposal: &Proposal) -> Option<&Pending> {
        self.pending
            .get(&proposal.id)
            .filter(|edit| edit.version == proposal.version)
    }

    fn take(&mut self, proposal: &Proposal) -> Result<Pending> {
        self.pending(proposal).context(DECIDED)?;
        self.pending.remove(&proposal.id).context(DECIDED)
    }
}

impl Server {
    pub fn contains_layer(&self, document: &str, page: &str, node: &str) -> bool {
        let current = self.host.owner.snapshot();
        current.document.id == document && current.document.page_of(node) == Some(page)
    }

    pub fn chat(&self, access: ChatAccess, author: &str) -> ChatGrant {
        self.grant(access, author, None)
    }

    pub fn review_chat(&self, author: &str, proposal: &Proposal) -> Result<ChatGrant> {
        let chat = proposal.chat.upgrade().context(EXPIRED)?;
        ensure!(
            chat.host.ptr_eq(&Arc::downgrade(&self.host)),
            "This proposal belongs to another tab."
        );
        let view = {
            let state = chat.state();
            let edit = state
                .as_ref()
                .context(EXPIRED)?
                .pending(proposal)
                .context(DECIDED)?;
            ensure!(edit.permission.load(Ordering::Acquire), EXPIRED);
            edit.view.clone()
        };
        Ok(self.grant(
            ChatAccess::ReviewOnly,
            author,
            Some(Owner::new((*view).clone())?),
        ))
    }

    fn grant(&self, access: ChatAccess, author: &str, preview: Option<Owner>) -> ChatGrant {
        let token = Uuid::new_v4().simple().to_string();
        let session = session_id(&format!("chat:{token}"));
        let chat = Arc::new(Chat {
            host: Arc::downgrade(&self.host),
            session: session.clone(),
            author: author.into(),
            access,
            preview,
            state: Mutex::new(Some(State::default())),
            live: Mutex::default(),
        });
        self.host.chats().insert(session, Arc::downgrade(&chat));
        ChatGrant { token, chat }
    }
}

impl Host {
    fn place_preview(
        &self,
        page: &str,
        mut area: Rect,
        permission: &Arc<AtomicBool>,
        replaced: Option<&Arc<Placement>>,
    ) -> Arc<Placement> {
        let mut previews = self.previews.lock().unwrap_or_else(PoisonError::into_inner);
        area = self.clear_of(&mut previews, page, area, replaced);
        let placement = Arc::new(Placement {
            page: page.into(),
            area,
            permission: permission.clone(),
        });
        previews.push(Arc::downgrade(&placement));
        placement
    }

    /// Where a preview of new frames at `area` would be shown.
    pub(super) fn free_area(
        &self,
        page: &str,
        area: Rect,
        replaced: Option<&Arc<Placement>>,
    ) -> Rect {
        let mut previews = self.previews.lock().unwrap_or_else(PoisonError::into_inner);
        self.clear_of(&mut previews, page, area, replaced)
    }

    /// Moves `area` right until it is clear of the page's layers and of the other previews.
    fn clear_of(
        &self,
        previews: &mut Vec<Weak<Placement>>,
        page: &str,
        mut area: Rect,
        replaced: Option<&Arc<Placement>>,
    ) -> Rect {
        let current = self.owner.snapshot();
        let mut taken: Vec<_> = space::occupied(&current, page).into_values().collect();
        previews.retain(|weak| {
            let Some(other) = weak.upgrade() else {
                return false;
            };
            if !other.permission.load(Ordering::Acquire) {
                return false;
            }
            if other.page == page && !replaced.is_some_and(|old| Arc::ptr_eq(old, &other)) {
                taken.push(other.area);
            }
            true
        });
        taken.sort_by(|a, b| a.x.total_cmp(&b.x));
        for block in taken {
            if space::near(area, block, 40.) {
                area.x = block.x + block.width + 40.;
            }
        }
        area
    }

    pub(super) fn chats(&self) -> MutexGuard<'_, HashMap<String, Weak<Chat>>> {
        self.chats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn chat(&self, session: &str) -> Result<Arc<Chat>, Fault> {
        self.chats()
            .get(session)
            .and_then(Weak::upgrade)
            .ok_or_else(|| denied(EXPIRED))
    }

    pub(super) fn revoke_chats(&self) {
        for (_, weak) in self.chats().drain() {
            if let Some(chat) = weak.upgrade() {
                chat.state().take();
            }
        }
    }
}

impl ChatGrant {
    pub fn args(&self) -> Vec<String> {
        let mut args = vec!["--chat-grant".into(), self.token.clone()];
        if self.access() == ChatAccess::Edit {
            args.extend(["--chat-access".into(), "edit".into()]);
        }
        args
    }

    pub fn session(&self) -> &str {
        &self.chat.session
    }

    pub fn access(&self) -> ChatAccess {
        self.chat.access
    }

    pub fn take_proposals(&self) -> Vec<Proposal> {
        self.chat
            .state()
            .as_mut()
            .map(|state| std::mem::take(&mut state.proposals))
            .unwrap_or_default()
    }

    pub fn take_calls(&self) -> Vec<ChatCall> {
        self.chat
            .state()
            .as_mut()
            .map(|state| std::mem::take(&mut state.calls))
            .unwrap_or_default()
    }

    pub fn revoke(&self) {
        if let Some(host) = self.chat.host.upgrade() {
            host.chats().remove(self.session());
        }
        self.chat.state().take();
        self.end_live_previews();
    }

    pub(super) fn chat(&self) -> &Arc<Chat> {
        &self.chat
    }
}

impl Drop for ChatGrant {
    fn drop(&mut self) {
        self.revoke();
    }
}

impl Proposal {
    pub fn valid(&self) -> bool {
        self.chat.upgrade().is_some_and(|chat| {
            chat.state()
                .as_ref()
                .and_then(|state| state.pending(self))
                .is_some_and(|edit| edit.permission.load(Ordering::Acquire))
        })
    }

    pub fn decline(&self) -> Result<()> {
        let chat = self.chat.upgrade().context(EXPIRED)?;
        chat.state().as_mut().context(EXPIRED)?.take(self)?;
        Ok(())
    }

    pub fn apply(&self) -> Result<u64> {
        let chat = self.chat.upgrade().context(EXPIRED)?;
        let host = chat.host.upgrade().context(EXPIRED)?;
        // Stop, tab closure and a second approval all serialize with this decision.
        let mut state = chat.state();
        let mut edit = state.as_mut().context(EXPIRED)?.take(self)?;
        ensure!(
            chat.access == ChatAccess::AskToEdit && edit.permission.load(Ordering::Acquire),
            EXPIRED
        );
        host.access
            .check_edit(&chat.session)
            .map_err(|fault| anyhow::Error::msg(fault.message))?;
        if edit.new_frames {
            edit.refresh_frames(&host.owner.snapshot())?;
        }
        let change = host.owner.apply_reviewed(
            &edit.page,
            edit.batch,
            &edit.targets,
            edit.placed,
            &chat.author,
            &edit.permission,
        )?;
        if let Some((frame, text)) = edit.direction {
            // The accepted design stands when its comment fails.
            let _ = direction::pin(&host.owner, &chat.session, &chat.author, &frame, &text);
        }
        Ok(change.revision)
    }
}

impl Pending {
    fn refresh_frames(&mut self, current: &Snapshot) -> Result<()> {
        if self.batch.base_revision == current.document.revision {
            return Ok(());
        }
        ensure!(
            !space::occupied(current, &self.page)
                .values()
                .any(|r| space::near(self.placement.area, *r, 0.)),
            "Another layer now occupies this space. Ask for a new preview."
        );
        // The owner checks this exact revision again while committing.
        self.batch.base_revision = current.document.revision;
        let (_, next, _) = preview(&current.document, &self.page, &self.batch).map_err(|_| {
            anyhow::anyhow!("The frame can no longer be added. Ask for a new preview.")
        })?;
        ensure!(
            next.area == self.comparison.area
                && next.proposed == self.comparison.proposed
                && next.original == self.comparison.original,
            "The frame would look different. Ask for a new preview."
        );
        Ok(())
    }
}

fn preview(
    document: &Document,
    page: &str,
    batch: &Batch,
) -> Result<(Arc<Document>, scripts::Comparison, Reach), Fault> {
    let mut engine = Engine::new(document.clone()).map_err(Fault::invalid)?;
    engine.apply_on(page, batch.clone())?;
    let view = engine.shared_document();
    let reach = reach::of(document, &view, page)?;
    let comparison = scripts::comparison(document, &view, page, &reach.targets)?;
    Ok((view, comparison, reach))
}

impl Chat {
    pub(crate) fn check_script(
        &self,
        commands: &[Command],
        after: &[ink_script::Call],
    ) -> Result<(), Fault> {
        if !after.is_empty() {
            return Err(denied(
                "Run reads separately. Chat proposals cannot include After calls.",
            ));
        }
        if !commands.is_empty() && self.access != ChatAccess::AskToEdit {
            return Err(denied("This chat can inspect the document only."));
        }
        Ok(())
    }

    fn state(&self) -> MutexGuard<'_, Option<State>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn host(&self) -> Option<Arc<Host>> {
        self.host.upgrade()
    }

    pub(super) fn session(&self) -> &str {
        &self.session
    }

    pub(super) fn author(&self) -> &str {
        &self.author
    }

    pub(super) fn access(&self) -> ChatAccess {
        self.access
    }

    /// Whether the conversation still has canvas access.
    pub(super) fn has_grant(&self) -> bool {
        self.state().is_some()
    }

    /// Where the pending proposal `id` is shown.
    pub(super) fn placement(&self, id: &str) -> Option<Arc<Placement>> {
        let state = self.state();
        let edit = state.as_ref()?.pending.get(id)?;
        Some(edit.placement.clone())
    }

    pub(super) fn description(&self, level: Level) -> &'static str {
        match self.access {
            ChatAccess::Plan => "plan (inspect only)",
            ChatAccess::ReviewOnly => "review only (inspect only)",
            ChatAccess::AskToEdit if level == Level::Review => "review only (limited by Agents)",
            ChatAccess::AskToEdit => "ask to edit (propose edits for approval)",
            ChatAccess::Edit => "edit",
        }
    }

    pub(super) fn call(
        &self,
        member: &Member,
        method: &str,
        params: Value,
    ) -> Result<Value, Fault> {
        if self.state().is_none() {
            return Err(denied(EXPIRED));
        }
        let mut params = params;
        let proposed = match params.as_object_mut() {
            Some(fields) if method == "capture" => fields.remove("proposal"),
            _ => None,
        }
        .filter(|id| !id.is_null());
        let call = Call::new(method, &params);
        let result = match method {
            "capture" if let Some(id) = &proposed => self.capture(id, params),
            "document" | "inspect" | "find" | "space" | "capture" | "svg" | "css" | "tokens"
            | "components" | "uses" | "comments" | "notes" | "scripts" | "icons" | "script"
            | "shader" | "shader_costs" | "effect" | "motion" | "apply" => {
                perform(member, method, params)
            }
            _ => {
                return Err(denied(
                    "Chat can inspect this document and propose supported layer changes only.",
                ));
            }
        };
        self.record(call, &result)?;
        result
    }

    pub(super) fn edits(&self) -> bool {
        self.access == ChatAccess::Edit
    }

    /// Lists the call in the conversation.
    pub(super) fn record(&self, call: Call, result: &Result<Value, Fault>) -> Result<(), Fault> {
        let mut guard = self.state();
        let state = guard.as_mut().ok_or_else(|| denied(EXPIRED))?;
        if !call.outline
            && !matches!(result, Err(error) if error.code == scripts::PENDING)
            && state.calls.len() < 128
        {
            let output = match result {
                Err(fault) => fault.code.clone(),
                Ok(value) if value["proposal"].is_object() => "Waiting for approval".into(),
                Ok(value) if value["nodes"].is_array() => {
                    format!("{} layers", value["nodes"].as_array().map_or(0, Vec::len))
                }
                Ok(_) => "Completed".into(),
            };
            let name = match call.method.as_str() {
                "script" => "execute",
                "shader" => "check_shader",
                "shader_costs" => "list_shader_costs",
                "motion" => "check_motion",
                "effect" => "export_effect",
                "document" => "get_state",
                method => method,
            };
            state.calls.push(ChatCall {
                name: name.into(),
                input: call.input,
                output,
                duration_ms: call.started.elapsed().as_millis() as u64,
                failed: result.is_err(),
            });
        }
        Ok(())
    }

    /// Adds what a staged design keeps to. A new direction shows in the conversation now and is
    /// pinned to the frame when the user accepts.
    pub(crate) fn direct(&self, mut proposal: Value, kept: Option<Kept>) -> Value {
        match kept {
            None => {}
            Some(Kept::Recorded(id)) => proposal["direction"] = json!({ "follows": id }),
            Some(Kept::New { frame, text }) => {
                proposal["direction"] =
                    json!({ "pinned_to": frame, "when": "the user accepts the proposal" });
                if let Some(state) = self.state().as_mut() {
                    if state.calls.len() < 128 {
                        state.calls.push(ChatCall {
                            name: "direction".into(),
                            input: text.clone(),
                            output: "Pinned to the frame when you accept".into(),
                            duration_ms: 0,
                            failed: false,
                        });
                    }
                    let pending = proposal["id"].as_str().unwrap_or_default();
                    if let Some(edit) = state.pending.get_mut(pending) {
                        edit.direction = Some((frame, text));
                    }
                }
            }
        }
        proposal
    }

    /// Draws a pending proposal, which the live document does not have.
    fn capture(&self, id: &Value, params: Value) -> Result<Value, Fault> {
        let view = self
            .state()
            .as_ref()
            .ok_or_else(|| denied(EXPIRED))?
            .pending
            .get(id.as_str().unwrap_or_default())
            .map(|edit| edit.view.clone())
            .ok_or_else(decided)?;
        let owner = Owner::new((*view).clone()).map_err(Fault::invalid)?;
        read::capture(&owner.snapshot(), parse(params)?)
    }

    /// Adds an edit for the user to review, or puts it in place of the pending one `replaces`
    /// names. Also returns the picture the user sees.
    pub(crate) fn stage(
        self: &Arc<Self>,
        document: &Document,
        page: &str,
        mut batch: Batch,
        replaces: Option<&str>,
    ) -> Result<(Value, Arc<[u8]>), Fault> {
        if self.access != ChatAccess::AskToEdit {
            return Err(denied("This chat can inspect the document only."));
        }
        let host = self.host.upgrade().ok_or_else(|| denied(EXPIRED))?;
        let permission = host.access.edit_permission(&self.session)?;
        let replaced = replaces
            .map(|id| self.placement(id).ok_or_else(decided))
            .transpose()?;
        if batch.base_revision != document.revision {
            return Err(Fault::new(
                "conflict",
                "Read the current revision and propose the change again.",
            ));
        }
        let (
            mut view,
            mut comparison,
            Reach {
                targets,
                new_frames,
                adds,
            },
        ) = preview(document, page, &batch)?;
        let placement = host.place_preview(page, comparison.area, &permission, replaced.as_ref());
        let dx = placement.area.x - comparison.area.x;
        if new_frames && dx != 0. {
            for id in &targets {
                batch.commands.push(Command::Update {
                    id: id.clone(),
                    patch: ink_model::Patch::from_iter([(
                        "x".into(),
                        json!(view.nodes[id].x + dx),
                    )]),
                });
            }
            (view, comparison, _) = preview(document, page, &batch)?;
        }
        let placed = targets.iter().any(|id| !document.nodes.contains_key(id));
        let id = replaces.map_or_else(|| Uuid::new_v4().to_string(), str::to_owned);
        let version = Uuid::new_v4();
        let names = targets
            .iter()
            .map(|target| {
                document
                    .nodes
                    .get(target)
                    .unwrap_or(&view.nodes[target])
                    .name
                    .clone()
            })
            .collect();
        let mut info = json!({"id":id, "targets":targets, "adds":adds.len(), "status":"pending user approval in Ink"});
        // The edit can still be reviewed from its still pictures when this fails.
        let shader = match ShaderProof::of_change(document, &view, page) {
            Ok(proof) => proof.map(Arc::new),
            Err(error) => {
                info["shader_error"] = json!(error);
                None
            }
        };
        if let Some(proof) = &shader {
            info["shader"] = proof.describe();
        }
        let picture = comparison.proposed.clone();
        let proposal = Proposal {
            id: id.clone(),
            version,
            author: self.author.clone(),
            label: batch.label.clone(),
            page_id: page.into(),
            revision: document.revision,
            targets: targets.clone(),
            names,
            area: placement.area,
            new_frames,
            adds,
            original: comparison.original.clone(),
            proposed: comparison.proposed.clone(),
            shader,
            chat: Arc::downgrade(self),
        };
        let mut guard = self.state();
        let state = guard
            .as_mut()
            .filter(|_| permission.load(Ordering::Acquire))
            .ok_or_else(|| denied(EXPIRED))?;
        state
            .pending
            .retain(|_, edit| edit.permission.load(Ordering::Acquire));
        // The user can decide while the replacement is drawn.
        if replaces.is_some() && !state.pending.contains_key(&id) {
            return Err(decided());
        }
        if replaces.is_none() && state.pending.len() >= 8 {
            return Err(Fault::new(
                "busy",
                "Wait for a pending proposal to be reviewed.",
            ));
        }
        state.pending.insert(
            id,
            Pending {
                version,
                permission,
                page: page.into(),
                targets,
                batch,
                view,
                placement,
                comparison,
                new_frames,
                placed,
                direction: None,
            },
        );
        state.proposals.push(proposal);
        Ok((info, picture))
    }
}
