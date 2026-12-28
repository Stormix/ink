//! How a gradient mixes and repeats, and the free points of one, in the inspector.

use ink_model::{
    GradientStyle, HuePath, Interpolation, MAX_GRADIENT_POINTS, Point, Source, Spread, Stop,
};
use rune::{El, row, text};
use serde_json::json;

use super::{
    field::{Field, Part},
    handles::Mode,
    paints::{MAX_STOPS, add_stop, change_source, handle_toggle, reverse, widest_gap},
    picker,
    stack::Spot,
    texture::toggle,
};
use crate::{
    icons,
    settings::tn,
    state::Ink,
    theme::kit,
    widgets::{mini, select, word_pair},
};

const MIXES: [(&str, &str); 3] = [("srgb", "sRGB"), ("oklab", "OKLab"), ("oklch", "OKLCH")];
const HUES: [(&str, &str); 4] = [
    ("shorter", "Shorter"),
    ("longer", "Longer"),
    ("increasing", "Increasing"),
    ("decreasing", "Decreasing"),
];
const SPREADS: [(&str, &str); 3] = [("pad", "Once"), ("repeat", "Repeat"), ("mirror", "Mirror")];

pub fn points(source: &Source) -> Option<&Vec<Point>> {
    let points = &source.gradient_style()?.points;
    (!points.is_empty()).then_some(points)
}

pub fn points_mut(source: &mut Source) -> Option<&mut Vec<Point>> {
    match source {
        Source::Gradient {
            style: Some(style), ..
        } => Some(&mut style.points).filter(|points| !points.is_empty()),
        _ => None,
    }
}

/// The kind of a gradient that its shape doesn't tell.
pub fn kind(source: &Source) -> Option<&'static str> {
    let style = source.gradient_style()?;
    if !style.points.is_empty() {
        return Some("points");
    }
    style.diamond.then_some("diamond")
}

/// The style a paint of another kind takes along.
pub fn restyled(old: &Source, kind: &str, stops: usize) -> Option<GradientStyle> {
    let mut style = old.gradient_style().cloned().unwrap_or_default();
    style.diamond = kind == "diamond";
    if kind != "points" {
        style.points.clear();
    } else if style.points.len() != stops {
        style.points = vec![Point { x: 0.1, y: 0.1 }];
        while style.points.len() < stops.min(MAX_GRADIENT_POINTS) {
            style.points.push(widest_room(&style.points));
        }
    }
    (!style.is_plain()).then_some(style)
}

/// The place in the layer that is farthest from every point.
fn widest_room(points: &[Point]) -> Point {
    let near = |place: &Point| {
        let distance = |point: &Point| (point.x - place.x).hypot(point.y - place.y);
        points.iter().map(distance).fold(f32::MAX, f32::min)
    };
    let grid = (0..25).map(|index| Point {
        x: 0.1 + (index % 5) as f32 * 0.2,
        y: 0.1 + (index / 5) as f32 * 0.2,
    });
    grid.max_by(|a, b| near(a).total_cmp(&near(b)))
        .unwrap_or(Point { x: 0.5, y: 0.5 })
}

fn change_style(s: &mut Ink, spot: Spot, edit: impl Fn(&mut GradientStyle)) {
    change_source(s, spot, |source, _| {
        let Source::Gradient { style, .. } = source else {
            return false;
        };
        let mut new = style.clone().unwrap_or_default();
        edit(&mut new);
        *style = (!new.is_plain()).then_some(new);
        true
    });
}

