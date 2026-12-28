//! Edits built from the current selection. Each function returns commands or commits one step.

use std::collections::{BTreeMap, BTreeSet};

use ink_model::{
    Asset, BooleanOp, Command, Direction, Kind, MotionStyles, Node, Patch, PathData, Point, Rect,
    Sizing, Wants,
};
use rune::{ClipboardContent, Tx};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    appearance,
    geometry::{Transform, center, point, sub, union},
    interchange,
    path::Editing,
    settings, shapes,
    state::{Ink, Shown, is_virtual, new_id, patch},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Front,
    Forward,
    Backward,
    Back,
}

/// Layers whose ancestors are not in the list too, so nothing moves twice.
pub fn outermost(shown: &Shown, ids: &[String]) -> Vec<String> {
    ids.iter()
        .filter(|id| {
            !shown
                .ancestry(id)
                .skip(1)
                .any(|above| ids.iter().any(|other| other == above))
        })
        .cloned()
        .collect()
}

/// Whether a row or column decides where a layer goes.
pub fn is_flowed(shown: &Shown, id: &str) -> bool {
    in_flow(shown, id) && !shown.node(id).is_some_and(|n| n.flow.absolute)
}

/// Whether a layer is directly in a row or column, even if it opted out of it.
pub fn in_flow(shown: &Shown, id: &str) -> bool {
    shown
        .parent(id)
        .and_then(|parent| shown.node(parent))
        .is_some_and(|n| n.layout.direction != Direction::Free)
}

/// Whether a layer takes up cells of a grid.
pub fn is_in_grid(shown: &Shown, id: &str) -> bool {
    let parent = shown.parent(id).and_then(|parent| shown.node(parent));
    is_flowed(shown, id) && parent.is_some_and(|n| n.layout.direction == Direction::Grid)
}

/// Moves layers by a distance in document space.
pub fn translate(s: &Ink, ids: &[String], by: Point) -> Vec<Command> {
    let shown = s.committed();
    outermost(shown, ids)
        .iter()
        .filter(|id| !is_flowed(shown, id) && !shown.is_locked(id))
        .flat_map(|id| {
            let Some(local) = shown.local(id) else {
                return vec![];
            };
            let by = shown.parent_world(id).inverse().turn(by);
            s.set(
                id,
                patch([("x", json!(local.x + by.x)), ("y", json!(local.y + by.y))]),
            )
        })
        .collect()
}

/// The fields that place a layer in its parent so that its own space maps through `to`. Flips
/// start from `flips` and change only when the mirroring does.
pub fn oriented(shown: &Shown, id: &str, to: Transform, flips: [bool; 2]) -> Option<Patch> {
    let (node, local) = (shown.node(id)?, shown.local(id)?);
    let middle = to.apply(point(local.width / 2., local.height / 2.));
    let (rotation, flips) = to.orientation(flips);
    let mut fields = patch([
        ("x", json!(middle.x - local.width / 2.)),
        ("y", json!(middle.y - local.height / 2.)),
        ("rotation", json!(rotation)),
    ]);
    if flips != [node.flip_x, node.flip_y] {
        fields.insert("flip_x".into(), json!(flips[0]));
        fields.insert("flip_y".into(), json!(flips[1]));
    }
    Some(fields)
}

/// The fields that keep a layer where it is on the canvas, moved by `by`, inside another parent.
fn placed_in(shown: &Shown, id: &str, by: Point, parent: Transform) -> Option<Patch> {
    let node = shown.node(id)?;
    let to = shown.world(id).shifted(by).then(parent.inverse());
    oriented(shown, id, to, [node.flip_x, node.flip_y])
}

/// Moves a layer to another parent without moving it on the canvas.
pub fn reparent(s: &Ink, id: &str, parent: Option<&str>, index: Option<usize>) -> Vec<Command> {
    translate_into(s, id, Point::default(), parent, index)
}

