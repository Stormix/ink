//! Scrubbing owns a renderer, never a document or undo cursor.

use std::sync::{Arc, OnceLock};

use ink_owner::{Snapshot, activity::Event};
use rune::{Drag, El, ElementShader, Key, KeyEvent, Live, Phase, ShaderSpec, Tx, el, row, text};
use rune_kit::{Placement, Popover};

use super::{
    Mark, activate_mark, chip, details,
    marks::{RULER as WIDTH, ruler_step, ruler_x},
};
use crate::{
    chat::place::Foot,
    geometry::View,
    link::guard,
    overlay,
    render::Renderer,
    settings::{self, t, tf},
    state::{Ink, Open},
    theme::{ink, kit},
    wet::{self, Pours, Spring},
    widgets::bar,
};

const PANEL: &str = "history-strip-panel";
const TRACK: &str = "history-ruler";
const BASE: f32 = 44.;
const RISE: f32 = 19.;
const BUTTON: f32 = 125.;
const HELD: [f32; 2] = [1400., 70.];
const LOOSE: [f32; 2] = [420., 26.];
const RELEASE: [f32; 2] = [420., 22.];

fn mark_x(index: usize, count: usize) -> f32 {
    if count == 1 {
        WIDTH / 2.
    } else {
        ruler_x(index, count)
    }
}

pub(crate) struct Ruler {
    tab: u64,
    stamp: (u64, u64),
    marks: Vec<Mark>,
    index: usize,
    hill: Spring,
    last: Option<f64>,
    live: Live<[f32; 4]>,
    reading: Option<Arc<()>>,
    page: Option<Snapshot>,
    showing: bool,
    failed: bool,
    renderer: Renderer,
    view: View,
}

impl Ruler {
    fn target(&self) -> Option<&Arc<Event>> {
        match self.marks.get(self.index)? {
            Mark::Edit(e) if e.revision != self.stamp.0 => Some(e),
            _ => None,
        }
    }

    fn select(&mut self, index: usize, pointer: Option<f32>) {
        let x = pointer.unwrap_or_else(|| mark_x(index, self.marks.len()));
        self.hill.goal = x;
        self.hill.pull = if pointer.is_some() { HELD } else { RELEASE };
        if settings::reduced_motion() {
            self.hill = Spring::new(x, LOOSE);
        }
        if self.index != index {
            self.index = index;
            self.failed = false;
            self.page = None;
            if self.target().is_none() {
                self.showing = false;
            }
        }
    }
}

pub(super) fn fits(s: &Ink, foot: Foot) -> bool {
    let start = foot.page.end();
    let end = start + BUTTON + 8.;
    end <= foot.zoom.x
        && s.place()
            .ask
            .is_none_or(|r| end <= r.x || start >= r.end() + 8.)
}

fn close(s: &mut Ink) {
    if s.open == Some(Open::Select(PANEL)) {
        s.open = None;
    }
    s.ext.ruler = None;
}

fn toggle(s: &mut Ink, tx: &mut Tx) {
    if s.ext.ruler.is_some() {
        return close(s);
    }
    if !s.finish_drafts() {
        return;
    }
    let Some(stamp) = s.owner.activity_stamp() else {
        return;
    };
    let Ok(log) = s.owner.activity() else {
        return;
    };
    let mut marks: Vec<_> = log
        .events
        .into_iter()
        .filter(|e| e.lineage == stamp.1)
        .map(Mark::Edit)
        .collect();
    for spot in &s.ext.strip.plot.spots {
        if matches!(spot.mark, Mark::Checkpoint { .. }) {
            marks.push(spot.mark.clone());
        }
    }
    // A wall-clock correction must not reorder edits.
    marks.sort_by_key(|mark| match mark {
        Mark::Edit(e) => e.revision,
        Mark::Checkpoint { revision, .. } => *revision,
    });
    s.open = Some(Open::Select(PANEL));
    let index = marks.len().saturating_sub(1);
    let x = mark_x(index, marks.len());
    s.ext.ruler = Some(Box::new(Ruler {
        tab: s.tab_id,
        stamp,
        index,
        marks,
        hill: Spring::new(x, LOOSE),
        last: None,
        live: Live::new([x, BASE, RISE, 0.]),
        reading: None,
        page: None,
        showing: false,
        failed: false,
        renderer: Renderer::new(s.link.clone()),
        view: s.view,
    }));
    tx.focus_when_shown(TRACK, tx.by_keys());
}

fn review(s: &mut Ink, tx: &mut Tx) {
    let Some(r) = &s.ext.ruler else { return };
    let mark = r.marks.get(r.index).cloned();
    close(s);
    activate_mark(s, tx, mark);
}

