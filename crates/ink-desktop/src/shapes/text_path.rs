//! Text on a path: its inspector section, the handle that slides it and the curves it starts with.
//! The reference is `design/Text on path.ink`.

use ink_model::{ArcShape, Command, Kind, Node, Patch, PathData, Point, Rect, TextAlign, TextPath};
use ink_paths::Track;
use ink_scene::Item;
use rune::{El, Shape};
use serde_json::json;

use super::{change, glyphs, sections::button};
use crate::{
    inspector::note,
    path,
    state::{Ink, patch},
    theme::ink,
    widgets::{choices, field, section as block, word_pair},
};

/// Inspector fields that `read` and `write` handle.
pub const FIELDS: [&str; 2] = ["text_slide", "text_lift"];

/// Distance of the handle from the curve, on the side away from the letters, on screen.
const INSET: f32 = 14.;
/// Room a new curve has beyond its text.
const SLACK: f32 = 1.04;

const STRAIGHT: usize = 0;
const CURVE: usize = 1;
const CIRCLE: usize = 2;

// Values

pub fn read(node: &Node, key: &str) -> Option<f32> {
    let style = node.text_path()?;
    match key {
        "text_slide" => Some(style.offset * 100.),
        "text_lift" => Some(style.lift),
        _ => None,
    }
}

pub fn write(node: &Node, key: &str, value: f32) -> Option<Patch> {
    let mut style = node.text_path()?;
    match key {
        "text_slide" => style.offset = (value / 100.).clamp(-1., 1.),
        "text_lift" => style.lift = value,
        _ => return None,
    }
    Some(follow(style))
}

fn follow(style: TextPath) -> Patch {
    patch([("shape", json!({ "text_path": style }))])
}

/// Leaves the curve on the layer, so choosing it again brings it back. Text on a path is one long
/// line, which only a box that fits it keeps.
fn straighten(node: &Node) -> Patch {
    let mut fields = patch([("shape", json!({ "text_path": null }))]);
    for (key, mode) in [
        ("width_mode", node.width_mode),
        ("height_mode", node.height_mode),
    ] {
        if mode == ink_model::Sizing::Fixed {
            fields.insert(key.into(), json!(ink_model::Sizing::Fit));
        }
    }
    fields
}

/// Sets a layer's text straight and forgets its curve, after every anchor was deleted.
pub fn remove_curve(s: &mut Ink, base: u64, id: &str) -> bool {
    let Some(node) = s.committed().node(id) else {
        return false;
    };
    let mut fields = straighten(node);
    fields.insert("path".into(), json!(PathData::default()));
    let commands = s.set(id, fields);
    s.apply_from(base, "Straighten text", commands)
}

fn is_closed(node: &Node) -> bool {
    let mut contours = node.path.contours.iter();
    contours
        .find(|contour| contour.anchors.len() > 1)
        .is_some_and(|contour| contour.closed)
}

fn kind(node: &Node) -> usize {
    match node.text_path() {
        None => STRAIGHT,
        Some(_) if is_closed(node) => CIRCLE,
        Some(_) => CURVE,
    }
}

// Curves

/// Where alignment puts text along its path, as a share of the length.
fn rest(node: &Node) -> f32 {
    match node.typography.align {
        TextAlign::Start | TextAlign::Left | TextAlign::Justify => 0.,
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.,
    }
}

/// The length of the longest line without wrapping.
fn text_length(item: &Item) -> f32 {
    let (mut longest, mut length) = (0_f32, 0.);
    for line in item.text.iter().flat_map(|text| &text.lines) {
        length += line.width;
        longest = longest.max(length);
        let through = item.node.text.get(..line.range.end);
        if through.is_some_and(|text| text.ends_with('\n')) {
            length = 0.;
        }
    }
    longest
}

/// The offset that puts the middle of the text at a distance along the track.
fn centered(node: &Node, length: f32, track: &Track, at: f32) -> f32 {
    let total = track.length();
    let middle = rest(node) * (total - length) + length / 2.;
    let away = (at - middle) / total;
    let away = if track.is_closed() {
        turned(away)
    } else {
        away
    };
    (away.clamp(-1., 1.) * 1000.).round() / 1000.
}

/// The shortest way round to the same place.
fn turned(share: f32) -> f32 {
    (share + 0.5).rem_euclid(1.) - 0.5
}

