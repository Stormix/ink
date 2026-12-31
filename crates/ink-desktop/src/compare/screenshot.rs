//! Compares the selected frame, at one moment, with a screenshot of a running app. Its design is
//! `design/Compare with screenshot.ink`. The picture is read here and goes nowhere else.

use std::sync::Arc;

use crate::widgets::Button;
use ink_scene::{
    Scene,
    film::film_moves,
    screenshot::{self, Comparison, Problem, Region, Settings, Shot},
};
use rune::{El, FileDialogOptions, Key, Pixels, TextEdit, Tx, col, row, text, text_input};
use rune_kit::{ButtonVariant, ControlSize, Dialog, SegmentedControl, Spinner};

use super::proof::{self, Difference};
use crate::{
    icons, link, motion,
    settings::{self, Panel, t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, mini},
};

const MAX_BYTES: u64 = 24 << 20;
const GAP: f32 = 8.;
/// Below this the fields take two rows.
const WIDE: f32 = 650.;

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Time,
    Scale,
    Left,
    Top,
    Tolerance,
}

impl Field {
    const ALL: [Self; 5] = [
        Self::Time,
        Self::Scale,
        Self::Left,
        Self::Top,
        Self::Tolerance,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Time => "Time",
            Self::Scale => "Scale",
            Self::Left => "Left",
            Self::Top => "Top",
            Self::Tolerance => "Tolerance",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::Time => "Milliseconds since the motion began, in the app and in the design",
            Self::Scale => "Screenshot pixels per unit of the design",
            Self::Left => "Where the frame starts in the screenshot, from its left edge",
            Self::Top => "Where the frame starts in the screenshot, from its top edge",
            Self::Tolerance => "How far a colour channel may be off, from 0 to 255",
        }
    }

    /// Its share of a wide row, and what is left of 688 is the button.
    fn width(self) -> f32 {
        match self {
            Self::Time => 128.,
            Self::Tolerance => 116.,
            _ => 92.,
        }
    }

    fn read(self, values: &Values) -> String {
        let whole = |value: Option<u32>| value.map(|px| tf("{0} px", &[&px.to_string()]));
        match self {
            Self::Time => values.at_ms.map(|ms| tf("{0} ms", &[&ms.to_string()])),
            Self::Scale => values.scale.map(times),
            Self::Left => whole(values.left),
            Self::Top => whole(values.top),
            Self::Tolerance => Some(values.tolerance.to_string()),
        }
        .unwrap_or_default()
    }

    /// Takes what was typed, with or without its unit. False when it is not a value for this.
    fn write(self, values: &mut Values, typed: &str) -> bool {
        let number = typed.trim().trim_end_matches(|c: char| !c.is_ascii_digit());
        let empty = typed.trim().is_empty();
        if number.is_empty() && !empty {
            return false;
        }
        let whole = |field: &mut Option<u32>| {
            if empty {
                *field = None;
                return true;
            }
            number.parse().map(|px| *field = Some(px)).is_ok()
        };
        match self {
            Self::Time if empty => values.at_ms = None,
            Self::Time => match number.parse::<f64>() {
                Ok(ms) if (0. ..=3_600_000.).contains(&ms) => values.at_ms = Some(ms),
                _ => return false,
            },
            Self::Scale if empty => values.scale = None,
            Self::Scale => match number.parse::<f32>() {
                Ok(scale) if (0.05..=8.).contains(&scale) => values.scale = Some(scale),
                _ => return false,
            },
            Self::Left => return whole(&mut values.left),
            Self::Top => return whole(&mut values.top),
            Self::Tolerance if empty => values.tolerance = 0,
            Self::Tolerance => match number.parse() {
                Ok(tolerance) => values.tolerance = tolerance,
                Err(_) => return false,
            },
        }
        true
    }
}

/// What the fields hold. Empty ones are worked out from the screenshot.
#[derive(Clone, Copy, Default, PartialEq)]
struct Values {
    at_ms: Option<f64>,
    scale: Option<f32>,
    left: Option<u32>,
    top: Option<u32>,
    tolerance: u8,
}

