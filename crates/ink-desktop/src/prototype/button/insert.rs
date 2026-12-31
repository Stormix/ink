//! A button stays editable as ordinary layers with Hover and Pressed states.

use std::collections::BTreeMap;

use ink_model::{
    Align, Command, Direction, Fill, Kind, Layout, Moment, Motion, Node, Rect, STATE_FIELDS,
    Sizing, State, TextAlign, Transition, Typography, VerticalAlign, color_channels,
};
use rune::Tx;
use serde_json::{Value, json};

use crate::{
    canvas, edit,
    geometry::center,
    prototype::posing,
    settings::t,
    state::{Ink, Tool, is_virtual, new_id, patch},
};

// Document colors are independent of the editor theme.
const LIGHT: &str = "#F2F2F2";
const DARK: &str = "#0A0A0A";
pub(crate) const BLUE: &str = "#0A2BFF";
const WHITE: &str = "#FFFFFF";

fn states() -> Value {
    let look = |on, ms| State {
        on: Some(on),
        transition: Some(Transition {
            kind: Motion::Morph,
            ms,
            ..Transition::default()
        }),
        ..State::default()
    };
    json!({
        "Hover": look(Moment::Hover, 260.),
        "Pressed": look(Moment::Press, 110.),
    })
}

fn button(s: &Ink, area: Rect, background: Option<&str>) -> Node {
    let mut node = Node {
        id: new_id("button"),
        page_id: s.page_id.clone(),
        name: t("Button").into(),
        kind: Kind::Frame,
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height,
        fill: background.and_then(edit::solid),
        layout: Layout {
            direction: Direction::Row,
            justify: Align::Center,
            align: Align::Center,
            ..Layout::default()
        },
        ..Node::default()
    };
    let looks = &mut node.design.prototype;
    looks.insert("states".into(), states());
    let mut pressed = json!({
        "x": area.x + area.width * 0.02,
        "y": area.y + area.height * 0.02,
        "width": area.width * 0.96,
        "height": area.height * 0.96,
    });
    if background.is_some() {
        looks.insert("in:Hover".into(), json!({"fill": edit::solid(BLUE)}));
        pressed["fill"] = json!(edit::solid(BLUE));
    }
    looks.insert("in:Pressed".into(), pressed);
    node
}

fn label_looks(size: f32) -> BTreeMap<String, Value> {
    BTreeMap::from([
        ("in:Hover".into(), json!({"fill": edit::solid(WHITE)})),
        (
            "in:Pressed".into(),
            json!({"fill": edit::solid(WHITE), "font_size": size * 0.96}),
        ),
    ])
}

fn location(s: &Ink) -> (Option<String>, Rect) {
    let shown = s.shown();
    let selected = s.single().and_then(|id| shown.ancestry(id).last());
    let sheet = selected
        .into_iter()
        .chain(shown.document.roots.iter().map(String::as_str))
        .filter_map(|id| shown.item(id))
        .find(|item| {
            item.visible
                && edit::is_open_frame(&item.node)
                && !item.node.component
                && !shown.is_instance(&item.node.id)
                && !shown.is_locked(&item.node.id)
        });
    let (parent, x, y) = if let Some(sheet) = sheet {
        (
            Some(sheet.node.id.clone()),
            sheet.local.width * 0.5,
            sheet.local.height * 0.56,
        )
    } else {
        let middle = s.view.to_world(s.view.size.map(|edge| edge * 0.5));
        (None, middle.x, middle.y - 21.)
    };
    (
        parent,
        Rect {
            x: (x - 76.).round(),
            y: y.round(),
            width: 152.,
            height: 42.,
        },
    )
}

pub(crate) fn new_button(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    posing::leave(s);
    canvas::set_tool(s, Tool::Select);
    let (parent, area) = location(s);
    let mut node = button(s, area, Some(LIGHT));
    node.flow.absolute = true;
    let id = node.id.clone();
    let commands = vec![
        Command::Create {
            node,
            parent,
            index: None,
        },
        label(&id, "Get started", DARK),
    ];
    if s.apply(t("New button"), commands) {
        s.select(vec![id]);
        tx.scroll_into_view("prototype/try-button");
    }
}

fn label(id: &str, title: &'static str, color: &str) -> Command {
    let mut node = Node {
        name: t("Label").into(),
        text: t(title).into(),
        font_family: "Geist".into(),
        font_weight: 500,
        font_size: 14.,
        fill: edit::solid(color),
        width_mode: Sizing::Fill,
        height_mode: Sizing::Fill,
        typography: Typography {
            align: TextAlign::Center,
            vertical_align: VerticalAlign::Middle,
            ..Typography::default()
        },
        ..edit::text_node()
    };
    node.design.prototype = label_looks(node.font_size);
    Command::Create {
        node,
        parent: Some(id.into()),
        index: None,
    }
}