/// An arch or a circle that has room for the text, where the text is now.
fn bend(item: &Item, closed: bool) -> Option<Patch> {
    let node = &item.node;
    let length = text_length(item);
    let stored = !node.path.contours.is_empty() && node.text_path().is_none();
    if stored && is_closed(node) == closed {
        let track = Track::new(&node.path, false)?;
        let offset = if closed {
            centered(node, length, &track, 0.)
        } else {
            0.
        };
        let style = TextPath {
            offset,
            ..TextPath::default()
        };
        return Some(follow(style));
    }

    let least = node.font_size * 6.;
    let mut path = if closed {
        let size = (length * 1.15).max(least) / std::f32::consts::PI;
        let top = ArcShape {
            start: -90.,
            ..ArcShape::default()
        };
        ink_paths::arc(size, size, top)
    } else {
        let mut arch = ink_paths::parse("M0 0.4C0.3 0 0.7 0 1 0.4").ok()?;
        let size = (length * SLACK).max(least) / Track::new(&arch, false)?.length();
        ink_paths::scale(&mut arch, size, size);
        arch
    };
    let bounds = ink_paths::bounds(&path)?;
    let line = item.text.as_ref()?.lines.first();
    let (middle, top) = match line {
        Some(line) if node.text_path().is_none() => (line.x + line.width / 2., line.baseline),
        _ => (item.local.width / 2., 0.),
    };
    let left = middle - bounds.width / 2.;
    ink_paths::translate(&mut path, left - bounds.x, top - bounds.y);
    let style = TextPath {
        offset: if closed {
            centered(node, length, &Track::new(&path, false)?, 0.)
        } else {
            0.
        },
        ..TextPath::default()
    };
    Some(along(node, path, style))
}

/// A patch that sets text along a path in the layer's own space.
fn along(node: &Node, path: PathData, style: TextPath) -> Patch {
    let mut fields = follow(style);
    fields.insert("path".into(), json!(path));
    if node.view_box.is_some() {
        fields.insert("view_box".into(), json!(null));
    }
    fields
}

fn pick(s: &mut Ink, index: usize) {
    s.finish_drafts();
    let shown = s.committed();
    let commands: Vec<Command> = s
        .selection
        .iter()
        .filter_map(|id| {
            let item = shown.item(id)?;
            if kind(&item.node) == index {
                return None;
            }
            let fields = match index {
                STRAIGHT => straighten(&item.node),
                _ => bend(item, index == CIRCLE)?,
            };
            Some(s.set(id, fields))
        })
        .flatten()
        .collect();
    if commands.is_empty() {
        return;
    }
    let label = if index == STRAIGHT {
        "Straighten text"
    } else {
        "Curve text"
    };
    s.apply(label, commands);
}

fn switch_sides(s: &mut Ink) {
    change(s, "Switch sides", |node| {
        let mut style = node.text_path()?;
        style.flip = !style.flip;
        if !is_closed(node) {
            // The other side runs from the other end.
            style.offset = 0. - style.offset;
        }
        Some(follow(style))
    });
}

// A text and a shape

/// The text and the shape it can follow, when those two are selected.
fn couple(s: &Ink) -> Option<(&Item, &Item)> {
    let [a, b] = s.selection.as_slice() else {
        return None;
    };
    let shown = s.shown();
    let (a, b) = (shown.item(a)?, shown.item(b)?);
    let (text, shape) = if a.node.kind == Kind::Text {
        (a, b)
    } else {
        (b, a)
    };
    let fits = text.node.kind == Kind::Text
        && matches!(
            shape.node.kind,
            Kind::Path | Kind::Rectangle | Kind::Ellipse
        );
    fits.then_some((text, shape))
}

pub fn ready(s: &Ink) -> Result<(), &'static str> {
    match couple(s) {
        Some(_) => Ok(()),
        None => Err("Select a text and a path or shape first"),
    }
}

/// Copies the shape's outline into the text. The shape stays as it is.
pub fn join(s: &mut Ink) {
    s.finish_drafts();
    let Some((text, fields)) =
        couple(s).and_then(|(text, shape)| Some((text.node.id.clone(), fitted(text, shape)?)))
    else {
        return;
    };
    let commands = s.set(&text, fields);
    if s.apply("Put text on path", commands) {
        s.select(vec![text]);
    }
}

fn fitted(text: &Item, shape: &Item) -> Option<Patch> {
    let laid_out = Node {
        width: shape.local.width,
        height: shape.local.height,
        ..(*shape.node).clone()
    };
    let mut path = ink_paths::outline(&laid_out)?;
    path.contours.retain(|contour| contour.anchors.len() > 1);
    path.contours.truncate(1);
    let contour = path.contours.first_mut()?;
    let place = |at: Point| text.to_local(shape.to_world(at));
    for anchor in &mut contour.anchors {
        anchor.position = place(anchor.position);
        anchor.incoming = anchor.incoming.map(place);
        anchor.outgoing = anchor.outgoing.map(place);
    }
    // Letters stand outside a closed shape and upright on an open one.
    let ends = contour.anchors.first()?.position.x - contour.anchors.last()?.position.x;
    let corners: Vec<Point> = contour.anchors.iter().map(|a| a.position).collect();
    let flip = if contour.closed {
        turns_left(&corners)
    } else {
        ends > 0.
    };
    let track = Track::new(&path, flip)?;
    let length = text_length(text);
    let offset = if track.is_closed() {
        let bounds = ink_paths::bounds(&path)?;
        let top = Point {
            x: bounds.x + bounds.width / 2.,
            y: bounds.y,
        };
        centered(&text.node, length, &track, track.nearest(top))
    } else {
        0.
    };
    let style = TextPath {
        offset,
        flip,
        ..TextPath::default()
    };
    Some(along(&text.node, path, style))
}

