//! Links between screens on the canvas. A selection narrows them to its own, so a large flow stays
//! readable.

mod create;
mod preview;
mod stream;

pub(super) use preview::panel as preview;

use ink_model::{
    Action, CLICK, HOVER, Interaction, Kind, Motion, Node, Open as Entry, PRESS, Rect, TRIGGERS,
    Transition,
};
use rune::{Color, Drag, El, LineCap, Path, Phase, PointerButton, Shape, Tx, el, row, text};
use serde_json::json;

use crate::{
    geometry::contains,
    settings::{t, tf},
    state::{Ink, Tool, new_id, patch},
    theme::{ink, kit, opposite},
};

/// From a layer's edge to its handle, clear of the edge that resizes it.
const AWAY: f32 = 20.;
const HANDLE: f32 = 12.;
const REACH: f32 = 11.;
/// Travel before a press on the handle becomes a drag.
const SLOP: f32 = 3.;
const HEAD: f32 = 7.;
/// Length of the line to a name, for links that can't be drawn to their end.
const STUB: f32 = 26.;
/// More than this would hide the design it is about.
const MOST: usize = 120;

/// A link being drawn.
pub struct Wire {
    from: String,
    at: [f32; 2],
    over: Option<String>,
    sheet: Option<Rect>,
    since: f64,
    base: u64,
}

#[derive(Default)]
pub(super) struct Animation {
    hover: Option<String>,
    phase: f32,
    now: f64,
    preview: preview::Preview,
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    s.ext.prototype.links.now = now;
    if !s.ext.prototype.shown || s.at_home {
        s.ext.prototype.links.hover = None;
    }
    let active = is_active(s)
        && ink().wet.is_some()
        && !s.at_home
        && !crate::settings::reduced_motion()
        && (s.ext.prototype.wire.is_some() || s.ext.prototype.links.hover.is_some());
    if active {
        s.ext.prototype.links.phase = (now * 52. % 30.) as f32;
        tx.wake_at(now);
    }
    preview::poll(s, now, tx) || (active && !crate::chrome::refresh_canvas(s))
}

pub fn cancel_drag(s: &mut Ink) -> bool {
    s.ext.prototype.wire.take().is_some()
}