pub(crate) fn capture(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.open != Some(Open::Select(PANEL)) || s.confirm.is_some() {
        return false;
    }
    let Some(r) = &mut s.ext.ruler else {
        return false;
    };
    let last = r.marks.len().saturating_sub(1);
    match &e.key {
        Key::Left => r.select(r.index.saturating_sub(1), None),
        Key::Right => r.select((r.index + 1).min(last), None),
        Key::Home => r.select(0, None),
        Key::End => r.select(last, None),
        Key::Enter => review(s, tx),
        Key::Text(value) if value == " " => review(s, tx),
        Key::Escape => {
            close(s);
            tx.focus("history-track", true);
        }
        Key::Tab => {
            let key = if tx.focused() == Some(TRACK) {
                "history-review"
            } else {
                TRACK
            };
            tx.focus(key, true);
        }
        _ => {}
    }
    tx.wake_at(tx.clock());
    true
}

pub(crate) fn ready(s: &Ink) -> bool {
    s.ext.ruler.as_ref().is_none_or(|r| {
        r.target()
            .is_none_or(|e| r.failed || (r.page.is_some() && r.renderer.ready(r.view, e.revision)))
    })
}

pub(crate) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let Some(r) = &s.ext.ruler else { return false };
    if s.open != Some(Open::Select(PANEL))
        || s.at_home
        || s.tab_id != r.tab
        || ink().wet.is_none()
        || s.owner.activity_stamp() != Some(r.stamp)
        || s.place().foot.is_none_or(|foot| !fits(s, foot))
    {
        close(s);
        return true;
    }
    let r = s.ext.ruler.as_mut().unwrap();
    let dt = r
        .last
        .map_or(1. / 120., |last| (now - last).clamp(0., 0.05)) as f32;
    let mut changed = r.hill.step(dt, 0.1);
    r.last = changed.then_some(now);
    if changed {
        tx.wake_at(now);
    }
    if r.failed {
        return changed;
    }
    if let Some(page) = &r.page {
        r.view.size = s.view.size;
        match r
            .renderer
            .update(&mut r.view, &page.scene, page.document.revision, now, tx)
        {
            Ok(draw) => {
                changed |= draw;
                if !r.showing && r.renderer.ready(r.view, page.document.revision) {
                    r.showing = true;
                    changed = true;
                }
            }
            Err(_) => {
                r.failed = true;
                changed = true;
            }
        }
    } else if r.reading.is_none()
        && let Some(event) = r.target().cloned()
    {
        // Keep only one read in flight. Once it finishes, poll follows the latest pointer.
        let request = Arc::new(());
        r.reading = Some(request.clone());
        let owner = s.owner.clone();
        let page_id = s.page_id.clone();
        let wanted = event.clone();
        s.link.run(
            move || {
                guard(|| {
                    let frozen = owner
                        .preview_history(&event)
                        .ok_or_else(|| anyhow::anyhow!("Unavailable"))?;
                    let snapshot = frozen.snapshot();
                    let doc = &snapshot.document;
                    let id = if doc.has_page(&page_id) {
                        &page_id
                    } else {
                        &doc.pages[0].id
                    };
                    snapshot.page(id).map_err(anyhow::Error::msg)
                })
            },
            move |s, result, _| {
                let Some(r) = &mut s.ext.ruler else { return };
                if r.reading
                    .as_ref()
                    .is_some_and(|id| Arc::ptr_eq(id, &request))
                {
                    r.reading = None;
                    if r.target().is_some_and(|e| Arc::ptr_eq(e, &wanted)) {
                        r.failed = result.is_err();
                        r.page = result.ok();
                    }
                }
            },
        );
    }
    changed
}

pub(crate) fn canvas(s: &Ink) -> Option<El> {
    let r = s.ext.ruler.as_ref()?;
    if s.open != Some(Open::Select(PANEL)) || r.failed || !r.showing {
        return None;
    }
    Some(
        el().key("history-canvas")
            .w_full()
            .h_full()
            .fill(ink().canvas)
            .label(t("History preview"))
            .on_layout(|s: &mut Ink, [_, _, w, h]| s.resized([w, h]))
            .child(overlay::dots())
            .child(overlay::artwork(&r.renderer, r.view)),
    )
}

