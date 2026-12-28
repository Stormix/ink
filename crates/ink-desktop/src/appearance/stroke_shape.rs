//! The Stroke shape section: how a stroke's width changes, its brush, arrowheads and wiggle. The
//! reference is `design/Stroke shape.ink`.

use ink_model::{
    ARROW_SIZES, ArrowKind, Arrowhead, BRISTLES, Brush, BrushKind, Command, DOT_SPACING, Kind,
    MAX_GAPS, MAX_STROKE_SEED, MAX_WIDTH_FACTOR, MAX_WIGGLE, Node, StrokeStyle, WIGGLE_LENGTHS,
    WidthPoint,
};
use rune::El;
use serde_json::json;

use super::{
    act,
    field::{Field, build, linked},
    stack::edit_look,
    texture::toggle,
};
use crate::{
    overlay::number,
    state::Ink,
    widgets::{folded_section, select, word_pair},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    /// The width at the start, middle and end.
    Width(usize),
    Angle,
    Round,
    Bristles,
    Gaps,
    Spacing,
    Scatter,
    BrushSeed,
    /// The size of the arrowhead at the start or end.
    Arrow(usize),
    Size,
    Length,
    Uneven,
    Seed,
}

const PROFILES: [(&str, &str, [f32; 3]); 5] = [
    ("even", "Even", [1.; 3]),
    ("start", "Taper start", [0., 1., 1.]),
    ("end", "Taper end", [1., 1., 0.]),
    ("both", "Taper both ends", [0., 1., 0.]),
    ("middle", "Thin middle", [1., 0.3, 1.]),
];
const PLACES: [f32; 3] = [0., 0.5, 1.];
const BRUSHES: [(&str, &str); 4] = [
    ("none", "None"),
    ("nib", "Calligraphy"),
    ("bristle", "Dry brush"),
    ("dots", "Dots"),
];
const ARROWS: [(&str, &str); 6] = [
    ("none", "None"),
    ("line", "Arrow"),
    ("triangle", "Triangle"),
    ("circle", "Circle"),
    ("diamond", "Diamond"),
    ("bar", "Bar"),
];

/// The property a variable can drive.
pub fn path(node: &Node, knob: Knob) -> Option<String> {
    let style = &node.appearance.stroke;
    let part = match knob {
        Knob::Size if style.wiggle.is_some() => "wiggle.size",
        Knob::Length if style.wiggle.is_some() => "wiggle.length",
        Knob::Arrow(0) if style.start_arrow.is_some() => "start_arrow.size",
        Knob::Arrow(1) if style.end_arrow.is_some() => "end_arrow.size",
        Knob::Spacing if style.brush.is_some() => "brush.spacing",
        _ => return None,
    };
    Some(format!("appearance.stroke.{part}"))
}

pub fn read(node: &Node, knob: Knob) -> Option<String> {
    let style = &node.appearance.stroke;
    let brush = style.brush.as_ref();
    let wiggle = style.wiggle.as_ref();
    let arrows = [&style.start_arrow, &style.end_arrow];
    Some(match knob {
        Knob::Width(index) => number(widths(style)?[index] * 100.),
        Knob::Angle => number(brush?.angle),
        Knob::Round => number(brush?.roundness * 100.),
        Knob::Bristles => brush?.bristles.to_string(),
        Knob::Gaps => number(brush?.gaps * 100.),
        Knob::Spacing => number(brush?.spacing),
        Knob::Scatter => number(brush?.scatter * 100.),
        Knob::BrushSeed => brush?.seed.to_string(),
        Knob::Arrow(end) => number(arrows[end].as_ref()?.size),
        Knob::Size => number(wiggle?.size),
        Knob::Length => number(wiggle?.length),
        Knob::Uneven => number(wiggle?.uneven * 100.),
        Knob::Seed => wiggle?.seed.to_string(),
    })
}

pub fn write(s: &Ink, ids: &[String], knob: Knob, value: f32) -> Vec<Command> {
    edit_look(s, ids, |_, look| {
        set(&mut look.stroke, knob, value).then(Default::default)
    })
}

