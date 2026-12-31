//! Checks of the page or the selection over time, in place of the keys. The reference is
//! `design/Motion checks.ink`.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::widgets::Button;
use ink_scene::film::{
    Cancel, FilmError,
    checks::{ABOUT, CheckLimits, CheckOptions, Finding, Level, Report, check_motion},
};
use rune::{Align, El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{ButtonVariant, Checkbox, ControlSize, Progress};

use super::{Sizes, can_show, seconds, seek, toggle};
use crate::{
    icons,
    inspector::note,
    link::guard,
    overlay::number,
    settings::{Action, Group, t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, dot, mini, select},
};

/// How often the panel hears about a running check.
const NEWS: Duration = Duration::from_millis(100);
const PAD: f32 = 14.;
const ROW: f32 = 34.;
/// The height of what a narrow panel says above its options.
const SHORT: f32 = 88.;

#[derive(Default)]
pub struct State {
    open: bool,
    options: CheckOptions,
    running: Option<Running>,
    /// Counts checks, so that news of an older one is dropped.
    count: u64,
    done: Option<Done>,
}

struct Running {
    number: u64,
    cancel: Cancel,
    done: u32,
    total: u32,
}

struct Done {
    tab: u64,
    page: String,
    revision: u64,
    report: Report,
    /// The finding that is unfolded.
    open: Option<usize>,
}

pub const CHECK: Action = Action {
    id: "check-motion",
    title: "Check motion",
    group: Group::Canvas,
    keys: "",
    words: "accessibility contrast flashing flicker reduced motion wcag safety timeline",
    ready: can_show,
    run: |s, tx| {
        if !s.ext.motion.timeline.open {
            toggle(s, tx);
        }
        s.ext.motion.timeline.checks.open = s.ext.motion.timeline.open;
    },
};

pub fn is_open(s: &Ink) -> bool {
    s.ext.motion.timeline.checks.open
}

pub(super) fn close(s: &mut Ink) {
    s.ext.motion.timeline.checks.open = false;
}

/// Swaps the keys and the checks.
pub fn switch(s: &Ink) -> El {
    let on = is_open(s);
    let button = mini(
        "timeline/checks".into(),
        &icons::PLAN,
        "Check motion",
        |s, _| {
            let state = &mut s.ext.motion.timeline.checks;
            state.open = !state.open;
        },
    );
    let button = button.a11y_selected(on);
    if on {
        button.fill(kit().c.surface_raised)
    } else {
        button
    }
}

fn done(s: &Ink) -> Option<&Done> {
    let done = s.ext.motion.timeline.checks.done.as_ref();
    done.filter(|done| done.tab == s.tab_id && done.page == s.page_id)
}

fn start(s: &mut Ink) {
    if s.ext.motion.timeline.checks.running.is_some() || !s.finish_drafts() {
        return;
    }
    let committed = s.committed();
    let scene = committed
        .pose
        .as_ref()
        .map_or(&committed.scene, |pose| &pose.scene);
    let (document, scene) = (committed.document.clone(), scene.clone());
    let (tab, page, revision) = (s.tab_id, s.page_id.clone(), s.revision());
    let ids = s.selection.clone();
    let state = &mut s.ext.motion.timeline.checks;
    state.count += 1;
    let (number, cancel) = (state.count, Cancel::default());
    state.running = Some(Running {
        number,
        cancel: cancel.clone(),
        done: 0,
        total: 0,
    });
    let options = state.options.clone();
    let link = s.link.clone();
    let told = Mutex::new(None::<Instant>);
    let progress = move |done: u32, total: u32| {
        let mut told = told.lock().unwrap_or_else(|error| error.into_inner());
        if done < total && told.is_some_and(|at| at.elapsed() < NEWS) {
            return;
        }
        *told = Some(Instant::now());
        link.post(Box::new(move |s, _| {
            let running = s.ext.motion.timeline.checks.running.as_mut();
            if let Some(running) = running.filter(|running| running.number == number) {
                (running.done, running.total) = (done, total);
            }
        }));
    };
    s.link.run(
        move || {
            guard(move || {
                let ids: Vec<_> = ids.iter().map(String::as_str).collect();
                let limits = CheckLimits::default();
                Ok(check_motion(
                    &document, &scene, &ids, &options, &limits, &cancel, &progress,
                )?)
            })
        },
        move |s, result: anyhow::Result<Report>, _| {
            let state = &mut s.ext.motion.timeline.checks;
            state.running.take_if(|running| running.number == number);
            match result {
                Ok(report) => {
                    let count = report.findings.len();
                    state.done = Some(Done {
                        tab,
                        page,
                        revision,
                        report,
                        open: None,
                    });
                    if !(super::is_shown(s) && is_open(s)) {
                        let what = tn(count, "{0} thing to look at", "{0} things to look at");
                        s.say(t("Motion check finished"), what);
                    }
                }
                Err(error) if error.downcast_ref() == Some(&FilmError::Cancelled) => {}
                Err(error) => s.fail(t("The motion couldn’t be checked"), format!("{error:#}")),
            }
        },
    );
}

fn cancel(s: &mut Ink) {
    if let Some(running) = &s.ext.motion.timeline.checks.running {
        running.cancel.cancel();
    }
}

/// Unfolds a finding and shows the moment it is about.
fn show(s: &mut Ink, index: usize) {
    let Some(done) = &mut s.ext.motion.timeline.checks.done else {
        return;
    };
    if done.open == Some(index) {
        done.open = None;
        return;
    }
    done.open = Some(index);
    let worst = done.report.findings.get(index).map(|found| found.worst_ms);
    if let Some(ms) = worst.filter(|_| done.report.moves) {
        seek(s, ms);
    }
}

fn find_layer(s: &mut Ink, id: &str) {
    if s.shown().node(id).is_some() {
        s.select(vec![id.to_owned()]);
    } else {
        s.say(
            t("That layer is gone"),
            t("Check again for the design as it is"),
        );
    }
}

pub fn build(s: &Ink, layer: &mut Vec<El>, sizes: Sizes) -> El {
    let is_wide = sizes.is_wide();
    let list = results(s, if is_wide { sizes.body() } else { SHORT });
    let own = options(s, layer, is_wide);
    let scroll = |key: &'static str, width: f32, body: Vec<El>| {
        col()
            .key(key)
            .w(width)
            .h(sizes.body())
            .shrink_by(0.)
            .scroll(ScrollSpec::default())
            .child(col().w_full().shrink_by(0.).children(body))
    };
    if !is_wide {
        return scroll("checks", sizes.width, vec![list, own]);
    }
    let edge = [0., 0., 0., 1.];
    let side = scroll("checks-side", sizes.side, vec![own]);
    row()
        .w_full()
        .h(sizes.body())
        .child(scroll("checks-results", sizes.rows(), vec![list]))
        .child(side.border_sides(edge, kit().c.border_base))
}