pub(super) fn view(s: &Ink, foot: Foot, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let ruler = s
        .ext
        .ruler
        .as_ref()
        .filter(|_| s.open == Some(Open::Select(PANEL)));
    let recent = s.ext.strip.plot.spots.iter().rev().take(18).rev();
    let count = recent.len();
    let active = match ruler.and_then(|r| r.marks.get(r.index)) {
        Some(mark) => recent.clone().position(|spot| mark.same(&spot.mark)),
        None => count.checked_sub(1),
    };
    let future = ink().wet.unwrap().ruler_tick();
    let step = (90. / count.saturating_sub(1).max(1) as f32).min(9.);
    let mut ticks = el().size(95., 16.).inert();
    if count == 0 {
        ticks = ticks.child(el().absolute(0., 2.).size(5., 12.).fill(k.c.text_muted));
    }
    for (i, spot) in recent.enumerate() {
        let (top, h) = if active == Some(i) {
            (2., 12.)
        } else {
            (6., 4.)
        };
        let tick = if active.is_none_or(|at| i > at) {
            el().fill(future)
        } else {
            chip(&spot.mark)
        };
        ticks = ticks.child(tick.absolute(i as f32 * step, top).size(5., h));
    }
    let trigger = k
        .overlay_state(
            row().key("history-track"),
            rune_kit::State::Rest,
            ruler.is_some(),
            true,
        )
        .size(BUTTON - 6., 28.)
        .items_center()
        .pl(7.)
        .role("button")
        .label(t("Preview history"))
        .help(t("Preview history"))
        .help_above()
        .on_press(toggle)
        .child(ticks);
    let trigger = wet::quiet(
        "history-track",
        wet::From::Foot,
        ink().context.glass,
        trigger,
    );
    let mut panel = Popover::new(PANEL)
        .label(t("Preview history"))
        .open(ruler.is_some())
        .trigger(trigger)
        .placement(Placement::Top)
        .gutter(9.)
        .width(360.)
        .padding(8.)
        .close_on_escape(true)
        .on_close(close);
    if let Some(r) = ruler {
        panel = panel.child(track(r)).child(caption(s, r));
    }
    bar("history-strip")
        .size(BUTTON, foot.page.h)
        .pin(Some(foot.page.end()), Some(foot.page.y), None, None)
        .fill(ink().context.glass)
        .px(3.)
        .child(panel.pour_up(k, layer))
}

fn track(r: &Ruler) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let k = &*kit();
    let wet = ink().wet.unwrap();
    let count = r.marks.len();
    r.live.snap([r.hill.at, BASE, RISE, 0.]);
    let spec = SPEC.get_or_init(|| ShaderSpec::new(include_str!("../../../wet/hill.wgsl")));
    let line = el()
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .inert()
        .shader(
            ElementShader::new(spec.clone())
                .live_vec4(&r.live)
                .uniform_color(k.c.border_strong)
                .uniform_color(wet.blue)
                .uniform_color(wet.line),
        );
    let mut out = el()
        .key(TRACK)
        .mx(14.)
        .size(WIDTH, 76.)
        .cursor(rune::Cursor::ResizeEw)
        .role("slider")
        .label(t("Preview history"))
        .a11y_value(position(r))
        .focusable(true)
        .focus_ring(1.5, 0., k.c.border_focus)
        .child(line);
    if count == 0 {
        return out;
    }
    let stride = count.div_ceil((WIDTH / 7.) as usize);
    for i in (0..count)
        .step_by(stride)
        .filter(|i| *i != r.index)
        .chain([r.index])
    {
        let x = mark_x(i, count);
        let near = (-((x - r.hill.at) / 22.).powi(2)).exp();
        let side = if stride > 1 {
            4. + near * 3.
        } else {
            6. + near * 6.
        };
        let square = if i > r.index {
            el().fill(k.c.border_strong)
        } else {
            chip(&r.marks[i])
        };
        out = out.child(
            square
                .absolute(x - side / 2., BASE - near * RISE - side / 2.)
                .size(side, side)
                .pixel_snap(false)
                .inert(),
        );
    }
    out.on_drag(|s: &mut Ink, drag: &mut Drag, tx: &mut Tx| {
        if drag.cancelled() {
            return close(s);
        }
        let Some(r) = &mut s.ext.ruler else { return };
        if drag.phase == Phase::Down {
            tx.focus(TRACK, false);
        }
        let x = drag.x.clamp(0., WIDTH);
        r.select(
            ruler_step(x, r.marks.len()),
            (drag.phase != Phase::Up).then_some(x),
        );
        tx.wake_at(tx.clock());
    })
}

fn position(r: &Ruler) -> String {
    tf(
        "{0} of {1}",
        &[
            &(r.index + 1).min(r.marks.len()).to_string(),
            &r.marks.len().to_string(),
        ],
    )
}

fn caption(s: &Ink, r: &Ruler) -> El {
    let k = &*kit();
    let mark = r.marks.get(r.index);
    let (description, who) = match mark {
        Some(mark) => {
            let (author, _, description) = details(s, mark);
            (description, tf("{0}, {1}", &[author, &position(r)]))
        }
        None => (t("No steps yet").to_owned(), String::new()),
    };
    let title = if r.failed {
        t("This version isn’t available").to_owned()
    } else {
        description
    };
    let label = match mark {
        Some(Mark::Checkpoint { .. }) => t("Open checkpoints"),
        Some(Mark::Edit(_)) if r.target().is_some() => t("Review this version"),
        _ => t("Open history"),
    };
    k.interactive(
        row()
            .key("history-review")
            .w_full()
            .h(22.)
            .px(14.)
            .gap(9.)
            .center()
            .role("button")
            .label(label)
            .help(label)
            .focusable(true)
            .press_on_return()
            .focus_ring(1.5, -2., k.c.border_focus)
            .on_press(review)
            .child(text(title).font(k.ty.ui).min_w(0.).shrink().truncate())
            .child(
                text(who)
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
    )
}