fn set(style: &mut StrokeStyle, knob: Knob, value: f32) -> bool {
    let share = (value / 100.).clamp(0., 1.);
    let seed = value.round().clamp(0., MAX_STROKE_SEED as f32) as u32;
    let within = |range: std::ops::RangeInclusive<f32>| value.clamp(*range.start(), *range.end());
    if let Knob::Width(index) = knob {
        let Some(mut widths) = widths(style) else {
            return false;
        };
        widths[index] = (value / 100.).clamp(0., MAX_WIDTH_FACTOR);
        style.width_profile = Some(points(widths));
        return true;
    }
    if let Knob::Arrow(end) = knob {
        let arrows = [&mut style.start_arrow, &mut style.end_arrow];
        let Some(arrow) = arrows.into_iter().nth(end).and_then(Option::as_mut) else {
            return false;
        };
        arrow.size = within(ARROW_SIZES);
        return true;
    }
    if let (Knob::Size | Knob::Length | Knob::Uneven | Knob::Seed, Some(wiggle)) =
        (knob, &mut style.wiggle)
    {
        match knob {
            Knob::Size => wiggle.size = value.clamp(0., MAX_WIGGLE),
            Knob::Length => wiggle.length = within(WIGGLE_LENGTHS),
            Knob::Uneven => wiggle.uneven = share,
            _ => wiggle.seed = seed,
        }
        return true;
    }
    let Some(brush) = &mut style.brush else {
        return false;
    };
    match knob {
        Knob::Angle => brush.angle = value.rem_euclid(360.),
        Knob::Round => brush.roundness = share,
        Knob::Bristles => {
            let count = value.round().max(0.) as u32;
            brush.bristles = count.clamp(*BRISTLES.start(), *BRISTLES.end());
        }
        Knob::Gaps => brush.gaps = share.min(MAX_GAPS),
        Knob::Spacing => brush.spacing = within(DOT_SPACING),
        Knob::Scatter => brush.scatter = share,
        Knob::BrushSeed => brush.seed = seed,
        _ => return false,
    }
    true
}

fn points(widths: [f32; 3]) -> Vec<WidthPoint> {
    let pairs = PLACES.into_iter().zip(widths);
    pairs.map(|(at, width)| WidthPoint { at, width }).collect()
}

/// The three widths the section edits. `None` for a profile with other points.
fn widths(style: &StrokeStyle) -> Option<[f32; 3]> {
    let Some(points) = &style.width_profile else {
        return Some([1.; 3]);
    };
    let fits = points.len() == 3 && points.iter().zip(PLACES).all(|(own, at)| own.at == at);
    fits.then(|| std::array::from_fn(|index| points[index].width))
}

fn profile(style: &StrokeStyle) -> &'static str {
    let widths = widths(style);
    let known = PROFILES.iter().find(|(.., own)| Some(*own) == widths);
    known.map_or("custom", |(id, ..)| id)
}

fn brush_name(style: &StrokeStyle) -> &'static str {
    style.brush.map_or("none", |brush| match brush.kind {
        BrushKind::Nib => "nib",
        BrushKind::Bristle => "bristle",
        BrushKind::Dots => "dots",
    })
}

fn arrow_name(arrow: Option<Arrowhead>) -> &'static str {
    arrow.map_or("none", |arrow| match arrow.kind {
        ArrowKind::Line => "line",
        ArrowKind::Triangle => "triangle",
        ArrowKind::Circle => "circle",
        ArrowKind::Diamond => "diamond",
        ArrowKind::Bar => "bar",
    })
}

/// Whether a layer has ends to put arrowheads on.
fn is_open(node: &Node) -> bool {
    match node.kind {
        Kind::Path => {
            let mut contours = node.path.contours.iter();
            contours.any(|contour| !contour.closed && contour.anchors.len() > 1)
        }
        // An arc without a thickness is a line.
        Kind::Ellipse => node.shape.arc.is_some_and(|arc| arc.inner >= 1.),
        _ => false,
    }
}

fn change(s: &mut Ink, edit: impl Fn(&mut StrokeStyle)) {
    act(s, "Change stroke", |s, ids| {
        edit_look(s, ids, |_, look| {
            edit(&mut look.stroke);
            Some(Default::default())
        })
    });
}

