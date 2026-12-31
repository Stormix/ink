//! An open path's width is stored as a profile along its length, independent of anchor indices.

use std::collections::BTreeSet;

use ink_model::{
    Command, Contour, Kind, MAX_WIDTH_FACTOR, MAX_WIDTH_POINTS, Node, PathData, WidthPoint,
};
use ink_paths::{PointRef, Track};
use rune::{Color, El, LineCap, Path, Shape, StrokeStyle, row, text};
use rune_kit::headless::Slider;
use serde_json::json;

use super::{edited, to_world};
use crate::{
    inspector,
    settings::t,
    state::{Ink, Shown, patch},
    theme::{ink, kit},
    widgets,
};

const GAP: f32 = 13.;

pub(super) struct Drop {
    pub at: PointRef,
    pub tip: [f32; 2],
    from: [f32; 2],
    width: f32,
}

struct Profile {
    places: Vec<f32>,
    widths: Vec<f32>,
}

impl Profile {
    fn read(shown: &Shown, node: &Node) -> Option<Self> {
        let [contour] = node.path.contours.as_slice() else {
            return None;
        };
        let base = node.stroke.as_ref()?.width;
        if node.kind != Kind::Path || contour.closed || base <= 0. || shown.is_locked(&node.id) {
            return None;
        }
        let size = shown.local(&node.id)?;
        let path = ink_paths::curves(node, size.width, size.height)?;
        let mut segment = PathData {
            contours: vec![Contour::default()],
        };
        let mut places = vec![0.];
        let mut length = 0.;
        for pair in path.contours.first()?.anchors.windows(2) {
            let points = &mut segment.contours[0].anchors;
            points.clear();
            points.extend_from_slice(pair);
            length += Track::new(&segment, false).map_or(0., |line| line.length());
            places.push(length);
        }
        if length <= 0. {
            return None;
        }
        for at in &mut places {
            *at /= length;
        }
        let art = node.appearance.stroke.art();
        let widths = places.iter().map(|&at| base * art.width_at(at)).collect();
        Some(Self { places, widths })
    }

    fn mean(&self, selected: &BTreeSet<PointRef>) -> f32 {
        if selected.is_empty() {
            return self.widths.iter().sum::<f32>() / self.widths.len() as f32;
        }
        selected
            .iter()
            .filter_map(|pt| self.widths.get(pt.index))
            .sum::<f32>()
            / selected.len() as f32
    }

    fn fits(&self, node: &Node, chosen: &BTreeSet<PointRef>) -> bool {
        if chosen.is_empty() || chosen.len() == self.places.len() {
            return true;
        }
        let mut stops = node
            .appearance
            .stroke
            .width_profile
            .as_ref()
            .map(|p| p.iter().map(|p| p.at).collect::<Vec<_>>())
            .unwrap_or_else(|| vec![0., 1.]);
        for at in chosen.iter().filter_map(|pt| self.places.get(pt.index)) {
            if !stops.iter().any(|p| (p - at).abs() < 0.00001) {
                stops.push(*at);
                if stops.len() > MAX_WIDTH_POINTS {
                    return false;
                }
            }
        }
        true
    }
}

pub(super) fn drops(s: &Ink, shown: &Shown, node: &Node, chosen: &BTreeSet<PointRef>) -> Vec<Drop> {
    if chosen.is_empty() || ink().wet.is_none() {
        return vec![];
    }
    let Some(profile) = Profile::read(shown, node) else {
        return vec![];
    };
    if !profile.fits(node, chosen) {
        return vec![];
    }
    let anchors = &node.path.contours[0].anchors;
    let screen = |p| s.view.to_screen(to_world(shown, node, p));
    chosen
        .iter()
        .filter_map(|&at| {
            let i = at.index;
            let a = anchors.get(i)?;
            let before = a
                .incoming
                .unwrap_or_else(|| anchors[i.saturating_sub(1)].position);
            let after = a
                .outgoing
                .unwrap_or_else(|| anchors[(i + 1).min(anchors.len() - 1)].position);
            let [x, y] = screen(a.position);
            let [x0, y0] = screen(before);
            let [x1, y1] = screen(after);
            let (dx, dy) = (x1 - x0, y1 - y0);
            let width = *profile.widths.get(i)?;
            let offset = GAP + width * s.view.camera.zoom / 2.;
            let scale = offset / dx.hypot(dy);
            let tip = if scale.is_finite() {
                [x - dy * scale, y + dx * scale]
            } else {
                [x, y + offset]
            };
            Some(Drop {
                at,
                tip,
                from: [x, y],
                width,
            })
        })
        .collect()
}

pub(super) fn draw(mut shape: Shape, drops: Vec<Drop>) -> Shape {
    let Some(wet) = ink().wet else { return shape };
    let dash = StrokeStyle::new().with_dash_array([2., 2.]);
    for drop in drops {
        let [x, y] = drop.tip;
        let stem = Path::new().move_to(drop.from).line_to(drop.tip);
        let mark = Path::new()
            .move_to([x, y - 6.])
            .cubic_to([x + 1., y - 4.], [x + 4., y - 1.], [x + 4., y + 1.])
            .cubic_to([x + 4., y + 6.], [x - 4., y + 6.], [x - 4., y + 1.])
            .cubic_to([x - 4., y - 1.], [x - 1., y - 4.], [x, y - 6.])
            .close();
        shape = shape
            .stroke_path_styled(&stem, 1., &dash, Color::WHITE)
            .fill_path(&mark, wet.blue)
            .stroke_path(&mark, 1.2, LineCap::Butt, Color::WHITE);
    }
    shape
}