/// Moves a layer by a distance on the canvas and into another parent.
pub fn translate_into(
    s: &Ink,
    id: &str,
    by: Point,
    parent: Option<&str>,
    index: Option<usize>,
) -> Vec<Command> {
    let shown = s.committed();
    let home = parent.map_or(Transform::IDENTITY, |parent| shown.world(parent));
    let mut commands = vec![Command::Reparent {
        id: id.into(),
        parent: parent.map(Into::into),
        index,
    }];
    if let Some(mut fields) = placed_in(shown, id, by, home) {
        // Opting out of a row or column was about the one it leaves.
        if shown.parent(id) != parent && shown.node(id).is_some_and(|n| n.flow.absolute) {
            fields.insert("flow".into(), json!({ "absolute": false }));
        }
        commands.extend(s.set(id, fields));
    }
    commands
}

/// The selection without locked layers, or `None` with an explanation when an instance owns it.
pub fn structural(s: &mut Ink) -> Option<Vec<String>> {
    if s.selection.iter().any(|id| is_virtual(id)) {
        s.say(
            "This layer belongs to an instance",
            "Detach the instance to change its structure",
        );
        return None;
    }
    let ids = outermost(s.shown(), &s.selection);
    (!ids.is_empty()).then_some(ids)
}

/// Sorts layers back to front.
pub fn in_paint_order(shown: &Shown, mut ids: Vec<String>) -> Vec<String> {
    let rank = |id: &String| {
        let mut path: Vec<usize> = shown
            .ancestry(id)
            .map(|id| {
                shown
                    .siblings(id)
                    .iter()
                    .position(|sibling| sibling == id)
                    .unwrap_or(0)
            })
            .collect();
        path.reverse();
        path
    };
    ids.sort_by_cached_key(rank);
    ids
}

pub fn delete(s: &mut Ink) {
    let (inside, own): (Vec<String>, Vec<String>) = outermost(s.shown(), &s.selection)
        .into_iter()
        .partition(|id| is_virtual(id));
    // An instance can hide a layer it inherits but cannot remove it.
    let mut commands: Vec<Command> = inside
        .iter()
        .flat_map(|id| s.set(id, patch([("visible", json!(false))])))
        .collect();
    commands.extend(own.into_iter().map(|id| Command::Delete { id }));
    if s.apply("Delete", commands) {
        s.select(vec![]);
    }
}

pub fn duplicate(s: &mut Ink, offset: Point) {
    let Some(ids) = structural(s) else { return };
    let copies: Vec<(String, String)> = ids.into_iter().map(|id| (id, new_id("copy"))).collect();
    let commands = copies
        .iter()
        .map(|(id, new_id)| Command::Duplicate {
            id: id.clone(),
            new_id: new_id.clone(),
            offset,
        })
        .collect();
    if s.apply("Duplicate", commands) {
        s.select(copies.into_iter().map(|(_, copy)| copy).collect());
    }
}

pub fn group(s: &mut Ink) {
    let Some(ids) = structural(s) else { return };
    let node = Node {
        id: new_id("group"),
        name: "Group".into(),
        kind: Kind::Group,
        ..Node::default()
    };
    let ids = in_paint_order(s.shown(), ids);
    wrap(s, "Group", ids, node);
}