fn results(s: &Ink, height: f32) -> El {
    if s.ext.motion.timeline.checks.running.is_some() {
        return message(
            height,
            "Checking the motion",
            "You can keep working. The results are about the design as it was when the check began.",
        );
    }
    let Some(done) = done(s) else {
        if ink().wet.is_some()
            && let Some(summary) = summary(s, false)
        {
            return summary;
        }
        return message(
            height,
            "See how the motion reads",
            "Ink draws many moments and looks for low contrast, flashing and motion that some \
             people turn off.",
        );
    };
    let k = &*kit();
    let report = &done.report;
    let mut list = col().w_full().shrink_by(0.);
    for (index, found) in report.findings.iter().enumerate() {
        list = list.child(finding(index, found, done.open == Some(index)));
    }
    let mut below = vec![];
    if report.findings.is_empty() {
        let none = text(t("Nothing found in the moments Ink looked at"));
        below.push(none.font(k.ty.ui_medium).color(k.c.text_base).wrap());
    }
    if !report.skipped.is_empty() {
        let heading = text(t("Not checked")).font(k.ty.small).color(k.c.text_base);
        below.push(heading);
        below.extend(report.skipped.iter().map(|what| note(what)));
    }
    below.push(note(ABOUT));
    list.child(
        col()
            .w_full()
            .shrink_by(0.)
            .px(PAD)
            .pt(10.)
            .pb(12.)
            .gap(8.)
            .children(below),
    )
}

