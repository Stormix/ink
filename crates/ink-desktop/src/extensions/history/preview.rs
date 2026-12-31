//! A preview owns its own camera and renderer. The tab, its presence and its undo log stay live.
mod canvas;
pub(super) mod frames;
mod panel;

use std::sync::Arc;

use ink_owner::{
    FrameVersion, HistoryPreview, Snapshot,
    activity::{Action, Event},
};
use rune::{Cx, El, Key, KeyEvent, Tx, el};

use super::time;
use crate::{
    extensions,
    files::Loaded,
    geometry::View,
    link::guard,
    render::Renderer,
    settings::{self, t, tf},
    state::Ink,
    tabs,
    theme::{ink, kit},
};

#[derive(PartialEq, Eq)]
enum Step {
    Reading,
    Reviewing,
    Confirm,
    Draft,
    Restore,
    FailedDraft,
    FailedRestore,
}

pub(crate) struct Preview {
    request: uuid::Uuid,
    version: FrameVersion,
    frame: Option<frames::Browse>,
    frozen: Option<Arc<HistoryPreview>>,
    page: Option<Snapshot>,
    page_id: String,
    view: View,
    renderer: Renderer,
    drag: ink_model::Camera,
    step: Step,
    observed: Option<(u64, u64)>,
    reading_events: bool,
    displayed: Option<(u64, u64)>,
    events: Vec<Arc<Event>>,
    strip: super::strip::Frozen,
    failed_image: bool,
}

impl Preview {
    fn event(&self) -> &Arc<Event> {
        let FrameVersion::Edit(event) = &self.version else {
            unreachable!("document history is always an edit")
        };
        event
    }

    fn stale(&self) -> bool {
        self.frozen
            .as_ref()
            .is_some_and(|p| self.observed != Some((p.head(), self.event().lineage)))
    }

    fn label(&self) -> String {
        let name = &self.frozen.as_ref().unwrap().snapshot().document.name;
        tf("{0} at {1}", &[name, &time::clock(self.version.time())])
    }

    fn busy(&self) -> bool {
        matches!(self.step, Step::Draft | Step::Restore)
    }
}

pub(crate) fn active(s: &Ink) -> bool {
    s.ext.preview.is_some() && !s.at_home && s.confirm.is_none()
}

pub(crate) fn busy(s: &Ink) -> bool {
    s.ext.preview.as_ref().is_some_and(|p| p.busy())
}

pub(crate) fn ready(s: &Ink) -> bool {
    super::strip::ruler::ready(s)
        && s.ext.preview.as_ref().is_none_or(|p| {
            !p.busy()
                && !p.reading_events
                && p.step != Step::Reading
                && (p.failed_image || p.renderer.ready(p.view, p.version.revision()))
        })
}

pub(crate) fn dismiss(s: &mut Ink) {
    s.ext.preview = None;
}

fn back(s: &mut Ink, tx: &mut Tx) {
    if busy(s) {
        return;
    }
    dismiss(s);
    tx.blur();
}

pub(crate) fn open(s: &mut Ink, tx: &mut Tx, event: Arc<Event>) {
    if busy(s) || s.confirm.is_some() || s.at_home || !s.finish_drafts() {
        return;
    }
    if !extensions::history_open(s) {
        extensions::open_history(s, tx);
    }
    if !extensions::history_open(s) {
        return;
    }
    if s.owner.activity_stamp() == Some((event.revision, event.lineage)) {
        back(s, tx);
        if matches!(event.action, Action::Edit) {
            extensions::show_edit(s, tx, event.revision);
        }
        return;
    }
    tx.blur();
    settings::navigate::stop(s);
    let owner = s.owner.clone();
    let request = uuid::Uuid::new_v4();
    let page_id = s.page_id.clone();
    let target = s
        .history
        .iter()
        .find(|e| e.revision == event.revision)
        .and_then(|e| e.target.clone());
    begin(s, request, FrameVersion::Edit(event.clone()), None);
    s.link.run(
        move || {
            guard(|| {
                let frozen = owner
                    .preview_history(&event)
                    .ok_or_else(|| anyhow::anyhow!("Unavailable"))?;
                let snapshot = frozen.snapshot();
                let doc = &snapshot.document;
                let page_id = target
                    .as_deref()
                    .and_then(|id| doc.page_of(id))
                    .map(str::to_owned)
                    .or_else(|| doc.has_page(&page_id).then_some(page_id))
                    .unwrap_or_else(|| doc.pages[0].id.clone());
                let page = snapshot.page(&page_id).map_err(anyhow::Error::msg)?;
                Ok((Arc::new(frozen), page_id, page))
            })
        },
        move |s, result, tx| {
            let Some(p) = s.ext.preview.as_mut().filter(|p| p.request == request) else {
                return;
            };
            let Ok((frozen, id, page)) = result else {
                let mark = p.event().clone();
                back(s, tx);
                if super::unavailable(s, tx, &mark) {
                    return;
                }
                s.fail(
                    t("This version isn’t available"),
                    t("Choose another edit or open a checkpoint."),
                );
                return;
            };
            p.page_id = id;
            p.page = Some(page);
            p.frozen = Some(frozen);
            p.step = Step::Reviewing;
            p.fit();
            tx.blur();
        },
    );
}