/// Puts layers inside a new container that stands upright in their parent and covers their boxes.
pub fn wrap(s: &mut Ink, label: &str, ids: Vec<String>, mut node: Node) -> bool {
    let ranked = in_paint_order(s.shown(), ids.clone());
    let (Some(top), Some(area)) = (ranked.last(), s.bounds(&ids)) else {
        return false;
    };
    let shown = s.shown();
    let parent = shown.parent(top).map(str::to_owned);
    let siblings = shown.siblings(top);
    let index = siblings.iter().position(|id| id == top).unwrap_or(0) + 1;
    let index = index
        - siblings[..index]
            .iter()
            .filter(|id| ids.contains(id))
            .count();

    let home = parent
        .as_deref()
        .map_or(Transform::IDENTITY, |parent| shown.world(parent));
    let middle = home.inverse().apply(center(area));
    node.x = middle.x - area.width / 2.;
    node.y = middle.y - area.height / 2.;
    (node.width, node.height) = (area.width, area.height);
    let own = Rect {
        x: node.x,
        y: node.y,
        ..area
    };
    let inside = Transform::place_node(own, &node).then(home);

    let id = node.id.clone();
    let mut commands = vec![Command::Create {
        node,
        parent,
        index: Some(index),
    }];
    for (at, layer) in ids.iter().enumerate() {
        commands.push(Command::Reparent {
            id: layer.clone(),
            parent: Some(id.clone()),
            index: Some(at),
        });
        if let Some(mut fields) = placed_in(shown, layer, Point::default(), inside) {
            if shown.node(layer).is_some_and(|n| n.flow.absolute) {
                fields.insert("flow".into(), json!({ "absolute": false }));
            }
            commands.extend(s.set(layer, fields));
        }
    }
    let done = s.apply(label, commands);
    if done {
        s.select(vec![id]);
    }
    done
}

pub fn ungroup(s: &mut Ink) {
    let Some(ids) = structural(s) else { return };
    let shown = s.shown();
    let mut commands = vec![];
    let mut freed = vec![];
    for id in ids {
        let Some(node) = shown
            .node(&id)
            .filter(|n| n.kind == Kind::Group && !shown.is_instance(&n.id))
        else {
            continue;
        };
        let parent = shown.parent(&id);
        let index = shown
            .siblings(&id)
            .iter()
            .position(|sibling| *sibling == id)
            .unwrap_or(0);
        for (offset, child) in node.children.iter().enumerate() {
            commands.extend(reparent(s, child, parent, Some(index + offset)));
            freed.push(child.clone());
        }
        commands.push(Command::Delete { id });
    }
    if s.apply("Ungroup", commands) {
        s.select(freed);
    }
}

pub fn reorder(s: &mut Ink, order: Order) {
    let Some(ids) = structural(s) else { return };
    let shown = s.shown();
    let mut ids = in_paint_order(shown, ids);
    if matches!(order, Order::Forward | Order::Back) {
        ids.reverse();
    }
    let commands = ids
        .into_iter()
        .filter_map(|id| {
            let siblings = shown.siblings(&id);
            let last = siblings.len() - 1;
            let at = siblings.iter().position(|sibling| *sibling == id)?;
            let index = match order {
                Order::Front => last,
                Order::Forward => (at + 1).min(last),
                Order::Backward => at.saturating_sub(1),
                Order::Back => 0,
            };
            (index != at).then_some(Command::Reorder { id, index })
        })
        .collect();
    s.apply("Reorder", commands);
}

/// Lines several layers up with each other, or one layer up with its parent.
pub fn align(s: &mut Ink, edge: Edge) {
    let ids = outermost(s.shown(), &s.selection);
    let shown = s.shown();
    let area = match ids.as_slice() {
        [] => return,
        [id] => shown
            .parent(id)
            .and_then(|parent| shown.item(parent))
            .map(|item| item.bounds),
        ids => s.bounds(ids),
    };
    let Some(area) = area else { return };
    let commands = ids
        .iter()
        .filter_map(|id| {
            let own = shown.item(id)?.bounds;
            let by = match edge {
                Edge::Left => point(area.x - own.x, 0.),
                Edge::CenterX => point(center(area).x - center(own).x, 0.),
                Edge::Right => point(area.x + area.width - own.x - own.width, 0.),
                Edge::Top => point(0., area.y - own.y),
                Edge::CenterY => point(0., center(area).y - center(own).y),
                Edge::Bottom => point(0., area.y + area.height - own.y - own.height),
            };
            Some(translate(s, std::slice::from_ref(id), by))
        })
        .flatten()
        .collect();
    s.apply("Align", commands);
}

