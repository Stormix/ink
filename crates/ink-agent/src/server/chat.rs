//! A chat grant belongs to the tab, not to the lifetime of an MCP transport.
use std::sync::Weak;

use super::live::Live;
use super::*;
use crate::web::chat::Browser;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatAccess {
    #[default]
    Plan,
    ReviewOnly,
    /// Edits the tab like any other agent.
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
    state: Mutex<Option<State>>,
    live: Mutex<Live>,
}

#[derive(Default)]
struct State {
    browser: Option<Arc<Browser>>,
    calls: Vec<ChatCall>,
}

pub(super) const EXPIRED: &str = "This chat no longer has canvas access.";

pub(super) fn denied(message: &str) -> Fault {
    Fault::new("not_allowed", message)
}

impl Server {
    /// Where the design is saved.
    pub fn path(&self) -> Option<std::path::PathBuf> {
        self.host.owner.path()
    }

    pub fn contains_layer(&self, document: &str, page: &str, node: &str) -> bool {
        let current = self.host.owner.snapshot();
        current.document.id == document && read::node_page(&current, node, Some(page)).is_ok()
    }

    pub fn chat(&self, access: ChatAccess, author: &str) -> ChatGrant {
        let token = Uuid::new_v4().simple().to_string();
        let session = session_id(&format!("chat:{token}"));
        self.host.access.join(&session);
        let chat = Arc::new(Chat {
            host: Arc::downgrade(&self.host),
            session: session.clone(),
            author: author.into(),
            access,
            state: Mutex::new(Some(State::default())),
            live: Mutex::default(),
        });
        self.host.chats().insert(session, Arc::downgrade(&chat));
        ChatGrant { token, chat }
    }
}

impl Host {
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

impl Chat {
    pub(crate) fn check_script(
        &self,
        commands: &[Command],
        after: &[ink_script::Call],
    ) -> Result<(), Fault> {
        if !after.is_empty() {
            return Err(denied(
                "This chat can inspect the document only, so After is unavailable.",
            ));
        }
        if !commands.is_empty() {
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

    pub(super) fn description(&self) -> &'static str {
        match self.access {
            ChatAccess::Plan => "plan (inspect only)",
            ChatAccess::ReviewOnly => "review only (inspect only)",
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
        let call = Call::new(method, &params);
        let result = match method {
            "document" | "inspect" | "read_frame" | "preview_frame" | "find" | "space"
            | "capture" | "svg" | "css" | "tokens" | "components" | "uses" | "comments"
            | "notes" | "scripts" | "icons" | "script" | "shader" | "shader_costs" | "effect"
            | "motion" | "apply" | "task_preview" | "lint" => {
                super::tracked(member, method, params, cancel)
            }
            _ => {
                return Err(denied("This chat can inspect the document only."));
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
}