impl Values {
    /// `fitted` is the scale at which the frame is as wide as the screenshot.
    fn settings(self, fitted: f32) -> Settings {
        let is_placed = self.left.is_some() || self.top.is_some();
        Settings {
            at_ms: self.at_ms,
            scale: self.scale.or(is_placed.then_some(fitted)),
            origin: is_placed.then(|| [self.left.unwrap_or(0), self.top.unwrap_or(0)]),
            tolerance: self.tolerance,
            ..Settings::default()
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    /// Kept apart from the view, so that a field always has an editor.
    fields: [TextEdit; Field::ALL.len()],
    view: Option<View>,
}

struct View {
    tab: u64,
    frame: String,
    values: Values,
    overlay: bool,
    /// Tells a late picture apart from the one that was chosen last.
    chosen: u64,
    shot: Option<Result<Arc<Shot>, String>>,
    /// What the newest comparison was asked for.
    asked: Option<(Arc<Scene>, u64, Values)>,
    busy: bool,
    result: Option<Result<Done, Problem>>,
}

struct Done {
    revision: u64,
    values: Values,
    made: Comparison,
    design: Pixels,
    app: Pixels,
    diff: Pixels,
    differences: Vec<Difference>,
}

pub(crate) fn opened(s: &mut Ink, tx: &mut Tx) {
    let Some(frame) = s.single().map(str::to_owned) else {
        return settings::close(s);
    };
    let moves = film_moves(&s.committed().scene, &[&frame]);
    let values = Values {
        at_ms: moves.then(|| motion::elapsed(s).round()),
        ..Values::default()
    };
    s.ext.compare.shot = State {
        fields: Field::ALL.map(|field| TextEdit::new(field.read(&values))),
        view: Some(View {
            tab: s.tab_id,
            frame,
            values,
            overlay: false,
            chosen: 0,
            shot: None,
            asked: None,
            busy: false,
            result: None,
        }),
    };
    choose(s, tx);
}

fn choose(s: &mut Ink, tx: &mut Tx) {
    s.ext.compare.run += 1;
    let run = s.ext.compare.run;
    let options = FileDialogOptions {
        title: t("Choose a screenshot").into(),
        filters: vec![(
            t("Screenshot").into(),
            ["png", "jpg", "jpeg", "webp"].map(String::from).to_vec(),
        )],
        ..Default::default()
    };
    tx.open_files(options, move |s: &mut Ink, result, _| {
        if s.ext.compare.run != run || settings::showing(s) != Some(Panel::CompareScreenshot) {
            return;
        }
        let path = match result {
            Ok(paths) => paths.and_then(|paths| paths.into_iter().next()),
            Err(error) => {
                s.say(t("Couldn’t open the screenshot"), error.to_string());
                None
            }
        };
        let Some(view) = &mut s.ext.compare.shot.view else {
            return;
        };
        let Some(path) = path else {
            if view.shot.is_none() {
                settings::close(s);
            }
            return;
        };
        view.chosen = run;
        view.shot = None;
        view.busy = false;
        view.asked = None;
        view.result = None;
        s.link.run(
            move || {
                link::guard(|| {
                    let bytes = proof::read(&path, MAX_BYTES)?;
                    Shot::read(&bytes).map_err(anyhow::Error::msg)
                })
            },
            move |s, result, _| {
                if let Some(view) = &mut s.ext.compare.shot.view
                    && view.chosen == run
                {
                    view.shot = Some(result.map(Arc::new).map_err(|error| error.to_string()));
                }
            },
        );
    });
}

pub(super) fn close(s: &mut Ink) {
    s.ext.compare.shot.view = None;
}

/// Compares again when the design, the screenshot or a value changes.
pub(super) fn poll(s: &mut Ink) -> bool {
    let is_there = s
        .ext
        .compare
        .shot
        .view
        .as_ref()
        .is_some_and(|view| view.tab == s.tab_id && super::is_frame(s, &view.frame));
    if !is_there {
        settings::close(s);
        return true;
    }
    let (scene, revision) = (s.committed().scene.clone(), s.revision());
    let link = s.link.clone();
    let Some(view) = &mut s.ext.compare.shot.view else {
        return false;
    };
    let Some(Ok(shot)) = &view.shot else {
        return false;
    };
    let is_current = view.asked.as_ref().is_some_and(|(asked, at, values)| {
        Arc::ptr_eq(asked, &scene) && *at == revision && *values == view.values
    });
    if view.busy || is_current {
        return false;
    }
    let (shot, frame, values) = (shot.clone(), view.frame.clone(), view.values);
    let chosen = view.chosen;
    view.busy = true;
    view.asked = Some((scene.clone(), revision, values));
    link.run(
        move || {
            link::guard(|| Ok(draw(&scene, &frame, &shot, values, revision)))
                .unwrap_or_else(|error| Err(Problem::Other(error.to_string())))
        },
        move |s, result, _| {
            if let Some(view) = &mut s.ext.compare.shot.view
                && view.chosen == chosen
            {
                view.busy = false;
                view.result = Some(result);
            }
        },
    );
    true
}

fn draw(
    scene: &Scene,
    frame: &str,
    shot: &Shot,
    values: Values,
    revision: u64,
) -> Result<Done, Problem> {
    let across = scene.get(frame).map_or(1., |item| item.bounds.width);
    let settings = values.settings(shot.width as f32 / across.max(1.));
    let mut made = screenshot::compare(scene, frame, shot, &settings)?;
    let picture =
        |rgba: &mut Vec<u8>| Pixels::from_rgba(made.width, made.height, std::mem::take(rgba));
    let design = picture(&mut made.design);
    let app = picture(&mut made.app);
    let diff = picture(&mut made.heat);
    let differences = made.regions.iter().map(difference).collect();
    Ok(Done {
        revision,
        values,
        made,
        design,
        app,
        diff,
        differences,
    })
}

fn difference(region: &Region) -> Difference {
    let area = region.area;
    let pixels = grouped(region.different_pixels);
    Difference {
        node: Some(region.node_id.clone()),
        label: region.name.clone(),
        detail: tf(
            if region.different_pixels == 1 {
                "{0} pixel in {1} × {2} px at {3}, {4}"
            } else {
                "{0} pixels in {1} × {2} px at {3}, {4}"
            },
            &[
                &pixels,
                &area.width.to_string(),
                &area.height.to_string(),
                &area.x.to_string(),
                &area.y.to_string(),
            ],
        ),
    }
}

/// A count with a comma between thousands.
pub(super) fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn times(scale: f32) -> String {
    tf(
        "{0} ×",
        &[&((scale * 10_000.).round() / 10_000.).to_string()],
    )
}

/// Takes what is in a field, or puts back what it stands for.
fn commit(s: &mut Ink, field: Field) {
    let state = &mut s.ext.compare.shot;
    let Some(view) = &mut state.view else { return };
    let edit = &mut state.fields[field as usize];
    field.write(&mut view.values, &edit.text);
    let shown = field.read(&view.values);
    if edit.text != shown {
        *edit = TextEdit::new(shown);
    }
}

pub(crate) fn build(s: &Ink, layer: &mut Vec<El>) {
    let Some(view) = &s.ext.compare.shot.view else {
        return;
    };
    let k = &*kit();
    let [window, height] = s.view.size;
    let done = view.result.as_ref().and_then(|result| result.as_ref().ok());
    let wanted = done.map_or(720., |done| done.made.width as f32 * 2. + 80.);
    let width = wanted.clamp(720., 1200.).min(window - 32.);
    let mut body = col().w_full().px(16.).pb(15.).gap(12.);
    if let Some(Ok(_)) = &view.shot {
        body = body.child(fields(s, view, width));
    }
    body = match (&view.shot, &view.result) {
        (Some(Err(error)), _) => body
            .child(problem(t("This screenshot can’t be used"), t(error)))
            .child(change()),
        (Some(Ok(_)), Some(Ok(done))) => body
            .child(proof::previews(
                [&done.design, &done.app, &done.diff],
                [
                    t("Design"),
                    t("Screenshot"),
                    t("Screenshot with differences"),
                ],
                view.overlay,
                width,
                height - 90.,
            ))
            .child(numbers(done))
            .children(
                (!done.differences.is_empty())
                    .then(|| proof::list(s, &view.frame, done.revision, &done.differences)),
            ),
        (Some(Ok(_)), Some(Err(error))) => body.child(explain(error)),
        _ => body.child(
            col()
                .w_full()
                .h(80.)
                .center()
                .child(Spinner::new().build(k)),
        ),
    };
    let mut actions = row().items_start().gap(5.).mt(-3.).mr(-1.);
    if done.is_some() {
        let mode = SegmentedControl::new(
            &[t("Side by side"), t("Overlay")],
            Some(usize::from(view.overlay)),
        )
        .key("compare-screenshot/mode")
        .width(Some(160.))
        .label(t("Comparison view"))
        .on_pick(|s: &mut Ink, index, _| {
            if let Some(view) = &mut s.ext.compare.shot.view {
                view.overlay = index == 1;
            }
        });
        let mode = if mode.labels_fit(k) { mode } else { mode.fit() };
        actions = actions.child(mode.build(k).mt(1.));
    }
    let actions = actions.child(mini("close".into(), &icons::CLOSE, "Close", |s, _| {
        settings::close(s)
    }));
    let name = s
        .committed()
        .node(&view.frame)
        .map_or("", |node| node.name.as_str());
    let source = match &view.shot {
        Some(Ok(shot)) => tf(
            "{0}, screenshot of {1} × {2} px",
            &[name, &shot.width.to_string(), &shot.height.to_string()],
        ),
        _ => name.to_owned(),
    };
    Dialog::new("compare-screenshot", t("Compare with screenshot"))
        .open(true)
        .fit()
        .on_close(settings::close)
        .width(width)
        .description(source)
        .close_button(false)
        .header_action(actions)
        .body_padded(false)
        .body_scrollable(true)
        .child(body)
        .build(k, layer);
}

fn fields(s: &Ink, view: &View, width: f32) -> El {
    let line = || row().w_full().gap(GAP);
    let one = |field: Field| input(s, view, field);
    if width >= WIDE {
        let fields = Field::ALL.map(|field| one(field).grow(field.width()).w(field.width()));
        return line().children(fields).child(change().w(128.));
    }
    let third = (width - 32. - GAP * 2.) / 3.;
    let [time, scale, left, top, tolerance] = Field::ALL.map(|field| one(field).w(third));
    col()
        .w_full()
        .gap(GAP)
        .child(line().children([time, scale, left]))
        .child(line().children([top, tolerance, change().w(third)]))
}

fn change() -> El {
    Button::new(t("Change file…"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .skin_with(|skin| skin.shadows(Vec::new()))
        .on_press(choose)
        .build(&kit())
        .key("compare-screenshot/file")
        .h(CONTROL)
}

fn input(s: &Ink, view: &View, field: Field) -> El {
    let k = &*kit();
    let done = view.result.as_ref().and_then(|result| result.as_ref().ok());
    let automatic = match field {
        Field::Time => t("At rest").to_owned(),
        Field::Scale => done.map_or_else(|| t("Fit").to_owned(), |done| times(done.made.scale)),
        Field::Left | Field::Top => tf("{0} px", &["0"]),
        Field::Tolerance => String::new(),
    };
    let edit = text_input(
        &s.ext.compare.shot.fields[field as usize],
        k.ty.text_small_medium,
    )
    .key(format!("compare-screenshot/{}", field.label()))
    .single_line()
    .grow(1.)
    .min_w(0.)
    .pr(6.)
    .color(k.c.text_base)
    .placeholder(automatic, k.c.text_faint)
    .caret(k.c.text_base, ink().selection.alpha(0.4))
    .no_focus_ring()
    .select_all_on_focus(true)
    .label(t(field.help()))
    .on_edit(move |s: &mut Ink| &mut s.ext.compare.shot.fields[field as usize])
    .on_submit(move |s: &mut Ink, _| commit(s, field))
    .on_focus_change(move |s: &mut Ink, focused, _| {
        if !focused {
            commit(s, field);
        }
    })
    .on_input_key(move |s: &mut Ink, e, tx| {
        if !matches!(e.key, Key::Escape) {
            return false;
        }
        let state = &mut s.ext.compare.shot;
        if let Some(view) = &state.view {
            state.fields[field as usize] = TextEdit::new(field.read(&view.values));
        }
        tx.blur();
        true
    });
    row()
        .h(CONTROL)
        .min_w(0.)
        .items_center()
        .gap(8.)
        .pl(11.)
        .radius(k.radius.sm)
        .fill(ink().field)
        .focus_within_ring(1., 0., k.c.border_focus)
        .help(t(field.help()))
        .child(text(t(field.label())).font(k.ty.ui).color(k.c.text_muted))
        .child(edit)
}

fn numbers(done: &Done) -> El {
    let k = &*kit();
    let metrics = &done.made.metrics;
    let compared = grouped(metrics.compared_pixels);
    let count = metrics.different_pixels;
    let when = match done.values.at_ms {
        Some(ms) => tf(
            "{0} pixels compared at {1} ms",
            &[&compared, &ms.to_string()],
        ),
        None => tf("{0} pixels compared at rest", &[&compared]),
    };
    let (heading, detail) = if done.made.matches() {
        let detail = if metrics.inexact_pixels == 0 {
            when
        } else {
            let inexact = grouped(metrics.inexact_pixels);
            tf("{0}, {1} of them inexact", &[&when, &inexact])
        };
        let heading = if metrics.inexact_pixels == 0 {
            t("Every pixel matches")
        } else {
            t("Every pixel is within the tolerance")
        };
        (heading.to_owned(), detail)
    } else {
        let heading = if count == 1 {
            t("1 pixel differs").to_owned()
        } else {
            tf("{0} pixels differ", &[&grouped(count)])
        };
        let detail = tf(
            "{0}% of {1}. Largest difference {2} of 255, average {3}",
            &[
                &format!("{:.2}", metrics.different_percent),
                &compared,
                &metrics.largest.to_string(),
                &format!("{:.2}", metrics.mean),
            ],
        );
        (heading, detail)
    };
    let note = |words: String| text(words).font(k.ty.ui).color(k.c.text_muted).wrap();
    let hidden = done.made.region_count - done.made.regions.len();
    col()
        .w_full()
        .gap(4.)
        .child(
            text(heading)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap(),
        )
        .child(note(detail))
        .children(
            done.made
                .warnings
                .iter()
                .map(|words| note(t(words).to_owned())),
        )
        .children((hidden > 0).then(|| {
            note(tn(
                hidden,
                "{0} smaller place isn’t listed",
                "{0} smaller places aren’t listed",
            ))
        }))
}

fn problem(title: &str, advice: &str) -> El {
    let k = &*kit();
    col()
        .w_full()
        .py(4.)
        .gap(4.)
        .role("alert")
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).wrap())
        .child(text(advice).font(k.ty.ui).color(k.c.text_muted).wrap())
}

fn explain(error: &Problem) -> El {
    match error {
        Problem::NoMoment => problem(
            t("The time is missing"),
            t("This frame moves. Enter the time the screenshot was taken at."),
        ),
        Problem::Size {
            screenshot: [width, height],
            design: [across, down],
            scale,
            ..
        } => {
            let sizes = [width, height, across, down].map(ToString::to_string);
            let [width, height, across, down] = &sizes;
            let scale = (scale * 10_000.).round() / 10_000.;
            problem(
                t("The sizes don’t match"),
                &tf(
                    "The screenshot is {0} × {1} px. This frame is {2} × {3} px at {4}×. Use a screenshot of the same size, or set Scale, Left and Top to where the frame starts in it.",
                    &[width, height, across, down, &scale.to_string()],
                ),
            )
        }
        Problem::Other(error) => problem(t("These can’t be compared"), t(error)),
    }
}
