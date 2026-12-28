//! Takes a layer along the curve of a path layer. The curve is copied, so changing or deleting that
//! layer later leaves the motion as it is.

use ink_model::{Animated, Kind, Outline, PathData, Point, Route, Track};
use rune::{El, Shape, StrokeStyle, el, row, text};
use rune_kit::Switch;

use super::{Of, change, focus, is_shown, keys, pick, rest, write};
use crate::{
    path::dot,
    settings::t,
    state::Ink,
    theme::{ink, kit},
};

/// The most path layers the menu offers.
const MOST: usize = 8;
const THUMB: f32 = 14.;

fn along() -> Animated {
    Animated::new("along").expect("a property every version of this knows")
}

/// Path layers on the page that the selected layer could follow, front to back.
pub fn choices(s: &Ink) -> Vec<(String, String)> {
    let Some(own) = s.single() else {
        return vec![];
    };
    let items = s.committed().scene.items.iter().rev();
    let paths = items.filter(|item| {
        let mut contours = item.node.path.contours.iter();
        item.visible
            && item.node.kind == Kind::Path
            && item.node.id != own
            && contours.any(|contour| contour.anchors.len() > 1)
    });
    let named = paths.map(|item| (item.node.id.clone(), item.node.name.clone()));
    named.take(MOST).collect()
}

/// Where the middle of a layer rests, in the space of its parent.
fn middle(item: &ink_scene::Item) -> Point {
    Point {
        x: item.local.x + item.local.width / 2.,
        y: item.local.y + item.local.height / 2.,
    }
}

fn mapped(path: &PathData, to: impl Fn(Point) -> Point) -> PathData {
    let mut path = path.clone();
    for anchor in path.contours.iter_mut().flat_map(|own| &mut own.anchors) {
        anchor.position = to(anchor.position);
        anchor.incoming = anchor.incoming.map(&to);
        anchor.outgoing = anchor.outgoing.map(&to);
    }
    path
}

/// The first curve of a path layer, as seen from the middle of another layer.
fn route(s: &Ink, id: &str, path: &str) -> Option<Outline> {
    let (item, guide) = (rest(s, id)?, rest(s, path)?);
    let parent = item.parent.as_ref().and_then(|parent| rest(s, parent));
    let from = middle(item);
    let curve = mapped(&guide.node.path, |point| {
        let world = guide.path_to_world(point);
        let own = parent.map_or(world, |parent| parent.to_local(world));
        Point {
            x: own.x - from.x,
            y: own.y - from.y,
        }
    });
    let contours = curve.contours.into_iter();
    let first = contours.filter(|own| own.anchors.len() > 1).take(1);
    let outline = Outline::new(&PathData {
        contours: first.collect(),
    });
    (!outline.is_empty()).then_some(outline)
}

/// Sends the selected layer along a path from its start to its end.
pub fn follow(s: &mut Ink, path: &str) {
    if !s.finish_drafts() {
        return;
    }
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    let (Some(d), Some(item)) = (route(s, &id, path), rest(s, &id)) else {
        return;
    };
    let motion = &item.node.design.motion;
    let name = keys::known(motion)
        .find(|(_, animation)| animation.path.is_some())
        .map(|(name, _)| name.clone());
    let name = name.or_else(|| keys::target(motion, &along()));
    let known = name.as_ref().and_then(|name| motion[name].known().cloned());
    let mut animation = known.unwrap_or_else(|| keys::fresh(0.));
    let turn = animation.path.as_ref().is_some_and(|path| path.turn);
    animation.path = Some(Route { d, turn });
    if animation.track(&along()).is_none() {
        let key = |at: f32| ink_model::Keyframe {
            at,
            value: at.into(),
            easing: None,
        };
        animation.tracks.push(Track {
            property: along(),
            keys: vec![key(0.), key(1.)],
            relative: false,
        });
    }
    let of = Of {
        layer: id,
        name: name.unwrap_or_else(|| keys::free_name(motion)),
    };
    let base = s.revision();
    write(s, base, &of, "Follow path", Some(animation), true);
    pick(s, &of, vec![]);
    s.ext.motion.timeline.chosen = Some(of.name);
}

/// Whether the layer turns with its path, for an animation that follows one.
pub fn turns(s: &Ink, of: &Of) -> Option<El> {
    let animation = super::animation(s, of)?;
    let route = animation.path.as_ref()?;
    animation.track(&along())?;
    let k = &*kit();
    let label = "Turn with path";
    let own = of.clone();
    let switch = Switch::new(route.turn)
        .key("timeline/turn")
        .label(t(label))
        .hide_label()
        .on_toggle(move |s: &mut Ink| {
            change(s, &own, "Turn with path", |animation| {
                if let Some(route) = &mut animation.path {
                    route.turn = !route.turn;
                }
            });
        });
    let name = text(t(label))
        .font(k.ty.ui)
        .color(k.c.text_base)
        .truncate()
        .grow(1.)
        .min_w(0.);
    let line = row().w_full().h(28.).gap(8.).items_center();
    Some(line.child(name).child(switch.build(k)))
}

/// Draws the path that the animation in the timeline follows, from where its layer rests.
pub fn overlay(s: &Ink, shape: Shape) -> Shape {
    if !is_shown(s) {
        return shape;
    }
    let drawn = focus(s).and_then(|of| {
        let animation = super::animation(s, &of)?;
        animation.track(&along())?;
        let route = animation.path.as_ref()?;
        let item = rest(s, &of.layer)?;
        let parent = item.parent.as_ref().and_then(|parent| rest(s, parent));
        let from = middle(item);
        let screen = |point: Point| {
            let own = Point {
                x: from.x + point.x,
                y: from.y + point.y,
            };
            let world = parent.map_or(own, |parent| parent.to_world(own));
            let [x, y] = s.view.to_screen(world);
            Point { x, y }
        };
        let path = mapped(route.d.path(), screen);
        let start = path.contours.first()?.anchors.first()?.position;
        Some((path, [start.x, start.y]))
    });
    let Some((path, start)) = drawn else {
        return shape;
    };
    let ink = ink();
    let style = StrokeStyle::new().with_dash_array([4., 4.]);
    let shape = shape.stroke_svg_styled(&ink_paths::to_svg(&path), 1.5, &style, ink.selection);
    dot(shape, start, 7., ink.handle, ink.selection)
}

/// A small drawing of a shape, for where other properties show a number.
pub fn thumbnail(outline: &Outline) -> El {
    let k = &*kit();
    let mut path = outline.path().clone();
    let mut shape = Shape::new();
    if let Some(bounds) = ink_paths::bounds(&path) {
        let longest = bounds.width.max(bounds.height).max(1e-3);
        let scale = (THUMB - 2.) / longest;
        ink_paths::translate(
            &mut path,
            -bounds.x - bounds.width / 2.,
            -bounds.y - bounds.height / 2.,
        );
        ink_paths::scale(&mut path, scale, scale);
        ink_paths::translate(&mut path, THUMB / 2., THUMB / 2.);
        let line = StrokeStyle::new();
        shape = shape.stroke_svg_styled(&ink_paths::to_svg(&path), 1.25, &line, k.c.text_base);
    }
    el().size(THUMB, THUMB).shrink_by(0.).shape(shape)
}