struct Moment {
    of: super::Of,
    property: ink_model::Animated,
    index: usize,
    name: String,
}

pub(super) fn reading(s: &Ink) -> El {
    summary(s, true).unwrap_or_else(|| {
        row().h(48.).items_center().px(PAD).child(
            text(t("Nothing moves on this page yet"))
                .font(kit().ty.ui)
                .color(kit().c.text_base),
        )
    })
}

fn summary(s: &Ink, compact: bool) -> Option<El> {
    use ink_model::KeyValue::Number;
    let mut first = f32::INFINITY;
    let mut end = 0_f64;
    let mut peak = 2_500.;
    let mut fastest = None;
    let mut flashing = None;
    for item in super::moving(s) {
        let node = &item.node;
        for (name, animation) in super::keys::known(&node.design.motion) {
            end = end.max(animation.end().unwrap_or(f64::INFINITY));
            for track in &animation.tracks {
                let moment = |index| Moment {
                    of: super::Of {
                        layer: node.id.clone(),
                        name: name.clone(),
                    },
                    property: track.property.clone(),
                    index,
                    name: node.name.clone(),
                };
                let mut reversals = 0;
                let mut previous = 0_f32;
                for (i, pair) in track.keys.windows(2).enumerate() {
                    let (a, b) = (&pair[0], &pair[1]);
                    let at = |key: &ink_model::Keyframe| super::keys::when(animation, key.at);
                    if a.value != b.value {
                        first = first.min(at(a).min(at(b)).max(0.));
                    }
                    let (Number(from), Number(to)) = (&a.value, &b.value) else {
                        continue;
                    };
                    let delta = to - from;
                    let duration = (b.at - a.at) * animation.ms;
                    match track.property.as_str() {
                        "x" | "y" if duration > 0. => {
                            let speed = delta.abs() * 1_000. / duration;
                            if speed > peak {
                                peak = speed;
                                fastest = Some(moment(i));
                            }
                        }
                        "opacity" => {
                            if duration > 340. || delta == 0. {
                                reversals = 0;
                                previous = 0.;
                                continue;
                            }
                            if delta * previous < 0. {
                                reversals += 1;
                            } else {
                                reversals = 0;
                            }
                            if reversals > 2 && flashing.is_none() {
                                flashing = Some(moment(i));
                            }
                        }
                        _ => {}
                    }
                    previous = delta;
                }
            }
        }
    }
    if !first.is_finite() {
        return None;
    }
    let k = &*kit();
    let start = if first <= 100. {
        t("Starts within 100 ms").to_owned()
    } else {
        tf("Nothing happens for {0}", &[&seconds(first)])
    };
    let duration = if !end.is_finite() {
        t("It never stops. People should be able to stop it").to_owned()
    } else if end > 4_000. {
        t("It takes longer than 4 s").to_owned()
    } else {
        tf("It ends in {0}", &[&seconds(end as f32)])
    };
    let speed = fastest.as_ref().map_or_else(
        || t("Nothing is too fast to follow").to_owned(),
        |at| tf("{0} is too fast to follow", &[&at.name]),
    );
    let flash = flashing.as_ref().map_or_else(
        || t("Nothing flashes").to_owned(),
        |at| tf("{0} flashes", &[&at.name]),
    );
    let mut list = col().w_full().shrink_by(0.).px(PAD).py(10.).gap(2.).child(
        text(t("How the motion reads"))
            .h(22.)
            .font(k.ty.ui_medium)
            .color(k.c.text_base),
    );
    for (index, (title, warning, target)) in [
        (start, first > 100., None),
        (speed, fastest.is_some(), fastest),
        (flash, flashing.is_some(), flashing),
        (duration, end > 4_000., None),
    ]
    .into_iter()
    .enumerate()
    {
        let glyph = if warning {
            &icons::ALERT
        } else {
            &icons::CHECK
        };
        let line = row()
            .w_full()
            .h(32.)
            .items_center()
            .gap(8.)
            .child(icon(glyph, 16.).color(k.c.icon_muted))
            .child(
                text(title.clone())
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .help(title.clone());
        let line = if let Some(target) = target {
            k.interactive(
                line.key(format!("timeline/show/{index}"))
                    .role("button")
                    .label(tf("Show key for {0}", &[&target.name]))
                    .keyboard_focus_only()
                    .child(text(t("Show")).font(k.ty.ui_medium).color(k.c.text_base)),
            )
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.open = None;
                close(s);
                find_layer(s, &target.of.layer);
                s.ext.motion.timeline.toggled.remove(&target.of.layer);
                super::lanes::show(s, &target.of, &target.property, target.index);
                tx.focus(super::PANEL, false);
            })
        } else {
            line
        };
        list = list.child(line);
    }
    if compact {
        return Some(list);
    }
    Some(list.child(note(
        "Based on this page’s keys. Run a check to inspect the rendered frames.",
    )))
}