/// Puts shapes in a boolean group, where each of them can still be edited.
pub fn combine(s: &mut Ink, operation: BooleanOp) {
    let Some(ids) = structural(s) else { return };
    let ids = in_paint_order(s.shown(), ids);
    if ids.len() < 2 {
        return;
    }
    let id = new_id("group");
    let label = match operation {
        BooleanOp::Union => "Union",
        BooleanOp::Subtract => "Subtract",
        BooleanOp::Intersect => "Intersect",
        BooleanOp::Xor => "Exclude",
    };
    if s.apply(
        label,
        vec![Command::BooleanGroup {
            ids,
            operation,
            new_id: id.clone(),
        }],
    ) {
        s.select(vec![id]);
    }
}

// Components

pub fn make_component(s: &mut Ink) {
    let Some(ids) = structural(s) else { return };
    let commands = ids
        .into_iter()
        .map(|id| Command::MakeComponent { id })
        .collect();
    s.apply("Create component", commands);
}

/// Places an instance with its centre at a point on the canvas.
pub fn instantiate(s: &mut Ink, master: &str, at: Point) {
    // A component on another page has no box here, only the size it was given.
    let stored = || {
        s.full().nodes.get(master).map(|node| Rect {
            width: node.width,
            height: node.height,
            ..Rect::default()
        })
    };
    let Some(size) = s.shown().local(master).or_else(stored) else {
        return;
    };
    // An instance inside its own master would contain itself.
    let parent = frame_at(s.shown(), at, &[master.to_owned()]);
    let home = parent
        .as_deref()
        .map_or(Transform::IDENTITY, |parent| s.shown().world(parent));
    let at = home.inverse().apply(at);
    let id = new_id("instance");
    let command = Command::Instantiate {
        master: master.into(),
        id: id.clone(),
        parent,
        x: whole(at.x - size.width / 2.),
        y: whole(at.y - size.height / 2.),
    };
    if s.apply("Insert instance", vec![command]) {
        s.select(vec![id]);
    }
}

/// Drops the overrides of an instance, or of one layer inside it.
pub fn reset(s: &mut Ink) {
    let commands = s
        .selection
        .iter()
        .filter_map(|id| match id.split_once('/') {
            Some((instance, target)) => Some(Command::Reset {
                id: instance.into(),
                target: Some(target.into()),
            }),
            None => s.shown().is_instance(id).then(|| Command::Reset {
                id: id.clone(),
                target: None,
            }),
        })
        .collect();
    s.apply("Reset overrides", commands);
}

pub fn detach(s: &mut Ink) {
    let mut ids: Vec<String> = s
        .selection
        .iter()
        .map(|id| id.split('/').next().unwrap_or(id).to_owned())
        .collect();
    ids.dedup();
    ids.retain(|id| s.shown().is_instance(id));
    let commands = ids
        .iter()
        .map(|id| Command::Detach { id: id.clone() })
        .collect();
    if s.apply("Detach instance", commands) {
        s.select(ids);
    }
}

pub fn select_master(s: &mut Ink) {
    crate::design::go_to_component(s);
}

// Creation

/// Rounds a position when layers snap to pixels.
pub fn whole(value: f32) -> f32 {
    if settings::prefs().snap_pixels {
        value.round()
    } else {
        value
    }
}

/// Whether layers can be put in and taken out by dragging. A sticky note keeps its text.
pub fn is_open_frame(node: &Node) -> bool {
    node.kind == Kind::Frame && !shapes::is_note(node)
}