fn begin(s: &mut Ink, request: uuid::Uuid, version: FrameVersion, frame: Option<frames::Browse>) {
    s.ext.preview = Some(Box::new(Preview {
        request,
        version,
        frame,
        frozen: None,
        page: None,
        page_id: s.page_id.clone(),
        view: s.view,
        renderer: Renderer::new(s.link.clone()),
        drag: s.view.camera,
        step: Step::Reading,
        observed: None,
        reading_events: false,
        displayed: None,
        events: Vec::new(),
        strip: Default::default(),
        failed_image: false,
    }));
}

pub(crate) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let Some(p) = s.ext.preview.as_mut() else {
        return false;
    };
    let stamp = s.owner.activity_stamp();
    let mut changed = p.observed != stamp;
    p.observed = stamp;
    if p.frame.is_none() && p.displayed != stamp && !p.reading_events {
        p.reading_events = true;
        let selected = p.event().clone();
        let owner = s.owner.clone();
        s.link.run(
            move || {
                let day = time::date(selected.time_ms);
                let Ok(log) = owner.activity() else {
                    return Vec::new();
                };
                log.events
                    .into_iter()
                    .filter(|e| {
                        e.lineage == selected.lineage
                            && log.lineage == selected.lineage
                            && time::date(e.time_ms) == day
                    })
                    .collect()
            },
            {
                let request = p.request;
                move |s, events, tx| {
                    let Some(p) = s.ext.preview.as_mut() else {
                        return;
                    };
                    if p.request != request {
                        return;
                    }
                    p.reading_events = false;
                    if s.owner.activity_stamp() != stamp {
                        return;
                    }
                    let first = p.displayed.is_none();
                    p.displayed = stamp;
                    p.events = events;
                    p.strip = super::strip::frozen(&p.events, p.event());
                    if first
                        && let Some(i) = p
                            .events
                            .iter()
                            .rev()
                            .position(|e| Arc::ptr_eq(e, p.event()))
                    {
                        let before = if p.view.size[1] < 640. { 1 } else { 4 };
                        tx.scroll_to_instant(
                            "preview-events",
                            0.,
                            i.saturating_sub(before) as f32 * 58.,
                        );
                    }
                }
            },
        );
    }
    if p.stale() && p.step == Step::Confirm {
        p.step = Step::FailedRestore;
        tx.focus_when_shown("preview-review", true);
        changed = true;
    }
    if let Some(page) = &p.page
        && !p.failed_image
    {
        match p
            .renderer
            .update(&mut p.view, &page.scene, p.version.revision(), now, tx)
        {
            Ok(draw) => changed |= draw,
            Err(_) => {
                p.failed_image = true;
                changed = true;
            }
        }
    }
    changed
}

fn draft(s: &mut Ink, tx: &mut Tx) {
    let Some(p) = s.ext.preview.as_mut() else {
        return;
    };
    if p.busy() || matches!(p.step, Step::Confirm | Step::Reading) {
        return;
    }
    let Some(frozen) = p.frozen.clone() else {
        return;
    };
    let Ok(library) = s.library.clone() else {
        p.step = Step::FailedDraft;
        return;
    };
    let name = p.label();
    let request = p.request;
    p.step = Step::Draft;
    tx.blur();
    s.link.run(
        move || guard(|| library.draft_from_preview(&frozen, &name)),
        move |s, result, tx| {
            let current = s.ext.preview.as_mut().filter(|p| p.request == request);
            match result {
                Ok(owner) => {
                    let is_current = current.is_some();
                    if is_current {
                        back_after_write(s, tx);
                        extensions::close_drawer(s);
                    }
                    let prior = s.tab_id;
                    tabs::add(
                        s,
                        Loaded {
                            owner,
                            notes: vec![],
                        },
                    );
                    if is_current {
                        s.say(t("Draft open"), t("The original design is unchanged."));
                    } else {
                        tabs::activate(s, prior);
                    }
                }
                Err(_) => {
                    if let Some(p) = current {
                        p.step = Step::FailedDraft;
                        tx.focus_when_shown("preview-draft", true);
                    }
                }
            }
        },
    );
}

