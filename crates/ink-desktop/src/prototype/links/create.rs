//! Dropping a wire on empty canvas creates a destination in the same edit as its link.

use ink_model::{Command, Kind, Node, Point, Rect};
use serde_json::json;

use super::root;
use crate::{
    geometry::contains,
    settings::t,
    state::{Ink, is_virtual, new_id, patch},
};

const GAP: f32 = 24.;

pub(super) fn spot(s: &Ink, source: &str, at: [f32; 2]) -> Option<Rect> {
    let [left, top, right, bottom] = s.insets();
    if !(left..s.view.size[0] - right).contains(&at[0])
        || !(top..s.view.size[1] - bottom).contains(&at[1])
        || super::super::player::covers(s, at)
    {
        return None;
    }
    let p = s.view.to_world(at);
    let shown = s.shown();
    let own = shown.item(root(s, source)?)?.bounds;
    let (width, height) = (own.width, own.height);
    if width <= 0. || height <= 0. {
        return None;
    }
    let mut x = (p.x - width / 2.).round();
    let y = if (own.y..own.y + height).contains(&p.y) {
        own.y
    } else {
        (p.y - height / 2.).round()
    };
    let rightward = p.x >= own.x + width / 2.;
    // Each neighbouring sheet rules out an interval of possible left edges.
    let mut blocked = vec![];
    for id in &shown.document.roots {
        let Some(item) = shown.item(id).filter(|item| item.visible) else {
            continue;
        };
        let r = item.bounds;
        if contains(r, p) {
            return None;
        }
        if y < r.y + r.height + GAP && y + height + GAP > r.y {
            blocked.push((r.x - width - GAP, r.x + r.width + GAP));
        }
    }
    blocked.sort_unstable_by(|a, b| {
        if rightward {
            a.0.total_cmp(&b.0)
        } else {
            b.1.total_cmp(&a.1)
        }
    });
    for (start, end) in blocked {
        if start < x && x < end {
            x = if rightward { end.ceil() } else { start.floor() };
        }
    }
    Some(Rect {
        x,
        y,
        width,
        height,
    })
}

pub(super) fn commands(s: &Ink, source: &str, id: &str, dest: Rect) -> Option<Vec<Command>> {
    let shown = s.shown();
    let screen = root(s, source)?;
    let parent = shown.item(screen)?;
    let name = t("New sheet");
    let duplicate = |source: &str, id: &str, offset| Command::Duplicate {
        id: source.into(),
        new_id: id.into(),
        offset,
    };
    // A layer inside an instance has no independent document ID to duplicate.
    if screen == source || is_virtual(source) {
        let offset = Point {
            x: dest.x - parent.bounds.x,
            y: dest.y - parent.bounds.y,
        };
        return Some(vec![
            duplicate(screen, id, offset),
            Command::Update {
                id: id.into(),
                patch: patch([("name", json!(name))]),
            },
        ]);
    }
    let layer = shown.item(source)?;
    let sheet = Node {
        id: id.into(),
        page_id: s.page_id.clone(),
        kind: Kind::Frame,
        name: name.into(),
        x: dest.x,
        y: dest.y,
        width: dest.width,
        height: dest.height,
        fill: parent.node.fill.clone(),
        clip: true,
        ..Node::default()
    };
    let copy = new_id("copy");
    Some(vec![
        Command::Create {
            node: sheet,
            parent: None,
            index: None,
        },
        duplicate(source, &copy, Point::default()),
        Command::Reparent {
            id: copy.clone(),
            parent: Some(id.into()),
            index: None,
        },
        Command::Update {
            id: copy,
            patch: patch([
                ("x", json!((dest.width - layer.local.width) / 2.)),
                ("y", json!((dest.height - layer.local.height) / 2.)),
                ("width", json!(layer.local.width)),
                ("height", json!(layer.local.height)),
            ]),
        },
    ])
}