fn message(height: f32, title: &str, about: &str) -> El {
    let k = &*kit();
    col()
        .w_full()
        .h(height)
        .shrink_by(0.)
        .px(28.)
        .gap(8.)
        .center()
        .child(text(t(title)).font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            text(t(about))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .align(Align::Center)
                .wrap(),
        )
}

fn finding(index: usize, found: &Finding, open: bool) -> El {
    let k = &*kit();
    let (glyph, font) = if open {
        (&icons::CHEVRON_DOWN, k.ty.ui_medium)
    } else {
        (&icons::CHEVRON_RIGHT, k.ty.ui)
    };
    let (mark, kind) = if found.is_warning {
        (dot(k.c.warning.icon, 8.), "Misses a guideline")
    } else {
        let ring = el().size(8., 8.);
        (ring.border(1.5, k.c.icon_muted), "Worth a look")
    };
    let head = row()
        .key(format!("checks/{index}"))
        .w_full()
        .h(ROW)
        .shrink_by(0.)
        .pl(12.)
        .pr(PAD)
        .gap(8.)
        .items_center();
    let head = k
        .interactive(head)
        .role("button")
        .label(format!("{}. {}", t(kind), found.title))
        .expanded(open)
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| show(s, index))
        .child(icon(glyph, 12.).color(k.c.icon_muted))
        .child(mark.shrink_by(0.))
        .child(
            text(found.title.clone())
                .font(font)
                .color(k.c.text_base)
                .min_w(0.)
                .truncate()
                .grow(1.),
        )
        .child(
            text(seconds(found.worst_ms as f32))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .shrink_by(0.),
        );
    let whole = col()
        .w_full()
        .shrink_by(0.)
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(head);
    if open {
        whole.fill(k.c.layer_01).child(details(index, found))
    } else {
        whole
    }
}

fn details(index: usize, found: &Finding) -> El {
    let k = &*kit();
    let layers = found.layers.iter().enumerate().map(|(at, layer)| {
        let id = layer.id.clone();
        let name = row()
            .key(format!("checks/{index}/{at}"))
            .h(24.)
            .px(8.)
            .items_center()
            .radius(k.radius.sm)
            .fill(ink().field);
        k.interactive(name)
            .hover(k.c.hover)
            .role("button")
            .label(tf("Select {0}", &[&layer.name]))
            .help(t("Select this layer"))
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| find_layer(s, &id))
            .child(
                text(layer.name.clone())
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .max_w(160.)
                    .truncate(),
            )
    });
    let advice = text(t(found.advice)).font(k.ty.small).color(k.c.text_base);
    col()
        .w_full()
        .shrink_by(0.)
        .pl(52.)
        .pr(PAD)
        .pt(2.)
        .pb(12.)
        .gap(8.)
        .child(note(&found.detail))
        .child(advice.wrap())
        .child(row().w_full().gap(6.).flex_wrap().children(layers))
}

fn options(s: &Ink, layer: &mut Vec<El>, is_wide: bool) -> El {
    let body = match &s.ext.motion.timeline.checks.running {
        Some(running) => progress(running),
        None => choices(s, layer, is_wide),
    };
    col()
        .w_full()
        .shrink_by(0.)
        .px(PAD)
        .py(12.)
        .gap(8.)
        .children(body)
}

