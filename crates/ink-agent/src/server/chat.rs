//! A chat grant belongs to the tab, not to the lifetime of an MCP transport.
use std::sync::Weak;

use anyhow::ensure;
use ink_engine::{ChangePreview, ChangeSet};
use ink_review::lint::{self, Report, Status};

use super::live::Live;
use super::reach::{self, Addition, Reach};
use super::*;
use crate::direction::{self, Kept};
use crate::shader_proof::ShaderProof;
use crate::web::chat::Browser;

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
    pub verification: Vec<super::Verification>,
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
        // Legacy bridges request the outline separately.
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
            "lint" if params["proposal"].is_string() => "Check proposal".into(),
            "lint" => "Check design".into(),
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
    pub(super) preview: Option<(Owner, Proposal)>,
    state: Mutex<Option<State>>,
    live: Mutex<Live>,
}

#[derive(Default)]
struct State {
    browser: Option<Arc<Browser>>,
    pending: HashMap<String, Pending>,
    proposals: Vec<Proposal>,
    calls: Vec<ChatCall>,
}

struct Pending {
    proposal: Proposal,
    permission: ink_owner::EditPermit,
    batch: Batch,
    changes: ChangeSet,
    view: Arc<Document>,
    placement: Arc<Placement>,
    baseline: Arc<Report>,
    /// What a new design keeps to, to record when the user accepts.
    direction: Option<Kept>,
}

/// Owned by the desktop's Undo notice. Dropping it makes the decision final.
pub struct DeclinedProposal(Box<Pending>);

impl DeclinedProposal {
    pub fn version(&self) -> Uuid {
        self.0.proposal.version
    }

    /// Return the proposal to review. A decision from before the decline cannot approve it.
    pub fn restore(self) -> Result<Proposal> {
        let mut edit = *self.0;
        let chat = edit.proposal.chat.upgrade().context(EXPIRED)?;
        let _host = chat.host.upgrade().context(EXPIRED)?;
        let mut guard = chat.state();
        let state = guard.as_mut().context(EXPIRED)?;
        ensure!(
            chat.access == ChatAccess::AskToEdit && edit.permission.valid(),
            EXPIRED
        );
        ensure!(!state.pending.contains_key(&edit.proposal.id), DECIDED);
        state.pending.retain(|_, other| other.permission.valid());
        ensure!(
            state.pending.len() < MAX_PENDING,
            "Review another proposal first."
        );
        edit.proposal.version = Uuid::new_v4();
        let proposal = edit.proposal.clone();
        state.pending.insert(proposal.id.clone(), edit);
        Ok(proposal)
    }
}

const MAX_PENDING: usize = 8;

pub(super) struct Placement {
    page: String,
    revision: u64,
    area: Rect,
    permission: ink_owner::EditPermit,
}

#[derive(Clone)]
pub struct Proposal {
    /// Stays the same when the agent replaces a pending proposal.
    pub id: String,
    pub version: Uuid,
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
    /// Whole-document findings compared with the first draft's live revision.
    pub lint: Arc<Report>,
    chat: Weak<Chat>,
}

/// One comparison of the chosen layers against the current design.
#[derive(Clone)]
pub struct ProposalReview {
    version: Uuid,
    preview: ChangePreview,
    pub area: Rect,
    pub targets: Vec<String>,
    pub new_frames: bool,
    pub adds: Vec<Addition>,
    pub original: Arc<[u8]>,
    pub proposed: Arc<[u8]>,
    pub lint: Arc<Report>,
    pub shader: Option<Arc<ShaderProof>>,
}

impl ProposalReview {
    pub fn preview(&self) -> &ChangePreview {
        &self.preview
    }
}

pub(super) const EXPIRED: &str = "This chat no longer has canvas access.";
const DECIDED: &str = "This proposal is no longer pending.";
pub(super) const STALE: &str =
    "The design changed. Read it again and send a new proposal without replaces.";

pub(super) fn denied(message: &str) -> Fault {
    Fault::new("not_allowed", message)
}

pub(super) fn decided() -> Fault {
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
            .filter(|edit| edit.proposal.version == proposal.version)
    }

    fn take(&mut self, proposal: &Proposal) -> Result<Pending> {
        self.pending(proposal).context(DECIDED)?;
        self.pending.remove(&proposal.id).context(DECIDED)
    }
}