/// The innermost unlocked frame at a point, outside `except` and what it contains.
pub fn frame_at(shown: &Shown, at: Point, except: &[String]) -> Option<String> {
    shown
        .scene
        .items
        .iter()
        .rev()
        .find(|item| {
            let id = item.node.id.as_str();
            is_open_frame(&item.node)
                && !is_virtual(id)
                && !shown.is_instance(id)
                && !shown.is_locked(id)
                && !shown
                    .ancestry(id)
                    .any(|above| except.iter().any(|other| other == above))
                && shown.local(id).is_some_and(|local| {
                    let p = shown.world(id).inverse().apply(at);
                    p.x >= 0. && p.y >= 0. && p.x <= local.width && p.y <= local.height
                })
        })
        .map(|item| item.node.id.clone())
}

/// Adds a layer drawn at `node`'s document position to whichever frame is under its corner.
pub fn create(s: &mut Ink, mut node: Node, assets: Vec<(String, Asset)>) -> Option<String> {
    let corner = point(node.x, node.y);
    let parent = frame_at(s.shown(), corner, &[]);
    if let Some(parent) = &parent {
        let at = s.shown().world(parent).inverse().apply(corner);
        (node.x, node.y) = (at.x, at.y);
    }
    let id = node.id.clone();
    let label = crate::settings::tf("Add {0}", &[&node.name.to_lowercase()]);
    let mut commands: Vec<Command> = assets
        .into_iter()
        .map(|(id, asset)| Command::PutAsset { id, asset })
        .collect();
    commands.push(Command::Create {
        node,
        parent,
        index: None,
    });
    s.apply(&label, commands).then(|| {
        s.select(vec![id.clone()]);
        id
    })
}

/// Turns a shape into an editable path with the same outline.
pub fn outline(s: &mut Ink) {
    s.settle_nudge();
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    let shown = s.shown();
    // The new layer takes the looks in states along, so the rest of it comes from the one at rest.
    let Some(node) = s
        .expanded_document
        .nodes
        .get(&id)
        .filter(|_| !is_virtual(&id) && !shown.is_instance(&id))
    else {
        return;
    };
    if node.is_boolean() {
        if s.apply("Convert to path", vec![Command::Flatten { id: id.clone() }]) {
            s.select(vec![id.clone()]);
            s.editing = Some(Editing::new(id));
        }
        return;
    }
    let Some(path) = ink_paths::outline(node) else {
        s.say(
            "This layer has no outline",
            "Rectangles, ellipses and paths can be edited as paths",
        );
        return;
    };
    let mut copy = node.clone();
    copy.id = new_id("path");
    // Paths centre their stroke unless told otherwise, which would move the border.
    copy.appearance.stroke.align = Some(node.stroke_align());
    copy.kind = Kind::Path;
    copy.shape = ink_model::ShapeStyle {
        icon: copy.shape.icon.take(),
        ..Default::default()
    };
    copy.even_odd = false;
    copy.view_box = None;
    copy.radius = 0.;
    copy.path = path;
    copy.children = vec![];
    let parent = shown.parent(&id).map(str::to_owned);
    let index = shown
        .siblings(&id)
        .iter()
        .position(|sibling| *sibling == id);
    let new = copy.id.clone();
    let commands = vec![
        Command::Delete { id },
        Command::Create {
            node: copy,
            parent,
            index,
        },
    ];
    if s.apply("Convert to path", commands) {
        s.select(vec![new.clone()]);
        s.editing = Some(Editing::new(new));
    }
}

// Clipboard

#[derive(Serialize, Deserialize)]
struct Clip {
    ink: u32,
    roots: Vec<String>,
    nodes: BTreeMap<String, Node>,
    assets: BTreeMap<String, Asset>,
    /// The document it was copied from, where links to other screens still lead somewhere.
    #[serde(default)]
    source: String,
    /// The motion styles that the layers follow.
    #[serde(default)]
    motion_styles: MotionStyles,
}