/// The option a value is stored as.
fn name(value: impl serde::Serialize, options: &[(&'static str, &str)]) -> Option<&'static str> {
    let value = json!(value);
    let found = options.iter().find(|(id, _)| value == **id);
    found.map(|(id, _)| *id)
}

pub fn settings(s: &Ink, layer: &mut Vec<El>, spot: Spot, source: &Source) -> Vec<El> {
    let style = source.gradient_style().cloned().unwrap_or_default();
    let free = !style.points.is_empty();
    // Free points have no order to turn through the hues in.
    let (mixes, shown) = match style.interpolation {
        Interpolation::Oklch if free => (&MIXES[..2], Interpolation::Oklab),
        shown if free => (&MIXES[..2], shown),
        shown => (&MIXES[..], shown),
    };
    let mix = select(
        s,
        layer,
        "gradient-mix",
        "Mix",
        mixes,
        name(shown, mixes),
        move |s, picked, _| {
            let interpolation = serde_json::from_value(json!(picked)).unwrap_or_default();
            change_style(s, spot, |style| style.interpolation = interpolation);
        },
    );
    let mut out = vec![];
    if free {
        out.push(mix);
    } else {
        let spread = select(
            s,
            layer,
            "gradient-spread",
            "Repeat",
            &SPREADS,
            name(style.spread, &SPREADS),
            move |s, picked, _| {
                let spread: Spread = serde_json::from_value(json!(picked)).unwrap_or_default();
                change_style(s, spot, |style| style.spread = spread);
            },
        );
        out.push(word_pair(mix, spread));
    }
    if !free && style.interpolation == Interpolation::Oklch {
        out.push(select(
            s,
            layer,
            "gradient-hue",
            "Hue",
            &HUES,
            name(style.hue, &HUES),
            move |s, picked, _| {
                let hue: HuePath = serde_json::from_value(json!(picked)).unwrap_or_default();
                change_style(s, spot, |style| style.hue = hue);
            },
        ));
    }
    let dither = style.dither;
    out.push(toggle("Dither", dither, move |s| {
        change_style(s, spot, |style| style.dither = !dither);
    }));
    out
}

fn change_points(s: &mut Ink, spot: Spot, edit: impl Fn(&mut Vec<Stop>, &mut Vec<Point>) -> bool) {
    change_source(s, spot, |source, _| match source {
        Source::Gradient {
            stops,
            style: Some(style),
            ..
        } if style.points.len() == stops.len() => edit(stops, &mut style.points),
        _ => false,
    });
}

/// The colors of free points, in place of the stops.
pub fn point_rows(s: &Ink, layer: &mut Vec<El>, spot: Spot, stops: &[Stop]) -> Vec<El> {
    let k = &*kit();
    let add = mini(
        "gradient-point-add".into(),
        &icons::PLUS,
        "Add point",
        move |s, _| {
            change_points(s, spot, |stops, points| {
                let room = stops.len() < MAX_STOPS;
                if room {
                    let (gap, place) = (widest_gap(stops), widest_room(points));
                    let index = add_stop(stops, gap);
                    points.insert(index, place);
                }
                room
            });
        },
    );
    let mut out = vec![
        row()
            .gap(4.)
            .items_center()
            .child(
                text(tn(stops.len(), "{0} point", "{0} points"))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .truncate()
                    .grow(1.)
                    .min_w(0.),
            )
            .child(handle_toggle(s, spot, Mode::Gradient, "Edit on the canvas"))
            .child(reverse(spot))
            .child(add),
    ];
    for index in 0..stops.len().min(MAX_STOPS) {
        let color = picker::color(s, layer, Field::Color(spot, Part::Stop(index)));
        let remove = (stops.len() > 2).then(|| {
            mini(
                format!("remove-point/{index}"),
                &icons::MINUS,
                "Remove point",
                move |s, _| {
                    change_points(s, spot, |stops, points| {
                        let found = stops.len() > 2 && index < stops.len();
                        if found {
                            stops.remove(index);
                            points.remove(index);
                        }
                        found
                    });
                },
            )
        });
        out.push(
            row()
                .key(format!("point/{index}"))
                .gap(4.)
                .items_center()
                .child(color.grow(1.).min_w(0.))
                .children(remove),
        );
    }
    out
}
