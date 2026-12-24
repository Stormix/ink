//! Pen's icon layers as Ink's icon paths, which remember the library and name they came from.

use crate::source::Object;
use crate::stack;
use ink_model::{
    Blend, Cap, IconSource, Join, Kind, Node, PathData, Rect, Source, Stroke, StrokeAlign,
};
use ink_paths::icons;

/// The square that stands in for an icon Ink does not have.
const BOX: &str = "M4 4H20V20H4ZM4 4L20 20M20 4L4 20";
const BOX_VIEW: f32 = 24.;
const BOX_LINE: f32 = 1.;

pub enum Drawn {
    Exact,
    /// The icon of the same name in the set that Pen's library grew into.
    Similar,
    Missing,
}

/// Draws an icon in a square. An icon Ink does not have becomes a crossed box that keeps its
/// source, so it can be swapped in the editor and saved for Pen again.
pub fn draw(library: &str, name: &str, side: f32, color: &str) -> Result<(Node, Drawn), String> {
    if let Some(icon) = icons::find(library, name) {
        return Ok((icon.node(String::new(), side, color)?, Drawn::Exact));
    }
    // Lucide began as a copy of Feather and kept its names.
    if library == "feather"
        && let Some(icon) = icons::find("lucide", name)
    {
        return Ok((icon.node(String::new(), side, color)?, Drawn::Similar));
    }
    let mut node = Node {
        kind: Kind::Path,
        width: side,
        height: side,
        path: ink_paths::parse(BOX)?,
        view_box: Some(view(BOX_VIEW)),
        stroke: Some(Stroke {
            color: color.into(),
            width: BOX_LINE * side / BOX_VIEW,
        }),
        ..Node::default()
    };
    if ![library, name].iter().any(|part| part.trim().is_empty()) {
        node.shape.icon = Some(IconSource {
            library: library.into(),
            name: name.into(),
            license: "stand-in".into(),
        });
    }
    Ok((node, Drawn::Missing))
}

fn view(side: f32) -> Rect {
    Rect {
        x: 0.,
        y: 0.,
        width: side,
        height: side,
    }
}

/// The library and name for Pen, when the layer still looks the way Pen would draw that icon.
pub fn source(node: &Node) -> Option<Object> {
    let own = node
        .shape
        .icon
        .as_ref()
        .filter(|_| node.kind == Kind::Path)?;
    let square = (node.width - node.height).abs() <= 0.01;
    let (path, side, line, cap, join): (PathData, f32, f32, Cap, Join) =
        if let Some(icon) = icons::find(&own.library, &own.name) {
            // Only sets drawn with lines are in Pen under the same name.
            let line = icon.library.stroke?;
            let path = icon.path().ok()?;
            (path, icon.library.view, line, Cap::Round, Join::Round)
        } else {
            let path = ink_paths::parse(BOX).ok()?;
            (path, BOX_VIEW, BOX_LINE, Cap::Butt, Join::Miter)
        };
    let stroke = node.stroke.as_ref()?;
    let style = &node.appearance.stroke;
    let width = line * node.width / side;
    let plain = square
        && node.path == path
        && node.view_box == Some(view(side))
        && stack::fills(node, node.width, node.height).is_empty()
        && (stroke.width - width).abs() <= 0.02 * width
        && style.cap == cap
        && style.join == join
        && style.dashes.is_empty()
        && node.stroke_align() == StrokeAlign::Center
        && stack::strokes(node).iter().all(|paint| {
            matches!(paint.source, Source::Solid { .. }) && paint.blend == Blend::Normal
        });
    plain.then(|| {
        let mut out = Object::new();
        out.insert("library".into(), own.library.clone().into());
        out.insert("icon".into(), own.name.clone().into());
        out
    })
}