pub fn copy(s: &mut Ink, tx: &mut Tx) -> bool {
    let Some(roots) = structural(s) else {
        return false;
    };
    let shown = s.shown();
    let roots = in_paint_order(shown, roots);
    let mut nodes = BTreeMap::new();
    let mut queue = roots.clone();
    while let Some(id) = queue.pop() {
        let Some(node) = shown.document.nodes.get(&id) else {
            continue;
        };
        queue.extend(node.children.iter().cloned());
        nodes.insert(id, node.clone());
    }
    for (id, node) in &mut nodes {
        // Another document may not have the variables and styles behind these values.
        let resolved = s.expanded_document.nodes.get(id);
        if let Some(resolved) = resolved.filter(|_| node.kind != Kind::Instance)
            && !(node.design.bindings.is_empty() && node.design.styles.is_empty())
        {
            node.bake(resolved).ok();
        }
    }
    for id in &roots {
        // Paste positions are in the document, whatever the layer was inside.
        let placed = placed_in(shown, id, Point::default(), Transform::IDENTITY);
        if let (Some(fields), Some(node), Some(drawn)) = (placed, nodes.get_mut(id), shown.node(id))
            && let Ok(placed) = node.patched(&fields)
        {
            // What is drawn can be a state, which stays as far from the layer as it was.
            let to = point(placed.x + (node.x - drawn.x), placed.y + (node.y - drawn.y));
            (node.rotation, node.flip_x, node.flip_y) =
                (placed.rotation, placed.flip_x, placed.flip_y);
            node.move_to(to);
            node.flow.absolute = false;
        }
    }
    let assets = shown
        .document
        .assets
        .iter()
        .filter(|(id, _)| nodes.values().any(|node| uses_asset(node, id)))
        .map(|(id, asset)| (id.clone(), asset.clone()))
        .collect();
    let motion_styles = s.full().motion_styles_of(nodes.values());
    let clip = Clip {
        ink: 1,
        roots,
        nodes,
        assets,
        source: s.full().id.clone(),
        motion_styles,
    };
    tx.copy(serde_json::to_string(&clip).expect("layers serialize"));
    true
}

fn uses_asset(node: &Node, asset: &str) -> bool {
    // An override or a state can name an image anywhere in its fields.
    fn names(value: &serde_json::Value, asset: &str) -> bool {
        match value {
            serde_json::Value::String(text) => text == asset,
            serde_json::Value::Array(items) => items.iter().any(|item| names(item, asset)),
            serde_json::Value::Object(fields) => fields.values().any(|item| names(item, asset)),
            _ => false,
        }
    }
    let overrides = node.overrides.values().flat_map(|patch| patch.values());
    let mut patches = overrides.chain(node.design.prototype.values());
    node.images().any(|id| id == asset) || patches.any(|value| names(value, asset))
}

pub fn cut(s: &mut Ink, tx: &mut Tx) {
    if copy(s, tx) {
        delete(s);
    }
}

pub fn paste(s: &mut Ink, content: &ClipboardContent, tx: &mut Tx) {
    if !interchange::take_paste(s, content, tx, paste_layers) {
        paste_layers(s, content);
    }
}

pub(crate) fn paste_text(s: &mut Ink, text: &str) {
    let at = s.view.to_world(s.view.size.map(|side| side / 2.));
    let node = Node {
        text: text.into(),
        x: whole(at.x),
        y: whole(at.y),
        ..text_node()
    };
    create(s, node, vec![]);
}

fn paste_layers(s: &mut Ink, content: &ClipboardContent) {
    let text = content.text();
    let Ok(mut clip) = serde_json::from_str::<Clip>(text) else {
        if !appearance::take_pixels(s, content) && !text.trim().is_empty() {
            if !crate::browser::offer(s, text) {
                paste_text(s, text);
            }
        }
        return;
    };
    let unlinked = clip.forget_missing(s);
    clip.forget_repeated(s);
    let Some(assets) = missing_assets(s, &clip) else {
        return;
    };
    let mut commands = assets;
    let (roots, copies) = clip.copies(None, |node| {
        node.move_to(point(node.x + 16., node.y + 16.));
    });
    commands.extend(copies);
    if s.apply("Paste", commands) {
        s.select(roots);
        crate::layers::bring_into_view(s);
        say_unlinked(s, unlinked);
    }
}

