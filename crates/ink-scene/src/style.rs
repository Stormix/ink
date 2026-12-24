use crate::{Item, Scene, geometry, geometry::Radii};
use ink_model::{Kind, Rect};
use std::borrow::Cow;
use tiny_skia::{Color, FillRule, Path};

/// Largest image a capture may produce, about 400 MB of pixels.
pub const PIXEL_LIMIT: f64 = 100_000_000.;

/// Parses a validated `#RRGGBB` or `#RRGGBBAA` color.
pub fn color(value: &str) -> Color {
    let channel = |at: usize| {
        value
            .get(at..at + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
    };
    let [r, g, b] = [1, 3, 5].map(|at| channel(at).unwrap_or(0));
    Color::from_rgba8(r, g, b, channel(7).unwrap_or(255))
}

/// Where a node's own paint goes, in its local space.
#[derive(Clone, Copy)]
pub enum Shape {
    Box(Rect, Radii),
    Ellipse(Rect),
    /// Curves of a path, polygon or partial ellipse.
    Curves,
    /// Glyphs.
    Glyphs,
}

impl Shape {
    pub fn of(item: &Item) -> Option<Self> {
        let whole = item.outline.is_none();
        Some(match item.node.kind {
            Kind::Group | Kind::Instance => return None,
            Kind::Rectangle if item.node.shape.polygon.is_some() => Self::Curves,
            Kind::Ellipse if !whole || item.node.shape.arc.is_some_and(|arc| arc.sweep == 0.) => {
                Self::Curves
            }
            Kind::Frame | Kind::Rectangle => Self::frame(item),
            Kind::Ellipse => Self::Ellipse(item.frame()),
            Kind::Path => Self::Curves,
            Kind::Text => Self::Glyphs,
        })
    }

    /// The layer's box with its own corners, which is also what a clipping frame clips to.
    pub fn frame(item: &Item) -> Self {
        let rect = item.frame();
        let radii = ink_paths::radii(&item.node, rect.width, rect.height);
        Self::Box(rect, radii.into())
    }

    /// Moves a box or ellipse edge outwards, or inwards when negative. Square corners stay square.
    /// Curves and glyphs are returned as they are.
    pub fn grow(self, amount: f32) -> Self {
        match self {
            Self::Box(rect, radii) => Self::Box(
                geometry::grow(rect, amount),
                geometry::corner(rect, radii).grow(amount),
            ),
            Self::Ellipse(rect) => Self::Ellipse(geometry::grow(rect, amount)),
            other => other,
        }
    }

    /// Whether an inside stroke is so wide that it covers the whole shape.
    pub fn is_swallowed(self, stroke: f32) -> bool {
        match self {
            Self::Box(rect, _) | Self::Ellipse(rect) => stroke >= rect.width.min(rect.height),
            Self::Curves | Self::Glyphs => false,
        }
    }
}

/// The path a shape paints, in the layer's own space, with the rule that fills it. Painting, SVG
/// and clipping all use this, so they agree on every outline.
pub fn outline(item: &Item, shape: Shape) -> Option<(Cow<'_, Path>, FillRule)> {
    let path = match shape {
        Shape::Box(rect, radii) => Cow::Owned(geometry::rounded(rect, radii)?),
        Shape::Ellipse(rect) => Cow::Owned(geometry::ellipse(rect)?),
        Shape::Curves => Cow::Borrowed(item.outline.as_deref()?),
        Shape::Glyphs => Cow::Borrowed(item.text.as_ref()?.outline.as_ref()?),
    };
    Some((path, rule(item)))
}

pub fn rule(item: &Item) -> FillRule {
    if item.node.kind == Kind::Path && item.node.even_odd {
        FillRule::EvenOdd
    } else {
        FillRule::Winding
    }
}

/// Area and top layers of a capture. Frames keep their exact box, so pixels line up with layout.
/// Other layers include their strokes, shadows and overflowing children.
pub fn capture(scene: &Scene, id: Option<&str>) -> Result<(Rect, Vec<usize>), String> {
    let (area, roots) = match id {
        Some(id) => {
            let index = *scene
                .index
                .get(id)
                .ok_or_else(|| format!("No layer {id} to capture"))?;
            let item = &scene.items[index];
            if !item.node.visible {
                return Err(format!("Layer {id} is hidden"));
            }
            let area = if item.node.kind == Kind::Frame {
                item.bounds
            } else {
                item.reach
            };
            (area, vec![index])
        }
        None => {
            let roots = (0..scene.items.len())
                .filter(|index| scene.items[*index].parent_index.is_none())
                .collect();
            (
                scene
                    .extent()
                    .ok_or("The document has nothing visible to capture")?,
                roots,
            )
        }
    };
    if area.width <= 0. || area.height <= 0. {
        return Err("The captured area is empty".into());
    }
    Ok((area, roots))
}