fn back_after_write(s: &mut Ink, tx: &mut Tx) {
    dismiss(s);
    tx.blur();
    crate::tabs_home::refresh(s);
}

fn confirm(s: &mut Ink, tx: &mut Tx) {
    let Some(p) = s.ext.preview.as_mut() else {
        return;
    };
    if p.busy() || p.step == Step::Reading || p.frozen.is_none() || p.failed_image || p.stale() {
        return;
    }
    p.step = Step::Confirm;
    tx.focus_when_shown("preview-cancel", true);
}

fn cancel(s: &mut Ink, tx: &mut Tx) {
    if let Some(p) = &mut s.ext.preview
        && p.step == Step::Confirm
    {
        p.step = Step::Reviewing;
        tx.focus_when_shown("preview-restore", true);
    }
}

fn restore(s: &mut Ink, tx: &mut Tx) {
    let Some(p) = s.ext.preview.as_mut() else {
        return;
    };
    if p.step != Step::Confirm {
        return;
    }
    let Some(frozen) = p.frozen.clone() else {
        return;
    };
    let owner = s.owner.clone();
    if owner.activity_stamp() != Some((frozen.head(), p.event().lineage)) {
        p.step = Step::FailedRestore;
        return;
    }
    p.step = Step::Restore;
    let request = p.request;
    tx.blur();
    s.link.run(
        move || {
            guard(|| {
                owner
                    .restore_preview(&frozen, &request.to_string())
                    .map_err(|failure| anyhow::anyhow!(failure.message))
            })
        },
        move |s, result, tx| {
            let Some(p) = s.ext.preview.as_mut().filter(|p| p.request == request) else {
                return;
            };
            match result {
                Ok(change) => {
                    back_after_write(s, tx);
                    s.reload();
                    extensions::show_edit(s, tx, change.revision);
                }
                Err(_) => {
                    p.step = Step::FailedRestore;
                    tx.focus_when_shown("preview-draft", true);
                }
            }
        },
    );
}

fn review(s: &mut Ink, tx: &mut Tx) {
    if busy(s) {
        return;
    }
    back(s, tx);
    s.reload();
    extensions::show_edit(s, tx, s.revision());
}

pub(crate) fn capture(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = &s.ext.preview else {
        return false;
    };
    if p.busy() {
        return true;
    }
    if p.step == Step::Confirm {
        match e.key {
            Key::Escape => cancel(s, tx),
            Key::Enter if tx.focused() == Some("preview-accept") => restore(s, tx),
            Key::Enter => cancel(s, tx),
            Key::Tab => {
                let key = if tx.focused() == Some("preview-cancel") {
                    "preview-accept"
                } else {
                    "preview-cancel"
                };
                tx.focus(key, true);
            }
            Key::Text(ref value) if value == " " => return false,
            _ => {}
        }
        return true;
    }
    match &e.key {
        Key::Escape => back(s, tx),
        Key::Tab => {
            if tx.focused().is_none() && p.frozen.is_some() {
                tx.focus("preview-draft", true);
            } else if e.mods.shift {
                tx.focus_previous_in("workspace", true);
            } else {
                tx.focus_next_in("workspace", true);
            }
        }
        Key::Command('+' | '=') => canvas::zoom(s, 1.25),
        Key::Command('-') => canvas::zoom(s, 0.8),
        Key::Command('0') => canvas::zoom(s, 1. / p.view.camera.zoom),
        Key::Enter => return false,
        Key::Text(value) if value == " " => return false,
        _ => {}
    }
    true
}

pub(crate) fn screen(s: &Ink, cx: &mut Cx<Ink>) -> Option<El> {
    let p = s.ext.preview.as_ref()?;
    let k = &*kit();
    cx.caption_color(k.c.text_base);
    cx.foreground(k.c.text_base);
    cx.keyboard_focus_only();
    cx.no_focus_rescue();
    let mut layers = vec![];
    if p.step == Step::Confirm {
        panel::confirmation(p, &mut layers);
    }
    let base = el()
        .key("workspace")
        .w_full()
        .h_full()
        .fill(ink().canvas)
        .font(k.ty.ui)
        .color(k.c.text_base)
        .on_layout(|s: &mut Ink, [_, _, w, h]| {
            s.view.size = [w, h];
            if let Some(p) = &mut s.ext.preview {
                p.view.size = [w, h];
            }
        })
        .child(canvas::view(s, p))
        .child(match &p.frame {
            Some(frame) => frames::panel(s, p, frame),
            None => panel::view(s, p),
        })
        .child(
            el().key("window-drag")
                .hit()
                .window_drag()
                .pin(Some(0.), Some(0.), Some(s.window_controls.get()[1]), None)
                .h(20.),
        );
    Some(rune_kit::root(base, layers))
}