fn progress(running: &Running) -> Vec<El> {
    let k = &*kit();
    let Running { done, total, .. } = *running;
    let words = if total == 0 {
        t("Getting ready").to_owned()
    } else {
        tf(
            "Looking at moment {0} of {1}",
            &[&(done + 1).min(total).to_string(), &total.to_string()],
        )
    };
    let part = (total > 0).then(|| done as f32 / total as f32);
    let stop = Button::new(t("Cancel check"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut Ink, _: &mut Tx| cancel(s))
        .build(k);
    vec![
        Progress::new(part)
            .value_text(words.clone())
            .build(k)
            .key("checks/progress")
            .label(t("Checking motion")),
        note(&words),
        stop.key("checks/cancel").h(CONTROL).w_full(),
    ]
}

fn choices(s: &Ink, layer: &mut Vec<El>, is_wide: bool) -> Vec<El> {
    let k = &*kit();
    let chosen = &s.ext.motion.timeline.checks.options;
    let boxes = [
        choice("contrast", "Contrast", chosen.contrast, |to| {
            &mut to.contrast
        }),
        choice("flashing", "Flashing", chosen.flashing, |to| {
            &mut to.flashing
        }),
        choice(
            "reduced-motion",
            "Reduced motion",
            chosen.reduced_motion,
            |to| &mut to.reduced_motion,
        ),
    ];
    let boxes = if is_wide {
        col().w_full().children(boxes)
    } else {
        row().w_full().gap(16.).flex_wrap().children(boxes)
    };
    let current = if chosen.level == Level::Aa {
        "aa"
    } else {
        "aaa"
    };
    let level = select(
        s,
        layer,
        "checks-level",
        "Contrast",
        &[("aa", "AA, 4.5 to 1"), ("aaa", "AAA, 7 to 1")],
        Some(current),
        |s: &mut Ink, id: &str, _: &mut Tx| {
            s.ext.motion.timeline.checks.options.level = match id {
                "aaa" => Level::Aaa,
                _ => Level::Aa,
            };
        },
    );
    let known = done(s);
    let is_stale = known.is_some_and(|done| done.revision != s.revision());
    let label = match (s.selection.is_empty(), known.is_some()) {
        (true, false) => "Check page",
        (true, true) => "Check page again",
        (false, false) => "Check selection",
        (false, true) => "Check selection again",
    };
    let is_main = known.is_none() || is_stale;
    let go = Button::new(t(label))
        .variant(if is_main {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Neutral
        })
        .control_size(ControlSize::Regular)
        .disabled(!(chosen.contrast || chosen.flashing || chosen.reduced_motion))
        .on_press(|s: &mut Ink, _: &mut Tx| start(s))
        .build(k);
    let mut out = vec![boxes, level, go.key("checks/start").h(CONTROL).w_full()];
    if is_stale {
        out.push(note("The design changed since this check."));
    } else if let Some(done) = known {
        out.push(note(&looked_at(&done.report)));
    }
    out
}

fn choice(key: &str, label: &str, on: bool, field: fn(&mut CheckOptions) -> &mut bool) -> El {
    row()
        .key(format!("checks/{key}"))
        .h(24.)
        .items_center()
        .child(
            Checkbox::new(on)
                .label(t(label))
                .on_toggle(move |s: &mut Ink| {
                    *field(&mut s.ext.motion.timeline.checks.options) = !on;
                })
                .build(&kit()),
        )
}

fn looked_at(report: &Report) -> String {
    let count = |count: usize, one: &str, many: &str| tn(count, one, many);
    let moments = count(report.contrast_at.len(), "{0} moment", "{0} moments");
    if !report.moves {
        return t("Nothing here moves, so only contrast was checked.").into();
    }
    let pictures = count(
        report.flash_frames as usize,
        "{0} picture for flashing",
        "{0} pictures for flashing",
    );
    let [from, to] = [report.start_ms, report.end_ms].map(|ms| number(ms as f32 / 1000.));
    match (report.contrast_at.is_empty(), report.flash_frames == 0) {
        (false, false) => tf(
            "Looked at {0} and {1}, from {2} to {3} s.",
            &[&moments, &pictures, &from, &to],
        ),
        (true, false) => tf(
            "Looked at {0}, from {1} to {2} s.",
            &[&pictures, &from, &to],
        ),
        (false, true) => tf("Looked at {0}, from {1} to {2} s.", &[&moments, &from, &to]),
        (true, true) => tf("Looked from {0} to {1} s.", &[&from, &to]),
    }
}