fn say_unlinked(s: &mut Ink, count: usize) {
    if count > 0 {
        s.say(
            "Some links were removed",
            "They led to screens that were not part of what you copied",
        );
    }
}

/// Puts what was copied in place of each selected layer, at its position and depth.
pub fn replace(s: &mut Ink, content: &ClipboardContent, tx: &mut Tx) {
    if structural(s).is_some() && !interchange::take_paste(s, content, tx, replace_layers) {
        replace_layers(s, content);
    }
}

fn replace_layers(s: &mut Ink, content: &ClipboardContent) {
    let Some(targets) = structural(s) else { return };
    let text = content.text();
    let mut clip = match serde_json::from_str::<Clip>(text) {
        Ok(clip) => clip,
        Err(_) if !text.trim().is_empty() => {
            let node = Node {
                text: text.into(),
                ..text_node()
            };
            Clip {
                ink: 1,
                roots: vec![node.id.clone()],
                nodes: BTreeMap::from([(node.id.clone(), node)]),
                assets: BTreeMap::new(),
                source: String::new(),
                motion_styles: MotionStyles::new(),
            }
        }
        Err(_) => {
            s.say(
                "Nothing to paste here",
                "Copy layers or text first, then paste to replace",
            );
            return;
        }
    };
    let unlinked = clip.forget_missing(s);
    clip.forget_repeated(s);
    let targets: Vec<String> = targets
        .into_iter()
        .filter(|id| !s.shown().is_locked(id))
        .collect();
    let corners = clip.roots.iter().filter_map(|id| clip.nodes.get(id));
    let Some(area) = union(corners.map(|n| Rect {
        x: n.x,
        y: n.y,
        width: n.width,
        height: n.height,
    })) else {
        return;
    };
    let Some(mut commands) = missing_assets(s, &clip) else {
        return;
    };
    let mut selection = vec![];
    for target in targets {
        let shown = s.shown();
        let (Some(node), Some(local)) = (shown.node(&target), shown.local(&target)) else {
            continue;
        };
        let parent = shown.parent(&target).map(str::to_owned);
        let siblings = shown.siblings(&target);
        let index = siblings.iter().position(|id| *id == target).unwrap_or(0);
        let absolute = node.flow.absolute;
        let (roots, copies) = clip.copies(Some((parent, index + 1)), |copy| {
            copy.move_to(point(copy.x + local.x - area.x, copy.y + local.y - area.y));
            copy.flow.absolute = absolute;
        });
        commands.extend(copies);
        commands.push(Command::Delete { id: target });
        selection.extend(roots);
    }
    if !selection.is_empty() && s.apply("Paste to replace", commands) {
        s.select(selection);
        say_unlinked(s, unlinked);
    }
}

/// Commands for the images a clip brings along, or `None` with an explanation when it needs a
/// component this document doesn't have.
fn missing_assets(s: &mut Ink, clip: &Clip) -> Option<Vec<Command>> {
    let document = s.full().clone();
    let mut masters = clip.nodes.values().filter_map(|node| node.master.as_ref());
    if masters.any(|master| !document.nodes.contains_key(master)) {
        s.fail(
            "Some instances couldn’t be pasted",
            "Their component is not in this document",
        );
        return None;
    }
    let assets = clip.assets.iter();
    let missing = assets.filter(|(id, _)| !document.assets.contains_key(*id));
    Some(
        missing
            .map(|(id, asset)| Command::PutAsset {
                id: id.clone(),
                asset: asset.clone(),
            })
            .collect(),
    )
}

