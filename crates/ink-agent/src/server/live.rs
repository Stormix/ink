//! What a chat's program does so far, drawn while the provider is still writing it.
//!
//! Nothing here changes the document. The part of the program that can run does so on a copy, and
//! the user sees a picture of the result where a proposal's preview would be. The picture goes when
//! the program itself has run, whatever came of it.

use std::sync::Weak;
use std::sync::atomic::AtomicU64;

use ink_engine::Engine;

use super::chat::{Chat, ChatAccess, ChatGrant};
use super::*;
use crate::code_mode::draft::runnable;

/// The longest side of the picture, in pixels. The user can zoom in on it for a while.
const SIDE: f32 = 1536.;
/// Programs one chat writes at the same time.
const MOST: usize = 4;

/// A picture of what a program has done so far.
#[derive(Clone)]
pub struct LivePreview {
    pub call: String,
    pub label: String,
    pub author: String,
    pub page_id: String,
    pub area: Rect,
    pub png: Arc<[u8]>,
    /// Another number for every new picture.
    pub version: u64,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub(super) struct Live {
    writing: Vec<Writing>,
    working: bool,
    wake: Option<Wake>,
}

/// One program that is being written.
struct Writing {
    call: String,
    arguments: Map<String, Value>,
    /// Counts the pieces that arrived.
    pieces: u64,
    /// The document's revision when the first piece arrived.
    started: u64,
    /// The pieces and the revision that were last looked at.
    tried: Option<(u64, u64)>,
    /// The program and the revision the picture is of.
    drawn: Option<(String, u64)>,
    shown: Option<LivePreview>,
    /// The program has run. Pieces that arrive late are not drawn.
    ran: bool,
}

impl Writing {
    fn source(&self) -> &str {
        self.arguments["source"].as_str().unwrap_or_default()
    }
}

impl ChatGrant {
    /// Takes what has arrived of the arguments of an `execute` call, or `None` when the call is
    /// over. `wake` is called when [`Self::live_previews`] has something new.
    pub fn preview_live(
        &self,
        call: &str,
        arguments: Option<Map<String, Value>>,
        wake: impl Fn() + Send + Sync + 'static,
    ) {
        let chat = self.chat();
        let mut live = chat.live();
        live.wake = Some(Arc::new(wake));
        let known = live.writing.iter().position(|w| w.call == call);
        let Some(arguments) = arguments else {
            if let Some(index) = known {
                live.writing.remove(index);
            }
            return;
        };
        if !matches!(chat.access(), ChatAccess::AskToEdit | ChatAccess::Edit) {
            return;
        }
        match known {
            Some(index) => {
                let writing = &mut live.writing[index];
                writing.arguments = arguments;
                writing.pieces += 1;
            }
            None => {
                let Some(host) = chat.host() else { return };
                if live.writing.len() == MOST {
                    live.writing.remove(0);
                }
                live.writing.push(Writing {
                    call: call.into(),
                    arguments,
                    pieces: 0,
                    started: host.owner.revision(),
                    tried: None,
                    drawn: None,
                    shown: None,
                    ran: false,
                });
            }
        }
        drop(live);
        chat.draw_live();
    }

    pub fn live_previews(&self) -> Vec<LivePreview> {
        let live = self.chat().live();
        live.writing
            .iter()
            .filter_map(|w| w.shown.clone())
            .collect()
    }

    /// The turn is over, so nothing is being written any more.
    pub fn end_live_previews(&self) {
        self.chat().live().writing.clear();
    }
}

impl Chat {
    /// Starts drawing unless that is going on.
    pub(super) fn draw_live(self: &Arc<Self>) {
        {
            let mut live = self.live();
            if live.working || live.writing.is_empty() {
                return;
            }
            live.working = true;
        }
        let chat = self.clone();
        let started = std::thread::Builder::new()
            .name("ink-live-preview".into())
            .spawn(move || chat.keep_drawing());
        if started.is_err() {
            self.live().working = false;
        }
    }

    fn keep_drawing(self: Arc<Self>) {
        loop {
            let Some(host) = self.host().filter(|_| self.has_grant()) else {
                self.live().working = false;
                return;
            };
            let snapshot = host.owner.snapshot();
            let revision = snapshot.document.revision;
            let next = {
                let mut live = self.live();
                let next = live
                    .writing
                    .iter_mut()
                    .find(|w| !w.ran && w.tried != Some((w.pieces, revision)))
                    .map(|w| {
                        w.tried = Some((w.pieces, revision));
                        (w.call.clone(), w.arguments.clone(), w.drawn.clone())
                    });
                if next.is_none() {
                    live.working = false;
                }
                next
            };
            let Some((call, arguments, drawn)) = next else {
                return;
            };
            let program = arguments["source"].as_str().and_then(runnable);
            let same = program.is_some()
                && drawn
                    .as_ref()
                    .is_some_and(|(old, at)| Some(old) == program.as_ref() && *at == revision);
            if same {
                continue;
            }
            let picture = program
                .as_deref()
                .and_then(|program| self.picture(&host, &snapshot, &call, &arguments, program));
            let wake = {
                let mut live = self.live();
                let wake = live.wake.clone();
                let Some(writing) = live.writing.iter_mut().find(|w| w.call == call && !w.ran)
                else {
                    continue;
                };
                match picture {
                    Some(picture) => {
                        writing.drawn = program.map(|program| (program, revision));
                        writing.shown = Some(picture);
                    }
                    // A part that does not run yet keeps the last picture, unless the document
                    // under that picture has changed.
                    None if writing
                        .drawn
                        .as_ref()
                        .is_some_and(|(_, at)| *at != revision) =>
                    {
                        writing.drawn = None;
                        writing.shown = None;
                    }
                    None => continue,
                }
                wake
            };
            if let Some(wake) = wake {
                wake();
            }
        }
    }