pub(super) fn drag(s: &mut Ink, point: PointRef, [x, y]: [f32; 2]) {
    let Some(ref node) = edited(s, s.committed()) else {
        return;
    };
    let selected = super::chosen(s);
    let Some(drop) = drops(s, s.committed(), node, &selected)
        .into_iter()
        .find(|d| d.at == point)
    else {
        return;
    };
    let radius = (x - drop.from[0]).hypot(y - drop.from[1]);
    let width = (2. * (radius - GAP) / s.view.camera.zoom).clamp(1., 160.);
    s.preview(commands(s, node, &selected, width, Some(drop.width)));
}

fn commands(
    s: &Ink,
    node: &Node,
    selected: &BTreeSet<PointRef>,
    width: f32,
    origin: Option<f32>,
) -> Vec<Command> {
    let Some(profile) = Profile::read(s.committed(), node) else {
        return vec![];
    };
    let Some(mut stroke) = node.stroke.clone() else {
        return vec![];
    };
    let base = stroke.width;
    let mut points = node
        .appearance
        .stroke
        .width_profile
        .clone()
        .unwrap_or_else(|| vec![WidthPoint::default(), WidthPoint { at: 1., width: 1. }]);
    for p in &mut points {
        p.width *= base;
    }
    if selected.is_empty() {
        let mean = profile.mean(selected);
        for p in &mut points {
            p.width = if mean > 0. {
                (p.width * width / mean).max(0.6)
            } else {
                width
            };
        }
    } else if selected.len() == profile.places.len() {
        for p in &mut points {
            p.width = origin
                .filter(|v| *v > 0.)
                .map_or(width, |v| (p.width * width / v).clamp(1., 160.));
        }
    } else {
        // Keep existing profile stops and add selected anchors before their neighbors.
        for pt in selected {
            let i = pt.index;
            let Some(&current) = profile.widths.get(i) else {
                continue;
            };
            let at = profile.places[i];
            let value = origin
                .filter(|v| *v > 0.)
                .map_or(width, |v| (current * width / v).clamp(1., 160.));
            if let Some(p) = points.iter_mut().find(|p| (p.at - at).abs() < 0.00001) {
                p.width = value;
            } else if points.len() < MAX_WIDTH_POINTS {
                points.push(WidthPoint { at, width: value });
            } else {
                return vec![];
            }
        }
        for pt in selected {
            let i = pt.index;
            for j in i.saturating_sub(1)..=(i + 1).min(profile.places.len() - 1) {
                let at = profile.places[j];
                if points.len() < MAX_WIDTH_POINTS
                    && !points.iter().any(|p| (p.at - at).abs() < 0.00001)
                {
                    points.push(WidthPoint {
                        at,
                        width: profile.widths[j],
                    });
                }
            }
        }
        points.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
    let peak = points.iter().map(|p| p.width).fold(0., f32::max);
    stroke.width = if selected.is_empty() { width } else { base }.max(peak / MAX_WIDTH_FACTOR);
    for point in &mut points {
        point.width = (point.width / stroke.width).min(MAX_WIDTH_FACTOR);
    }
    let mut style = node.appearance.stroke.clone();
    style.width_profile = (!points.iter().all(|p| p.width == 1.)).then_some(points);
    s.set(
        &node.id,
        patch([
            ("stroke", json!(stroke)),
            ("appearance", json!({"stroke": style})),
        ]),
    )
}

pub(super) fn control(s: &Ink, node: &Node, selected: &BTreeSet<PointRef>) -> Option<El> {
    ink().wet?;
    let profile = Profile::read(s.shown(), node)?;
    if !profile.fits(node, selected) {
        return Some(inspector::note(
            "This stroke has too many width stops. Select the whole path to change its thickness.",
        ));
    }
    let mean = profile.mean(selected);
    let label = t("Thickness");
    let shown = format!("{mean:.1}");
    let control = Slider::new("path/thickness", (mean / 60.).sqrt().min(1.))
        .range(0.0..=1.0)
        .step(0.005)
        .label(label)
        .value_text(shown.clone())
        .on_change(|s: &mut Ink, value, done| {
            let Some(ref node) = edited(s, s.committed()) else {
                return;
            };
            let edits = commands(
                s,
                node,
                &super::chosen(s),
                (60. * value * value).max(1.),
                None,
            );
            let grab = inspector::grab(s);
            if done {
                s.apply_from(grab.base, "Change path thickness", edits);
            } else {
                s.preview(edits);
            }
        })
        .on_cancel(Ink::cancel_preview);
    let k = &*kit();
    Some(
        row()
            .gap(8.)
            .items_center()
            .child(widgets::labeled_slider(control, label).grow(1.).min_w(0.))
            .child(
                text(shown)
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .mt(20.)
                    .truncate(),
            ),
    )
}