impl Clip {
    /// Drops links to variables and styles this document doesn't have. The layers carry the values
    /// those had. From another document, links to screens left behind go too. Returns how many.
    fn forget_missing(&mut self, s: &Ink) -> usize {
        let own: BTreeSet<String> = self.nodes.keys().cloned().collect();
        let foreign = self.source != s.full().id;
        let mut unlinked = 0;
        for node in self.nodes.values_mut() {
            s.full().design.forget_missing(node);
            s.full().design.settle_motion(node, &self.motion_styles);
            if foreign {
                unlinked += node.drop_links(&|wants, to| {
                    own.contains(to) || (wants == Wants::Component && s.full().is_component(to))
                });
            }
        }
        unlinked
    }

    /// Drops starting points and tests of layers that are still in this document, as duplicating
    /// them does.
    fn forget_repeated(&mut self, s: &Ink) {
        let document = s.full();
        if self.source != document.id {
            return;
        }
        for id in &self.roots {
            if document.nodes.contains_key(id)
                && let Some(node) = self.nodes.get_mut(id)
            {
                node.design.prototype.remove("start");
                node.forget_tests();
            }
        }
    }

    /// Commands that create fresh copies, and the IDs of the outermost ones. `home` is a parent and
    /// where to start among its layers. `place` adjusts each outermost copy.
    fn copies(
        &self,
        home: Option<(Option<String>, usize)>,
        place: impl Fn(&mut Node),
    ) -> (Vec<String>, Vec<Command>) {
        let ids: BTreeMap<&str, String> = self
            .nodes
            .keys()
            .map(|id| (id.as_str(), new_id("copy")))
            .collect();
        let (parent, start) = home.map_or((None, None), |(parent, index)| (parent, Some(index)));
        let mut commands = vec![];
        let mut queue: Vec<(&String, Option<String>, Option<usize>, bool)> = self
            .roots
            .iter()
            .enumerate()
            .rev()
            .map(|(at, id)| (id, parent.clone(), start.map(|start| start + at), true))
            .collect();
        while let Some((id, parent, index, outermost)) = queue.pop() {
            let Some(source) = self.nodes.get(id) else {
                continue;
            };
            let mut node = source.clone();
            node.id.clone_from(&ids[id.as_str()]);
            node.children = vec![];
            node.retarget(&|to| ids.get(to).cloned());
            if outermost {
                place(&mut node);
            }
            let inside = source.children.iter().rev();
            queue.extend(inside.map(|child| (child, Some(node.id.clone()), None, false)));
            commands.push(Command::Create {
                node,
                parent,
                index,
            });
        }
        let roots = self.roots.iter().filter_map(|id| ids.get(id.as_str()).cloned());
        (roots.collect(), commands)
    }
}

// Defaults for new layers

pub fn solid(color: &str) -> Option<ink_model::Fill> {
    Some(ink_model::Fill::Solid {
        color: color.into(),
    })
}

pub fn text_node() -> Node {
    Node {
        id: new_id("text"),
        name: "Text".into(),
        kind: Kind::Text,
        font_size: 16.,
        fill: solid("#191918"),
        width: 120.,
        height: 20.,
        width_mode: Sizing::Fit,
        height_mode: Sizing::Fit,
        ..Node::default()
    }
}

/// A path layer around curves given in document coordinates.
pub fn path_node(mut path: PathData) -> Option<Node> {
    let bounds = ink_paths::bounds(&path)?;
    let origin = sub(point(0., 0.), point(bounds.x, bounds.y));
    ink_paths::translate(&mut path, origin.x, origin.y);
    let closed = path.contours.iter().all(|contour| contour.closed);
    Some(Node {
        id: new_id("path"),
        name: "Path".into(),
        kind: Kind::Path,
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
        fill: closed.then(|| solid("#D4D4D8")).flatten(),
        stroke: (!closed).then(|| ink_model::Stroke {
            color: "#191918".into(),
            width: 2.,
        }),
        path,
        ..Node::default()
    })
}
