//! Pen's icon layers as Ink's icon paths, which remember the library and name they came from.

use crate::source::Object;
use crate::stack;
use ink_model::{Blend, Cap, IconSource, Join, Kind, Node, Paint, Rect, Source, Stroke, StrokeAlign};
use ink_paths::icons;

/// The square that stands in for an icon Ink does not have.
const BOX: &str = "M4 4H20V20H4ZM4 4L20 20M20 4L4 20";
const BOX_VIEW: f32 = 24.;
const BOX_LINE: f32 = 1.;
pub const MATERIAL: &str = "Material Symbols Rounded";

fn lookup<'a>(library: &'a str, name: &'a str) -> (&'a str, &'a str) {
    match library {
        "phosphor" => {
            if let Some(base) = name.strip_suffix("-fill") {
                ("phosphor-fill", base)
            } else if let Some(base) = name.strip_suffix("-bold") {
                ("phosphor-bold", base)
            } else {
                (library, name)
            }
        }
        MATERIAL => (icons::MATERIAL, name),
        _ => (library, name),
    }
}

pub enum Drawn {
    Exact,
    /// The icon of the same name in the set that Pen's library grew into.
    Similar,
    Missing,
}

/// Draws an icon in a square. An icon Ink does not have becomes a crossed box that keeps its
/// source, so it can be swapped in the editor and saved for Pen again.
pub fn draw(
    library: &str,
    name: &str,
    weight: Option<u16>,
    side: f32,
    color: &str,
) -> Result<(Node, Drawn), String> {
    let (set, key) = lookup(library, name);
    if let Some(icon) = icons::find(set, key) {
        return Ok((
            icon.weighted_node(String::new(), side, color, weight)?,
            Drawn::Exact,
        ));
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
            weight,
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
    if (node.width - node.height).abs() > 0.01 {
        return None;
    }
    let mut out = Object::new();
    let mut library = own.library.as_str();
    let mut name = own.name.clone();
    if own.license == "stand-in" {
        if node.path != ink_paths::parse(BOX).ok()?
            || node.view_box != Some(view(BOX_VIEW))
            || !plain_line(node, BOX_VIEW, BOX_LINE, Cap::Butt, Join::Miter)
        {
            return None;
        }
    } else {
        let icon = icons::find(library, &name)?;
        let side = icon.library.view;
        if node.view_box != Some(view(side)) || node.path != icon.path(own.weight).ok()? {
            return None;
        }
        if let Some(line) = icon.library.stroke {
            if !plain_line(node, side, line, Cap::Round, Join::Round) {
                return None;
            }
        } else {
            let fills = stack::fills(node, node.width, node.height);
            let single = fills.len() == 1 && plain_color(&fills[0]);
            if node.stroke.is_some() || node.even_odd || !(single || has_shader(&fills)) {
                return None;
            }
        }
        match library {
            "phosphor-fill" | "phosphor-bold" => {
                name.push_str(library.strip_prefix("phosphor")?);
                library = "phosphor";
            }
            icons::MATERIAL => library = MATERIAL,
            _ => {}
        }
    }
    out.insert("library".into(), library.into());
    out.insert("icon".into(), name.into());
    if let Some(weight) = own.weight {
        out.insert("weight".into(), weight.into());
    }
    Some(out)
}

fn plain_color(paint: &Paint) -> bool {
    matches!(paint.source, Source::Solid { .. }) && paint.blend == Blend::Normal
}

fn has_shader(paints: &[Paint]) -> bool {
    paints
        .iter()
        .any(|paint| matches!(paint.source, Source::Shader { .. }))
}

fn plain_line(node: &Node, side: f32, line: f32, cap: Cap, join: Join) -> bool {
    let Some(stroke) = &node.stroke else {
        return false;
    };
    let style = &node.appearance.stroke;
    let width = line * node.width / side;
    let paints = stack::strokes(node);
    stack::fills(node, node.width, node.height).is_empty()
        && (stroke.width - width).abs() <= 0.02 * width
        && style.cap == cap
        && style.join == join
        && style.dashes.is_empty()
        && node.stroke_align() == StrokeAlign::Center
        && (paints.iter().all(plain_color) || has_shader(&paints))
}