    /// Runs `program` on a copy of the document and draws what it changed on its page.
    fn picture(
        &self,
        host: &Host,
        snapshot: &Snapshot,
        call: &str,
        arguments: &Map<String, Value>,
        program: &str,
    ) -> Option<LivePreview> {
        static VERSION: AtomicU64 = AtomicU64::new(0);
        let document = &snapshot.document;
        let text = |name: &str| arguments.get(name).and_then(Value::as_str);
        let runs_here = text("document_id") == Some(document.id.as_str())
            && arguments.get("dry_run") != Some(&Value::Bool(true))
            && !arguments.contains_key("preset")
            && !arguments.contains_key("snippet_id");
        if !runs_here || host.access.level_for(self.session(), &host.owner) != super::Level::Edit {
            return None;
        }
        let page = read::resolve_page(document, text("page_id")).ok()?;
        let mut request = ink_script::Request::new(document, &page, program);
        let given = |name: &str| arguments.get(name).cloned().unwrap_or_default();
        request.inputs = serde_json::from_value(given("inputs")).unwrap_or_default();
        request.selection = serde_json::from_value(given("selection")).unwrap_or_default();
        request.target = text("target").map(str::to_owned);
        request.at = serde_json::from_value(given("at")).ok();
        request.whole_document = text("scope") == Some("document");
        // `Call` stops the program, which then has done nothing, and `After` is not run.
        request.replies = Some(vec![]);
        request.seed = Some(format!("live:{call}"));
        let output = ink_script::run(request).ok()?;
        if output.pending.is_some() || output.commands.is_empty() {
            return None;
        }
        guard::check(document, self.session(), &output.commands).ok()?;
        let label = text("label").unwrap_or_default().trim().to_owned();
        let mut engine = Engine::new((**document).clone()).ok()?;
        let batch = Batch {
            author: self.session().into(),
            request_id: "live".into(),
            base_revision: document.revision,
            label: label.clone(),
            commands: output.commands,
        };
        engine.apply_on(&page, batch).ok()?;
        let after = engine.document();
        let targets = changed(document, after, &page);
        let new = targets.iter().all(|id| !document.nodes.contains_key(id));
        let before = scripts::page_scene(document, &page).ok()?;
        let scene = scripts::page_scene(after, &page).ok()?;
        let mut area = scripts::changed_area(&before, &scene, &targets).ok()?;
        let png = scripts::draw(&scene, area, SIDE).ok()?;
        if new && self.access() == ChatAccess::AskToEdit {
            // A proposal of new frames moves to free space. Show it where it will be.
            let replaced = text("replaces").and_then(|id| self.placement(id));
            area = host.free_area(&page, area, replaced.as_ref());
        }
        Some(LivePreview {
            call: call.into(),
            label,
            author: self.author().into(),
            page_id: page,
            area,
            png: png.into(),
            version: VERSION.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// The revision the document had when the agent began to write `source`.
    pub(super) fn live_started(&self, source: &str) -> Option<u64> {
        let live = self.live();
        written(&live.writing, source).map(|index| live.writing[index].started)
    }

    /// The program `source` has run, so its picture goes.
    pub(super) fn live_ran(&self, source: &str) {
        let wake = {
            let mut live = self.live();
            let Some(index) = written(&live.writing, source) else {
                return;
            };
            let writing = &mut live.writing[index];
            writing.ran = true;
            writing.drawn = None;
            if writing.shown.take().is_none() {
                return;
            }
            live.wake.clone()
        };
        if let Some(wake) = wake {
            wake();
        }
    }
}

/// The program that `source` is the end of: the one of which the most has arrived.
fn written(writing: &[Writing], source: &str) -> Option<usize> {
    (0..writing.len())
        .filter(|&index| !writing[index].ran && source.starts_with(writing[index].source()))
        .max_by_key(|&index| writing[index].source().len())
}

/// The new top-level layers on `page`, and its layers from before that are different now.
fn changed(before: &Document, after: &Document, page: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for (id, node) in &after.nodes {
        let old = before.nodes.get(id);
        if old == Some(node) || (old.is_none() && !after.roots.contains(id)) {
            continue;
        }
        if after.page_of(id) == Some(page) {
            targets.push(id.clone());
        }
    }
    targets
}

impl Host {
    /// Draws the live previews again after the document changed, so they show the user's edit.
    pub(super) fn redraw_live(&self) {
        let chats: Vec<_> = self.chats().values().filter_map(Weak::upgrade).collect();
        for chat in chats {
            chat.draw_live();
        }
    }
}