pub(crate) fn adds_label(node: &Node) -> bool {
    matches!(node.kind, Kind::Rectangle | Kind::Ellipse)
        && matches!(node.fill, Some(Fill::Solid { .. }))
        && node.appearance.fills.is_empty()
}

pub(crate) fn can_react(s: &Ink) -> bool {
    let Some(id) = s.single() else { return false };
    let shown = s.shown();
    !is_virtual(id)
        && !shown.is_locked(id)
        && !shown.is_instance(id)
        && !crate::prototype::has_states(s)
        && shown.node(id).is_some_and(|node| {
            !node.component
                && !crate::shapes::is_note(node)
                && (node.kind != Kind::Frame || shown.parent(id).is_some())
        })
}

fn wrap(s: &Ink, node: &Node, area: Rect) -> (String, Vec<Command>) {
    let shown = s.shown();
    let parent = shown.parent(&node.id).map(str::to_owned);
    let index = shown
        .siblings(&node.id)
        .iter()
        .position(|id| *id == node.id);
    let shape = adds_label(node);
    let x = if shape { 0. } else { node.font_size * 1.2 };
    let y = if shape { 0. } else { node.font_size * 0.75 };
    let light = match &node.fill {
        Some(Fill::Solid { color }) => {
            let [r, g, b, _] = color_channels(color);
            r.max(g).max(b) > 0.5
        }
        _ => false,
    };
    let bounds = Rect {
        x: area.x - x,
        y: area.y - y,
        width: area.width + 2. * x,
        height: area.height + 2. * y,
    };
    let mut frame = button(
        s,
        bounds,
        (!shape).then_some(if light { "#262626" } else { LIGHT }),
    );
    frame.flow = node.flow;
    frame.rotation = node.rotation;
    let id = frame.id.clone();
    let looks = if shape {
        BTreeMap::from([
            ("in:Hover".into(), json!({"fill": edit::solid(BLUE)})),
            (
                "in:Pressed".into(),
                json!({"fill": edit::solid(BLUE), "width": area.width * 0.96, "height": area.height * 0.96}),
            ),
        ])
    } else {
        label_looks(node.font_size)
    };
    let mut commands = vec![
        Command::Create {
            node: frame,
            parent,
            index,
        },
        Command::Reparent {
            id: node.id.clone(),
            parent: Some(id.clone()),
            index: None,
        },
        Command::Update {
            id: node.id.clone(),
            patch: patch([
                ("x", json!(x)),
                ("y", json!(y)),
                ("rotation", json!(0.)),
                ("flow", json!({"absolute": shape})),
                ("design", json!({"prototype": looks})),
            ]),
        },
    ];
    if shape {
        commands.push(label(&id, "Button", if light { DARK } else { LIGHT }));
    }
    (id, commands)
}

pub(crate) fn react(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() || !can_react(s) {
        return;
    }
    let Some(id) = s.single() else { return };
    let shown = s.committed();
    let Some((node, area)) = shown.node(id).zip(shown.local(id)) else {
        return;
    };
    let (owner, commands) = if node.kind == Kind::Text || adds_label(node) {
        wrap(s, node, area)
    } else {
        let mut commands = s.set(
            id,
            patch([("design", json!({"prototype": {"states": states()}}))]),
        );
        let layers = [(id.to_owned(), center(area))];
        for (name, by) in [("Hover", 1.03), ("Pressed", 0.98)] {
            let Ok(scaled) = shown.expanded.scale(&layers, by) else {
                return;
            };
            for command in scaled {
                let Command::Update {
                    id: layer,
                    patch: mut changes,
                } = command
                else {
                    continue;
                };
                // A nested button owns its own states, as in Document::pose.
                if shown.is_locked(&layer)
                    || shown
                        .ancestry(&layer)
                        .take_while(|ancestor| *ancestor != id)
                        .any(|ancestor| {
                            shown
                                .node(ancestor)
                                .is_some_and(|node| node.design.prototype.contains_key("states"))
                        })
                {
                    continue;
                }
                changes.retain(|key, _| STATE_FIELDS.contains(&key.as_str()));
                if !changes.is_empty() {
                    let value = json!({"prototype": {format!("in:{name}"): changes}});
                    commands.extend(s.set(&layer, patch([("design", value)])));
                }
            }
        }
        (id.to_owned(), commands)
    };
    if s.apply(t("Add button states"), commands) {
        s.select(vec![owner]);
        tx.scroll_into_view("prototype/try-button");
    }
}