pub enum End {
    /// A frame on this page.
    Frame {
        bounds: Rect,
        source: String,
        label: String,
    },
    /// A name beside the layer, and the layer that pressing it shows.
    Name(String, Option<String>),
    /// What is gone.
    Broken(&'static str),
}

/// Whether links can be drawn from a layer now. They show with every tool.
fn is_active(s: &Ink) -> bool {
    s.ext.prototype.shown && s.tool == Tool::Select && s.editing.is_none() && s.writing.is_none()
}

/// The frame at the top level of the page that a layer is in.
fn root<'a>(s: &'a Ink, id: &'a str) -> Option<&'a str> {
    s.shown().ancestry(id).last()
}

/// Where a link can be drawn from: beside the selected layer, or in it where panels leave no room.
fn handle(s: &Ink) -> Option<(&str, [f32; 2])> {
    if !is_active(s) {
        return None;
    }
    let id = s.single()?;
    let shown = s.shown();
    let item = shown.item(id).filter(|item| item.visible)?;
    // Only what is in a frame can be played.
    shown
        .node(root(s, id)?)
        .filter(|root| root.kind == Kind::Frame)?;
    let [x, y, w, h] = s.view.rect(item.bounds);
    let [left, top, right, bottom] = s.insets();
    let gutter = ink().gutter;
    let [low, high] = [
        left - gutter + HANDLE,
        s.view.size[0] - right + gutter - HANDLE,
    ];
    let [first, last] = [top.max(y), (s.view.size[1] - bottom).min(y + h)];
    if x > high || x + w < low || first > last {
        return None;
    }
    let up = (y + h / 2.).clamp(first, last);
    let free = |x: f32| (low..=high).contains(&x) && !super::player::covers(s, [x, up]);
    let places = [x + w + AWAY, x - AWAY, x + w - AWAY, x + AWAY];
    let at = places.into_iter().find(|x| free(*x));
    Some((id, [at.unwrap_or((x + w / 2.).clamp(low, high)), up]))
}

fn is_near(at: [f32; 2], place: [f32; 2]) -> bool {
    let reach = if ink().wet.is_some() { 18. } else { REACH };
    (at[0] - place[0]).hypot(at[1] - place[1]) <= reach
}

/// Follows the pointer over the handle. True when it moved on or off it.
pub fn hover(s: &mut Ink, at: [f32; 2]) -> bool {
    let near = handle(s).is_some_and(|(_, place)| is_near(at, place));
    let changed = near != s.ext.prototype.near;
    s.ext.prototype.near = near;
    changed
}

pub fn is_over_handle(s: &Ink) -> bool {
    s.ext.prototype.near
}

/// The screen a link would go to if it ended here.
fn screen_at(s: &Ink, at: [f32; 2], from: &str) -> Option<String> {
    let world = s.view.to_world(at);
    let own = root(s, from)?;
    let shown = s.shown();
    let found = shown.document.roots.iter().rev().find(|id| {
        id.as_str() != own
            && shown.item(id).is_some_and(|item| {
                item.visible && item.node.kind == Kind::Frame && contains(item.bounds, world)
            })
    });
    found.cloned()
}

/// Takes presses on the handle. True while the drag is ours.
pub fn pointer(s: &mut Ink, d: &mut Drag, tx: &mut Tx) -> bool {
    let at = [d.x, d.y];
    match d.phase {
        Phase::Down => {
            s.ext.prototype.wire = None;
            if tx.button() != PointerButton::Primary {
                return false;
            }
            let from = handle(s)
                .filter(|(_, place)| is_near(at, *place))
                .map(|(id, _)| id.to_owned());
            let Some(from) = from else { return false };
            tx.blur();
            if !s.finish_drafts() {
                return true;
            }
            s.ext.prototype.wire = Some(Wire {
                from,
                at,
                over: None,
                sheet: None,
                since: tx.clock(),
                base: s.revision(),
            });
            true
        }
        phase => {
            let Some(mut wire) = s.ext.prototype.wire.take() else {
                return false;
            };
            if phase == Phase::Up && d.cancelled() {
                return true;
            }
            wire.at = at;
            let dragged = d.dx.hypot(d.dy) >= SLOP;
            let over = dragged.then(|| screen_at(s, at, &wire.from)).flatten();
            if wire.over != over || (wire.sheet.is_none() && over.is_none()) {
                wire.since = tx.clock();
            }
            wire.over = over;
            wire.sheet = None;
            if dragged && wire.over.is_none() {
                wire.sheet = create::spot(s, &wire.from, at);
            }
            if phase == Phase::Move {
                s.ext.prototype.wire = Some(wire);
            } else if let Some(to) = wire.over.take() {
                connect(s, &wire, to, None, tx);
            } else if let Some(rect) = wire.sheet {
                connect(s, &wire, new_id("frame"), Some(rect), tx);
            } else if dragged {
                s.say(
                    t("No link made"),
                    t("Drop it on another sheet or on empty canvas"),
                );
            } else {
                // The handle can sit over a neighbour, which a click should still select.
                crate::canvas::select_at(s, at);
            }
            true
        }
    }
}

fn connect(s: &mut Ink, wire: &Wire, to: String, sheet: Option<Rect>, tx: &mut Tx) {
    let name = |s: &Ink, id: &str| s.shown().node(id).map_or(String::new(), |n| n.name.clone());
    let (label, mut commands) = if let Some(rect) = sheet {
        let Some(commands) = create::commands(s, &wire.from, &to, rect) else {
            return;
        };
        (t("Create linked sheet").to_owned(), commands)
    } else {
        (
            tf("Link {0} to {1}", &[&name(s, &wire.from), &name(s, &to)]),
            vec![],
        )
    };
    let own = s.shown().node(&wire.from);
    let own = own.and_then(|node| node.design.interactions.get(CLICK)?.known().cloned());
    let mut interaction = own.unwrap_or_else(|| Interaction {
        actions: vec![],
        after_ms: None,
    });
    // The first step that shows a frame gets a new one, and everything else stays.
    let mut steps = interaction.actions.iter_mut();
    let shows = steps.find_map(|step| match step {
        Entry::Known(Action::Go { to, .. }) => Some(to),
        Entry::Known(Action::Open(overlay) | Action::Toggle(overlay)) => Some(&mut overlay.to),
        _ => None,
    });
    match shows {
        Some(end) => *end = to,
        None => {
            // Going back or changing a variant was all it did.
            let transition = if ink().wet.is_some() {
                let (kind, ms) = if sheet.is_some() {
                    (Motion::Morph, 650.)
                } else {
                    (Motion::Ink, 700.)
                };
                Transition {
                    kind,
                    ms,
                    ..Transition::default()
                }
            } else {
                Transition::default()
            };
            let go = Interaction::go(to, transition).actions;
            let sets = |step: &Entry<Action>| {
                matches!(step, Entry::Known(Action::Set(_) | Action::When(_)))
            };
            interaction.actions.retain(sets);
            interaction.actions.extend(go);
        }
    }
    let design = json!({ "interactions": { CLICK: interaction } });
    commands.extend(s.set(&wire.from, patch([("design", design)])));
    if s.apply_from(wire.base, &label, commands) {
        crate::chrome::show_design(s);
        tx.scroll_into_view(if ink().wet.is_some() && sheet.is_some() {
            "prototype-link-preview"
        } else {
            "prototype-click"
        });
    }
}

/// Makes sure that switching links on is seen to do something.
pub fn shown(s: &mut Ink) {
    // Only the select tool has the handle that starts a link.
    if s.tool != Tool::Select {
        crate::canvas::set_tool(s, Tool::Select);
    }
    if ink().wet.is_some()
        && s.following.is_none()
        && s.view.camera.zoom > 0.76
        && let Some(bounds) = s.bounds(&s.shown().document.roots)
    {
        let [x, y, w, h] = s.view.rect(bounds);
        let [left, top, right, bottom] = s.insets();
        if x < left || y < top || x + w > s.view.size[0] - right || y + h > s.view.size[1] - bottom
        {
            s.zoom_to(None, 0.76);
        }
    }
    let items = s.shown().scene.items.iter().filter(|item| item.visible);
    let all: Vec<_> = items
        .flat_map(|item| entries(&item.node))
        .map(|(trigger, _)| trigger)
        .collect();
    if all.contains(&CLICK) {
        return;
    }
    let next = if all.is_empty() {
        "Drag a layer’s round handle to another sheet, or to empty canvas to make one"
    } else {
        "Select a component to see what it shows on hover and press"
    };
    s.say(t("No links on this page yet"), t(next));
}

/// What a layer does, counting what an instance gets from its component.
pub(super) fn entries(node: &Node) -> impl Iterator<Item = (&'static str, &Entry<Interaction>)> {
    let all = TRIGGERS.iter();
    all.filter_map(|trigger| Some((*trigger, node.design.interactions.get(*trigger)?)))
}

/// A selection shows its own links, including those inside it and leading to it.
pub fn wires(s: &Ink) -> Vec<(Rect, End)> {
    if !s.ext.prototype.shown || s.writing.is_some() || s.ext.prototype.wire.is_some() {
        return vec![];
    }
    // With nothing selected, a page full of buttons would drown in what each of them shows.
    let quiet = |_: &str, trigger: &str, _: &Entry<Interaction>| trigger == CLICK;
    let all = || {
        let links = wires_of(s, &quiet);
        if ink().wet.is_some() && links.len() > 12 {
            vec![]
        } else {
            links
        }
    };
    if s.selection.is_empty() {
        return all();
    }
    let chosen = |id: &str| s.selection.iter().any(|chosen| chosen == id);
    // A screen shows where its layers lead, and only a layer itself what it looks like.
    let own = wires_of(s, &|id, trigger, entry| {
        chosen(id)
            || trigger == CLICK && s.shown().ancestry(id).any(chosen)
            || entry.known().is_some_and(|entry| {
                entry.actions.iter().any(
                    |action| matches!(action.known(), Some(Action::Go { to, .. }) if chosen(to)),
                )
            })
    });
    if own.is_empty() && handle(s).is_none() {
        all()
    } else {
        own
    }
}

/// Which entry of a layer to show.
type Wanted<'a> = &'a dyn Fn(&str, &str, &Entry<Interaction>) -> bool;

fn wires_of(s: &Ink, wanted: Wanted) -> Vec<(Rect, End)> {
    let mut out = vec![];
    let items = s.shown().scene.items.iter().filter(|item| item.visible);
    let all = items.flat_map(|item| entries(&item.node).map(move |entry| (item, entry)));
    for (item, (trigger, entry)) in all {
        let id = item.node.id.as_str();
        if !wanted(id, trigger, entry) {
            continue;
        }
        for action in entry.known().map_or(&[][..], |entry| &entry.actions) {
            let end = match action.known() {
                Some(Action::Go { to, transition }) => end(s, id, to, transition.known()),
                Some(Action::Back {}) => End::Name(t("Back").into(), None),
                Some(Action::Change { to, .. }) => match super::variant_name(s.full(), to) {
                    Some(name) => {
                        let words = match trigger {
                            HOVER => "Hover: {0}",
                            PRESS => "Press: {0}",
                            _ => "Change to {0}",
                        };
                        End::Name(tf(words, &[&name]), Some(to.clone()))
                    }
                    None => End::Broken("Variant deleted"),
                },
                Some(Action::Open(overlay) | Action::Toggle(overlay)) => {
                    end(s, id, &overlay.to, None)
                }
                Some(Action::Close {}) => End::Name(t("Close").into(), None),
                Some(Action::Set(set)) => End::Name(tf("Set {0}", &[&set.value]), None),
                Some(Action::When(_)) => End::Name(t("Depends on values").into(), None),
                None => End::Name(t("Needs a newer Ink").into(), None),
            };
            out.push((item.bounds, end));
        }
        if entry.known().is_none() {
            let name = t("Needs a newer Ink").into();
            out.push((item.bounds, End::Name(name, None)));
        }
        if out.len() >= MOST {
            break;
        }
    }
    out
}

fn end(s: &Ink, from: &str, to: &str, transition: Option<&Transition>) -> End {
    let Some(node) = s.full().nodes.get(to).filter(|_| s.full().is_screen(to)) else {
        return End::Broken("Screen deleted");
    };
    if let Some(item) = s.shown().item(to) {
        if root(s, from) == Some(to) {
            return End::Name(t("This screen").into(), None);
        }
        if !item.visible {
            let name = tf("{0} (hidden)", &[&node.name]);
            return End::Name(name, Some(to.into()));
        }
        let label = match transition {
            Some(transition) if transition.kind != Motion::Instant => {
                let name = super::inspect::motion_name(transition.kind);
                format!("{}, {} s", t(name), transition.ms / 1000.)
            }
            _ => node.name.clone(),
        };
        return End::Frame {
            bounds: item.bounds,
            source: from.to_owned(),
            label,
        };
    }
    let page = s.full().page_of(to);
    let page = page.and_then(|id| s.full().pages.iter().find(|page| page.id == id));
    let name = page.map_or(node.name.clone(), |page| {
        format!("{} / {}", page.name, node.name)
    });
    End::Name(name, Some(to.into()))
}

/// A line between two points that leaves and arrives sideways, with an arrowhead.
fn arrow(shape: Shape, from: [f32; 2], to: [f32; 2], color: Color) -> Shape {
    let out = if to[0] >= from[0] { 1. } else { -1. };
    let pull = ((to[0] - from[0]).abs() / 2.).clamp(24., 160.) * out;
    let tail = |rise: f32| [to[0] - HEAD * out, to[1] + rise];
    let path = Path::new()
        .move_to(from)
        .cubic_to([from[0] + pull, from[1]], [to[0] - pull, to[1]], to)
        .move_to(tail(-HEAD * 0.6))
        .line_to(to)
        .line_to(tail(HEAD * 0.6));
    shape
        .stroke_path(&path, 3.5, LineCap::Round, opposite(color).alpha(color.a))
        .stroke_path(&path, 1.5, LineCap::Round, color)
}

/// Where a line leaves a layer and reaches a frame, on the sides that face each other.
fn ends(s: &Ink, from: Rect, to: Rect) -> ([f32; 2], [f32; 2]) {
    let [ax, ay, aw, ah] = s.view.rect(from);
    let [bx, by, bw, bh] = s.view.rect(to);
    let start = ay + ah / 2.;
    let inset = 12_f32.min(bh / 2.);
    let finish = start.clamp(by + inset, by + bh - inset);
    if bx + bw / 2. >= ax + aw / 2. {
        ([ax + aw, start], [bx, finish])
    } else {
        ([ax, start], [bx + bw, finish])
    }
}

pub fn overlay(s: &Ink, mut shape: Shape, wires: &[(Rect, End)]) -> Shape {
    let ink = ink();
    let color = ink.selection;
    for (from, end) in wires {
        let from = *from;
        match end {
            End::Frame { bounds, source, .. } => {
                let (a, b) = ends(s, from, *bounds);
                shape = if let Some(wet) = ink.wet {
                    let active = s.ext.prototype.links.hover.as_deref() == Some(source.as_str());
                    let route = stream::Route::between(s, from, *bounds);
                    route.draw(s, shape, wet, active)
                } else {
                    arrow(shape, a, b, color)
                };
            }
            End::Name(..) | End::Broken(_) => {
                let [x, y, w, h] = s.view.rect(from);
                let (a, b) = ([x + w, y + h / 2.], [x + w + STUB, y + h / 2.]);
                let color = match end {
                    End::Broken(_) => kit().c.danger.icon,
                    _ => color,
                };
                shape = crate::overlay::line(shape, a, b, 1.5, color);
            }
        }
    }
    let Some((id, place)) = handle(s) else {
        return shape;
    };
    if let Some(wire) = &s.ext.prototype.wire {
        let start = s.shown().item(id).map(|item| s.view.rect(item.bounds));
        let start = start.map_or(place, |[x, y, w, h]| {
            [if wire.at[0] >= x + w / 2. { x + w } else { x }, y + h / 2.]
        });
        if let Some(bounds) = wire
            .over
            .as_ref()
            .and_then(|id| s.shown().item(id))
            .map(|item| item.bounds)
            .or(wire.sheet)
        {
            let [x, y, w, h] = s.view.rect(bounds);
            let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
            if let Some(wet) = ink.wet {
                shape = stream::target(s, shape, wire, corners, wet);
            } else {
                let filled = shape.rect([x, y, w, h], ink.selection_fill);
                shape = crate::overlay::outline(filled, corners, 2., color);
            }
        }
        if let Some(wet) = ink.wet {
            return stream::Route::direct(start, wire.at).draw(s, shape, wet, true);
        }
        // Faint until it is over something it can link to.
        let faint = wire.over.is_none();
        return arrow(
            shape,
            start,
            wire.at,
            color.alpha(if faint { 0.45 } else { 1. }),
        );
    }
    // The handle sits past any name a link already has there.
    let size = if s.ext.prototype.near {
        HANDLE + 3.
    } else {
        HANDLE
    };
    let [x, y] = place;
    if let Some(wet) = ink.wet {
        let r = if s.ext.prototype.near { 8. } else { 7. };
        let circle = |r: f32| [x - r, y - r, 2. * r, 2. * r];
        return shape
            .rounded_rect(circle(r + 3.), r + 3., wet.edge.alpha(0.35))
            .rounded_rect(circle(r), r, wet.blue)
            .rounded_rect(circle(3.), 3., kit().c.white);
    }
    let arm = size / 4.;
    crate::appearance::knob(shape, place, size, true, color, ink.handle)
        .line([x - arm, y], [x + arm, y], 1.5, LineCap::Round, ink.handle)
        .line([x, y - arm], [x, y + arm], 1.5, LineCap::Round, ink.handle)
}

/// Names of the screens that links go to but the canvas can't show.
pub fn labels(s: &Ink, wires: &[(Rect, End)]) -> Vec<El> {
    let k = kit();
    let mut out: Vec<El> = vec![];
    out.extend(super::fold::marker(s));
    if is_active(s) {
        if let Some(wire) = &s.ext.prototype.wire {
            if let Some(sheet) = wire.sheet {
                let [x, y, ..] = s.view.rect(sheet);
                out.push(
                    text(t("New sheet"))
                        .font(k.ty.small_medium)
                        .color(k.c.text_base)
                        .absolute(x, y - 20.)
                        .inert(),
                );
            }
        } else if ink().wet.is_some() {
            super::start::labels(s, &mut out);
        }
    }
    let mut taken: Vec<[f32; 2]> = vec![];
    let own = handle(s).map(|(id, _)| id.to_owned());
    for (index, (from, end)) in wires.iter().enumerate() {
        let from = *from;
        let (name, to, broken) = match end {
            End::Frame {
                bounds,
                source,
                label,
            } => {
                if ink().wet.is_some() {
                    out.push(stream::Route::between(s, from, *bounds).tag(s, index, source, label));
                }
                continue;
            }
            End::Name(name, to) => (name.as_str(), to.clone(), false),
            End::Broken(what) => (t(what), None, true),
        };
        let [x, y, w, h] = s.view.rect(from);
        // Leave the selected layer's handle uncovered.
        let single = own
            .as_ref()
            .is_some_and(|id| s.shown().item(id).is_some_and(|item| item.bounds == from));
        let start = x + w + if single { STUB + 8. } else { STUB };
        let mut top = y + h / 2. - 10.;
        while taken
            .iter()
            .any(|place| (place[0] - start).abs() < 160. && (place[1] - top).abs() < 22.)
        {
            top += 22.;
        }
        taken.push([start, top]);
        let fill = if broken { k.c.bg_base } else { ink().measure };
        let mut tag = row()
            .h(20.)
            .max_w(200.)
            .px(6.)
            .items_center()
            .radius(k.radius.xs)
            .fill(fill)
            .outline(1., 0., opposite(fill))
            .child(
                text(name)
                    .font(k.ty.small_medium)
                    .color(if broken {
                        k.c.danger.fg
                    } else {
                        ink().on_measure
                    })
                    .truncate(),
            );
        if let Some(to) = to {
            tag = tag
                .role("button")
                .label(tf("Show {0}", &[name]))
                .on_press(move |s: &mut Ink| {
                    s.reveal_layer(&to);
                });
        }
        out.push(
            el().key(format!("prototype-end/{index}"))
                .absolute(start, top)
                .child(tag),
        );
    }
    out
}

/// Whether an instance only reacts to a trigger because its component does.
pub(super) fn is_inherited(s: &Ink, id: &str, trigger: &str) -> bool {
    let doc = s.full();
    let has = |patch: Option<&ink_model::Patch>| {
        patch
            .and_then(|patch| patch.get("design")?.get("interactions")?.get(trigger))
            .is_some()
    };
    if let Some((instance, target)) = id.split_once('/') {
        let instance = doc.nodes.get(instance);
        return instance.is_some_and(|node| !has(node.overrides.get(target)));
    }
    doc.nodes.get(id).is_some_and(|node| {
        node.master.as_ref().is_some_and(|master| {
            !has(node.overrides.get(master)) && !node.design.interactions.contains_key(trigger)
        })
    })
}