/// Nothing unless every selected layer has a stroke.
pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let shown = s.shown();
    let nodes: Vec<&Node> = s.selection.iter().filter_map(|id| shown.node(id)).collect();
    if nodes.is_empty() || nodes.iter().any(|node| node.stroke.is_none()) {
        return None;
    }
    let styles: Vec<&StrokeStyle> = nodes.iter().map(|node| &node.appearance.stroke).collect();
    let shared = |name: &dyn Fn(&StrokeStyle) -> &'static str| {
        let first = name(styles[0]);
        styles
            .iter()
            .all(|style| name(style) == first)
            .then_some(first)
    };
    let knob = |knob, label, help| build(s, Field::Line(knob), label, help);

    let current = shared(&profile);
    let mut options: Vec<_> = PROFILES.iter().map(|(id, name, _)| (*id, *name)).collect();
    if current == Some("custom") {
        options.push(("custom", "Custom"));
    }
    let mut body = vec![select(
        s,
        layer,
        "stroke-profile",
        "Width",
        &options,
        current,
        |s, wanted, _| {
            let Some((id, _, widths)) = PROFILES.iter().find(|(id, ..)| *id == wanted) else {
                return;
            };
            change(s, |style| {
                style.width_profile = (*id != "even").then(|| points(*widths));
            });
        },
    )];
    if current != Some("even") && styles.iter().all(|style| widths(style).is_some()) {
        let help = "Share of the stroke width";
        body.push(word_pair(
            knob(Knob::Width(0), "Start %", help),
            knob(Knob::Width(1), "Middle %", help),
        ));
        body.push(knob(Knob::Width(2), "End %", help));
    }

    let current = shared(&brush_name);
    body.push(select(
        s,
        layer,
        "stroke-brush",
        "Brush",
        &BRUSHES,
        current,
        |s, wanted, _| {
            let kind: Option<BrushKind> = serde_json::from_value(json!(wanted)).ok();
            change(s, |style| {
                if style.brush.map(|brush| brush.kind) != kind {
                    style.brush = kind.map(Brush::new);
                }
            });
        },
    ));
    body.extend(brush_settings(s, layer, current));

    if nodes.iter().all(|node| is_open(node)) {
        let ends: [(_, _, _, _, fn(&StrokeStyle) -> Option<Arrowhead>); 2] = [
            (
                "stroke-start",
                "Start arrow",
                "Start size",
                "Start arrow size",
                |own| own.start_arrow,
            ),
            (
                "stroke-end",
                "End arrow",
                "End size",
                "End arrow size",
                |own| own.end_arrow,
            ),
        ];
        for (end, (key, label, size, help, arrow)) in ends.into_iter().enumerate() {
            let current = shared(&|style| arrow_name(arrow(style)));
            let pick = move |s: &mut Ink, wanted: &str, _: &mut rune::Tx| {
                let kind: Option<ArrowKind> = serde_json::from_value(json!(wanted)).ok();
                change(s, |style| {
                    let own = if end == 0 {
                        &mut style.start_arrow
                    } else {
                        &mut style.end_arrow
                    };
                    let old = own.unwrap_or_default();
                    *own = kind.map(|kind| Arrowhead { kind, ..old });
                });
            };
            body.push(select(s, layer, key, label, &ARROWS, current, pick));
            if styles.iter().all(|style| arrow(style).is_some()) {
                body.push(linked(s, layer, Field::Line(Knob::Arrow(end)), size, help));
            }
        }
    }

    let wiggles = styles
        .iter()
        .all(|style| style.wiggle.is_some_and(|wiggle| wiggle.visible));
    body.push(toggle("Wiggle", wiggles, move |s| {
        change(s, |style| {
            style.wiggle.get_or_insert_default().visible = !wiggles;
        });
    }));
    if wiggles {
        let mut free = |knob, label, help| linked(s, layer, Field::Line(knob), label, help);
        body.push(word_pair(
            free(Knob::Size, "Size", "How far the line strays"),
            free(Knob::Length, "Length", "Distance between waves"),
        ));
        body.push(word_pair(
            knob(
                Knob::Uneven,
                "Uneven %",
                "0 is an even wave, 100 an unsteady hand",
            ),
            knob(Knob::Seed, "Seed", "Another number gives another line"),
        ));
    }
    Some(folded_section("stroke-shape", "Stroke shape", body))
}

fn brush_settings(s: &Ink, layer: &mut Vec<El>, kind: Option<&str>) -> Vec<El> {
    let knob = |knob, label, help| build(s, Field::Line(knob), label, help);
    let seed = || knob(Knob::BrushSeed, "Seed", "Another number gives another line");
    let tip = || {
        word_pair(
            knob(Knob::Angle, "Angle", "Direction of the long side"),
            knob(
                Knob::Round,
                "Round %",
                "Short side as a share of the long one",
            ),
        )
    };
    match kind {
        Some("nib") => vec![tip()],
        Some("bristle") => vec![
            word_pair(
                knob(Knob::Bristles, "Bristles", "Number of bristles"),
                knob(Knob::Gaps, "Gaps %", "How much of the line is left out"),
            ),
            seed(),
        ],
        Some("dots") => {
            let spacing = linked(
                s,
                layer,
                Field::Line(Knob::Spacing),
                "Spacing",
                "Distance between dots, in stroke widths",
            );
            let scatter = knob(
                Knob::Scatter,
                "Scatter %",
                "How far dots stray from the path",
            );
            vec![word_pair(spacing, scatter), tip(), seed()]
        }
        _ => vec![],
    }
}