impl Server {
    pub fn contains_layer(&self, document: &str, page: &str, node: &str) -> bool {
        let current = self.host.owner.snapshot();
        current.document.id == document && read::node_page(&current, node, Some(page)).is_ok()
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
            ensure!(edit.permission.valid(), EXPIRED);
            ensure!(
                self.host.owner.revision() == edit.batch.base_revision,
                STALE
            );
            edit.view.clone()
        };
        Ok(self.grant(
            ChatAccess::ReviewOnly,
            author,
            Some((Owner::new((*view).clone())?, proposal.clone())),
        ))
    }

    fn grant(
        &self,
        access: ChatAccess,
        author: &str,
        preview: Option<(Owner, Proposal)>,
    ) -> ChatGrant {
        let token = Uuid::new_v4().simple().to_string();
        let session = session_id(&format!("chat:{token}"));
        self.host.access.join(&session);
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
        revision: u64,
        mut area: Rect,
        permission: &ink_owner::EditPermit,
        replaced: Option<&Arc<Placement>>,
    ) -> Arc<Placement> {
        let mut previews = self.previews.lock().unwrap_or_else(PoisonError::into_inner);
        area = self.clear_of(&mut previews, page, area, replaced);
        let placement = Arc::new(Placement {
            page: page.into(),
            revision,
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
            if other.revision != current.document.revision || !other.permission.valid() {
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
        for (session, weak) in self.chats().drain() {
            if let Some(chat) = weak.upgrade() {
                chat.state().take();
            }
            self.access.end_chat(&session);
        }
    }
}

impl ChatGrant {
    pub fn share_browser(&self, browser: Option<Browser>) {
        if let Some(state) = self.chat.state().as_mut() {
            state.browser = browser.map(Arc::new);
        }
    }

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

    pub fn level(&self) -> Level {
        if !self.chat.has_grant() {
            return Level::Review;
        }
        self.chat.host.upgrade().map_or(Level::Review, |host| {
            host.access.level_for(self.session(), &host.owner)
        })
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
        self.chat.state().take();
        if let Some(host) = self.chat.host.upgrade() {
            host.chats().remove(self.session());
            host.access.end_chat(self.session());
        }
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
    pub fn regressions(&self) -> usize {
        self.lint
            .findings
            .iter()
            .filter(|f| matches!(f.status, Status::New | Status::Worsened))
            .count()
    }
    /// Validity of the original pictures. A fresh comparison can outlive them.
    pub fn valid(&self) -> bool {
        self.chat.upgrade().is_some_and(|chat| {
            chat.host()
                .is_some_and(|host| host.owner.revision() == self.revision)
                && chat
                    .state()
                    .as_ref()
                    .and_then(|state| state.pending(self))
                    .is_some_and(|edit| edit.permission.valid())
        })
    }

    pub fn decline(&self) -> Result<()> {
        self.decline_with_undo().map(drop)
    }

    pub fn decline_with_undo(&self) -> Result<DeclinedProposal> {
        let chat = self.chat.upgrade().context(EXPIRED)?;
        let edit = chat.state().as_mut().context(EXPIRED)?.take(self)?;
        Ok(DeclinedProposal(Box::new(edit)))
    }

    pub fn apply(&self) -> Result<u64> {
        self.accept(None)
    }

    fn pending_changes(&self) -> Result<(Owner, ChangeSet)> {
        let chat = self.chat.upgrade().context(EXPIRED)?;
        let host = chat.host().context(EXPIRED)?;
        let state = chat.state();
        let edit = state
            .as_ref()
            .context(EXPIRED)?
            .pending(self)
            .context(DECIDED)?;
        ensure!(
            chat.access == ChatAccess::AskToEdit && edit.permission.valid(),
            EXPIRED
        );
        Ok((host.owner.clone(), edit.changes.clone()))
    }

    pub fn changes(&self) -> Result<ChangeSet> {
        let (owner, changes) = self.pending_changes()?;
        Ok(owner.refresh_changes(&changes)?)
    }

    /// Render outside the chat lock. Discard a result overtaken by a replacement or edit.
    pub fn review(&self, layers: &[String]) -> Result<ProposalReview> {
        let (owner, changes) = self.pending_changes()?;
        let preview = owner.preview_changes(&changes, layers)?;
        let (before, after) = (preview.before(), preview.after());
        let page = &self.page_id;
        let reach =
            reach::of(before, after, page).map_err(|fault| anyhow::anyhow!(fault.message))?;
        let comparison = scripts::comparison(before, after, page, &reach.targets)
            .map_err(|fault| anyhow::anyhow!(fault.message))?;
        let lint = lint::check(after, &[], &[]).compared(&lint::check(before, &[], &[]));
        let shader = ShaderProof::of_change(before, after, page)
            .ok()
            .flatten()
            .map(Arc::new);
        self.pending_changes()?;
        ensure!(
            Arc::ptr_eq(before, &owner.snapshot().document),
            "The design changed. Review these layers again."
        );
        Ok(ProposalReview {
            version: self.version,
            preview,
            targets: reach.targets,
            new_frames: reach.new_frames,
            adds: reach.adds,
            area: comparison.area,
            original: comparison.original,
            proposed: comparison.proposed,
            lint: Arc::new(lint),
            shader,
        })
    }

    pub fn apply_review(&self, review: &ProposalReview) -> Result<u64> {
        ensure!(review.version == self.version, DECIDED);
        self.accept(Some(&review.preview))
    }

    fn accept(&self, preview: Option<&ChangePreview>) -> Result<u64> {
        let chat = self.chat.upgrade().context(EXPIRED)?;
        let host = chat.host.upgrade().context(EXPIRED)?;
        // Stop, tab closure and a second approval all serialize with this decision.
        let mut guard = chat.state();
        let state = guard.as_mut().context(EXPIRED)?;
        let edit = state.pending(self).context(DECIDED)?;
        ensure!(
            chat.access == ChatAccess::AskToEdit && edit.permission.valid(),
            EXPIRED
        );
        let owner = host.owner.for_request(Some(edit.permission.clone()));
        let change = match preview {
            Some(preview) => {
                owner.apply_reviewed_layers(preview, &chat.author, &edit.permission)?
            }
            None => owner.apply_reviewed(
                &edit.proposal.page_id,
                edit.batch.clone(),
                &chat.author,
                &edit.permission,
            )?,
        };
        let edit = state.take(self)?;
        if let Some(kept) = edit.direction.and_then(|kept| match preview {
            Some(preview) => kept.selected(preview.selected()),
            None => Some(kept),
        }) {
            direction::record(&owner, &chat.session, &chat.author, kept);
        }
        Ok(change.revision)
    }
}

fn preview(
    owner: &Owner,
    document: &Document,
    page: &str,
    batch: &Batch,
) -> Result<(Arc<Document>, ChangeSet, scripts::Comparison, Reach), Fault> {
    let (changes, view) = owner.propose(page, batch)?;
    let reach = reach::of(document, &view, page)?;
    let comparison = scripts::comparison(document, &view, page, &reach.targets)?;
    Ok((view, changes, comparison, reach))
}

impl Chat {
    pub(super) fn lint_proposal(&self, id: Option<&str>) -> Result<Option<Proposal>, Fault> {
        if let Some((_, proposal)) = &self.preview {
            if id.is_some_and(|id| id != proposal.id) {
                return Err(decided());
            }
            return Ok(Some(proposal.clone()));
        }
        let Some(id) = id else {
            return Ok(None);
        };
        let state = self.state();
        let edit = state
            .as_ref()
            .ok_or_else(|| denied(EXPIRED))?
            .pending
            .get(id)
            .ok_or_else(decided)?;
        Ok(Some(edit.proposal.clone()))
    }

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

    pub(super) fn browser(&self) -> Option<Weak<Browser>> {
        self.state().as_ref()?.browser.as_ref().map(Arc::downgrade)
    }

    pub(super) async fn read_page(&self, method: &str, params: Value) -> Result<Value, Fault> {
        let browser = self.browser().ok_or_else(|| {
            Fault::new(
                "web_not_authorized",
                "Ask the user to include the full URL in their message.",
            )
        })?;
        let call = Call::new(method, &params);
        let result = Browser::call(&browser, method, params).await;
        if browser.upgrade().is_none() {
            return Err(denied(EXPIRED));
        }
        self.record(call, &result)?;
        result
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
        cancel: &Cancel,
    ) -> Result<Value, Fault> {
        if self.state().is_none() {
            return Err(denied(EXPIRED));
        }
        let mut params = params;
        if matches!(method, "script" | "apply") && !params["task_id"].is_null() {
            return Err(denied(
                "Task edits require Can edit. Each proposal is a separate edit.",
            ));
        }
        let proposed = match params.as_object_mut() {
            Some(fields) if method == "capture" => fields.remove("proposal"),
            _ => None,
        }
        .filter(|id| !id.is_null());
        let call = Call::new(method, &params);
        let stale_review = || {
            method != "lint"
                && self.preview.as_ref().is_some_and(|(_, proposal)| {
                    !proposal.valid() || member.host.owner.revision() != proposal.revision
                })
        };
        if stale_review() {
            return Err(read::stale());
        }
        let result = match method {
            "capture" if let Some(id) = &proposed => self.capture(member, id, params),
            "document" | "inspect" | "read_frame" | "preview_frame" | "find" | "space"
            | "capture" | "svg" | "css" | "tokens" | "components" | "uses" | "comments"
            | "notes" | "scripts" | "icons" | "script" | "shader" | "shader_costs" | "effect"
            | "motion" | "apply" | "task_preview" | "lint" => {
                super::tracked(member, method, params, cancel)
            }
            _ => {
                return Err(denied(
                    "Chat can inspect this document and propose supported layer changes only.",
                ));
            }
        };
        if stale_review() {
            return Err(read::stale());
        }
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
                verification: result
                    .as_ref()
                    .ok()
                    .and_then(|v| serde_json::from_value(v["verification"].clone()).ok())
                    .unwrap_or_default(),
            });
        }
        Ok(())
    }

    /// Adds what a staged design keeps to. A new direction shows in the conversation now and is
    /// pinned to the frame when the user accepts.
    pub(crate) fn direct(&self, mut proposal: Value, kept: Option<Kept>) -> Value {
        let Some(kept) = kept else {
            return proposal;
        };
        let mut state = self.state();
        match &kept {
            Kept::Recorded { id, .. } => proposal["direction"] = json!({ "follows": id }),
            Kept::New { frame, text, .. } => {
                proposal["direction"] =
                    json!({ "pinned_to": frame, "when": "the user accepts the proposal" });
                if let Some(state) = state.as_mut().filter(|state| state.calls.len() < 128) {
                    state.calls.push(ChatCall {
                        name: "direction".into(),
                        input: text.clone(),
                        output: "Pinned to the frame when you accept".into(),
                        duration_ms: 0,
                        failed: false,
                        verification: Vec::new(),
                    });
                }
            }
        }
        let pending = proposal["id"].as_str().unwrap_or_default();
        if let Some(edit) = state
            .as_mut()
            .and_then(|state| state.pending.get_mut(pending))
            .filter(|edit| proposal["version"] == edit.proposal.version.to_string())
        {
            edit.direction = Some(kept);
        }
        proposal
    }

    /// Draws a pending proposal, which the live document does not have.
    fn capture(&self, member: &Member, id: &Value, mut params: Value) -> Result<Value, Fault> {
        let id = id.as_str().unwrap_or_default();
        let requested = params
            .as_object_mut()
            .and_then(|fields| fields.remove("proposal_version"))
            .map(|value| {
                parse::<String>(value)?
                    .parse::<Uuid>()
                    .map_err(Fault::invalid)
            })
            .transpose()?;
        let live = member.owner().snapshot().document;
        let pending = || {
            let state = self.state();
            let edit = state
                .as_ref()
                .ok_or_else(|| denied(EXPIRED))?
                .pending
                .get(id)
                .filter(|edit| edit.permission.valid())
                .ok_or_else(decided)?;
            if edit.batch.base_revision != live.revision
                || requested.is_some_and(|version| version != edit.proposal.version)
            {
                return Err(read::stale());
            }
            Ok::<_, Fault>((edit.view.clone(), edit.proposal.version))
        };
        let (view, version) = pending()?;
        let owner = Owner::new((*view).clone()).map_err(Fault::invalid)?;
        let result = member
            .captures
            .run(&owner.snapshot(), params, &live, Some(version), None)?;
        if pending()?.1 != version || !Arc::ptr_eq(&live, &member.owner().snapshot().document) {
            return Err(read::stale());
        }
        Ok(result)
    }

    /// Adds an edit for the user to review, or puts it in place of the pending one `replaces`
    /// names. Also returns the picture the user sees.
    pub(crate) fn stage(
        self: &Arc<Self>,
        owner: &Owner,
        document: &Document,
        page: &str,
        mut batch: Batch,
        replaces: Option<&str>,
    ) -> Result<(Value, Arc<[u8]>), Fault> {
        if self.access != ChatAccess::AskToEdit {
            return Err(denied("This chat can inspect the document only."));
        }
        let host = self.host.upgrade().ok_or_else(|| denied(EXPIRED))?;
        let permission = access::check_document(owner)?.clone();
        let (replaced, baseline, prior_version) = if let Some(id) = replaces {
            let state = self.state();
            let edit = state
                .as_ref()
                .ok_or_else(|| denied(EXPIRED))?
                .pending
                .get(id)
                .ok_or_else(decided)?;
            if edit.batch.base_revision != document.revision {
                return Err(Fault::new("conflict", STALE));
            }
            if !edit.permission.valid() {
                return Err(denied(EXPIRED));
            }
            (
                Some(edit.placement.clone()),
                Some(edit.baseline.clone()),
                Some(edit.proposal.version),
            )
        } else {
            (None, None, None)
        };
        if batch.base_revision != document.revision {
            return Err(Fault::new(
                "conflict",
                "Read the current revision and propose the change again.",
            ));
        }
        let (
            mut view,
            mut changes,
            mut comparison,
            Reach {
                targets,
                new_frames,
                adds,
            },
        ) = preview(owner, document, page, &batch)?;
        let placement = host.place_preview(
            page,
            document.revision,
            comparison.area,
            &permission,
            replaced.as_ref(),
        );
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
            (view, changes, comparison, _) = preview(owner, document, page, &batch)?;
        }
        let baseline = baseline.unwrap_or_else(|| Arc::new(lint::check(document, &[], &[])));
        let lint = Arc::new(lint::check(&view, &[], &[]).compared(&baseline));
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
        let mut info = json!({
            "id": id, "version": version.to_string(), "base_revision": document.revision,
            "targets": targets, "adds": adds.len(), "status": "pending user approval in Ink",
            "lint": {
                "regressions": lint.findings.iter().filter(|finding| matches!(finding.status, Status::New | Status::Worsened)).count(),
                "first": &lint.findings[..lint.findings.len().min(5)],
                "coverage": lint.coverage,
            },
        });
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
            targets,
            names,
            area: placement.area,
            new_frames,
            adds,
            original: comparison.original,
            proposed: comparison.proposed,
            shader,
            lint,
            chat: Arc::downgrade(self),
        };
        let mut guard = self.state();
        let state = guard
            .as_mut()
            .filter(|_| permission.valid())
            .ok_or_else(|| denied(EXPIRED))?;
        if host.owner.revision() != document.revision {
            return Err(Fault::new("conflict", STALE));
        }
        state.pending.retain(|_, edit| edit.permission.valid());
        // The user can decide while the replacement is drawn.
        if let Some(old) = prior_version
            && !state
                .pending
                .get(&id)
                .is_some_and(|edit| edit.proposal.version == old)
        {
            return Err(decided());
        }
        if replaces.is_none() && state.pending.len() >= MAX_PENDING {
            return Err(Fault::new(
                "busy",
                "Wait for a pending proposal to be reviewed.",
            ));
        }
        state.pending.insert(
            id,
            Pending {
                proposal: proposal.clone(),
                permission,
                batch,
                changes,
                view,
                placement,
                baseline,
                direction: None,
            },
        );
        state.proposals.push(proposal);
        Ok((info, picture))
    }
}