/// Whether corners go round against the clock.
fn turns_left(corners: &[Point]) -> bool {
    let next = corners.iter().cycle().skip(1);
    let twice: f32 = corners
        .iter()
        .zip(next)
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum();
    twice < 0.
}

// Inspector

pub fn section(s: &Ink) -> Option<El> {
    if couple(s).is_some() {
        let put = button("text-on-path", "Put text on path", join);
        return Some(block("Path", vec![], vec![put]));
    }
    let shown = s.shown();
    let items: Vec<&Item> = s.selection.iter().filter_map(|id| shown.item(id)).collect();
    let first = items.first()?;
    if items.iter().any(|item| item.node.kind != Kind::Text) {
        return None;
    }
    let same = items
        .iter()
        .all(|item| kind(&item.node) == kind(&first.node));
    let mut body = vec![choices(
        "text-path",
        &[
            (&glyphs::TEXT_STRAIGHT, "Straight text"),
            (&glyphs::TEXT_CURVE, "Along a curve"),
            (&glyphs::TEXT_CIRCLE, "Around a circle"),
        ],
        same.then(|| kind(&first.node)),
        pick,
    )];
    if items.iter().all(|item| item.node.text_path().is_some()) {
        body.push(word_pair(
            field(
                s,
                "text_slide",
                "Slide",
                "Move along the path, as a percentage of its length",
            ),
            field(s, "text_lift", "Lift", "Distance from the path"),
        ));
        let sides = button("text-path-sides", "Switch sides", switch_sides);
        body.push(match s.single().map(str::to_owned) {
            Some(id) => word_pair(
                sides,
                button("edit-text-path", "Edit curve", move |s| path::begin(s, &id)),
            ),
            None => sides,
        });
    }
    let is_cut = |item: &&Item| {
        let text = item.text.as_ref();
        item.node.text_path().is_some()
            && text.is_some_and(|text| text.width > item.local.width + 0.5)
    };
    if items.iter().any(is_cut) {
        body.push(note(
            "Some letters don’t fit. Make the curve longer or the text smaller.",
        ));
    }
    Some(block("Path", vec![], body))
}

// Canvas

/// The path of a layer as its text runs along it, in the layer's own space.
fn track(node: &Node, size: Rect) -> Option<(Track, TextPath)> {
    let style = node.text_path()?;
    let guide = ink_paths::guide(node, size.width, size.height)?;
    Some((Track::new(&guide, style.flip)?, style))
}

/// Where the handle that slides the text is, in the layer's own space.
pub fn handle(node: &Node, size: Rect, zoom: f32) -> Option<Point> {
    let (track, style) = track(node, size)?;
    let mut share = rest(node) + style.offset;
    if !track.is_closed() {
        share = share.clamp(0., 1.);
    }
    let spot = track.at(share * track.length())?;
    let away = INSET / zoom;
    Some(Point {
        x: spot.point.x - spot.along.y * away,
        y: spot.point.y + spot.along.x * away,
    })
}

/// Slides text by what the pointer moved along the path, in whole or five percent steps.
pub fn slide(node: &Node, size: Rect, [from, to]: [Point; 2], coarse: bool) -> Option<Patch> {
    let (track, mut style) = track(node, size)?;
    let by = (track.nearest(to) - track.nearest(from)) / track.length();
    let step = if coarse { 20. } else { 100. };
    let snap = |share: f32| (share * step).round() / step;
    style.offset = if track.is_closed() {
        turned(snap(style.offset + by))
    } else {
        let rest = rest(node);
        snap(style.offset + by).clamp(-rest, 1. - rest)
    };
    Some(follow(style))
}

/// Shows the curve under the letters of the selected text.
pub fn overlay(s: &Ink, shape: Shape) -> Shape {
    if s.editing.is_some() {
        return shape;
    }
    let item = s.single().and_then(|id| s.shown().item(id));
    let Some(item) = item.filter(|item| item.visible) else {
        return shape;
    };
    match ink_paths::guide(&item.node, item.local.width, item.local.height) {
        Some(guide) => path::trace(s, shape, item, &guide, ink().selection),
        None => shape,
    }
}
