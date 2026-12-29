//! The portable part of a frozen frame. Source layers and files stay in the document.

mod dependencies;
mod resources;
mod tokens;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use ink_model::{Direction, Document, Kind, Layout, Rect, TextLook};
use ink_scene::Scene;
use serde::{Deserialize, Serialize};

use dependencies::Dependencies;
use resources::{Asset, Font};
use tokens::Token;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Content {
    layers: Vec<Layer>,
    assets: BTreeMap<String, Asset>,
    fonts: BTreeMap<String, Font>,
    signature: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Layer {
    id: String,
    name: String,
    kind: Kind,
    depth: usize,
    local: Rect,
    layout: Layout,
    radius: f32,
    text: Option<String>,
    typography: Option<TextLook>,
    colors: Vec<String>,
    tokens: Vec<Token>,
    assets: BTreeSet<String>,
    losses: BTreeSet<String>,
}

impl Content {
    pub fn collect(doc: &Document, scene: &Scene, frame: &str) -> Result<Self, String> {
        let root = scene
            .get(frame)
            .filter(|item| item.visible && item.node.kind == Kind::Frame)
            .ok_or("Select a visible frame to hand off.")?;
        if std::iter::successors(Some(root), |item| scene.get(item.parent.as_deref()?))
            .any(|item| item.node.opacity <= 0.)
        {
            return Err("Select a visible frame to hand off.".into());
        }
        let crop = if root.is_tilted() {
            root.reach
        } else {
            root.bounds
        };
        let mut deps = Dependencies::new(doc);
        let mut layers = Vec::new();
        let mut assets = BTreeMap::new();
        let mut fonts = BTreeMap::new();
        for (item, depth, _) in crate::capture::visible(scene, Some(frame), crop) {
            let node = &item.node;
            deps.layer(item)?;
            let text = node.kind == Kind::Text;
            let mut layer = Layer {
                id: public(&node.id),
                name: public(&node.name),
                kind: node.kind,
                depth,
                local: item.local,
                layout: node.layout.clone(),
                radius: node.radius,
                text: text.then(|| public(&node.text)),
                typography: text.then(|| TextLook {
                    font_family: public(&node.font_family),
                    ..TextLook::of(node)
                }),
                colors: Vec::new(),
                tokens: tokens::used(doc, scene, item),
                assets: BTreeSet::new(),
                losses: BTreeSet::new(),
            };
            layer.resources(doc, item, &mut assets, &mut fonts);
            layers.push(layer);
        }
        if layers.first().is_none_or(|layer| layer.depth != 0) {
            return Err("The frame has no visible area.".into());
        }
        Ok(Self {
            layers,
            assets,
            fonts,
            signature: deps.finish(frame)?,
        })
    }

    pub fn current(&self, doc: &Document, scene: &Scene, frame: &str) -> bool {
        Self::collect(doc, scene, frame).is_ok_and(|content| content == *self)
    }

    /// Only embedded artwork. Never follow links or include attached font files.
    pub fn assets(&self) -> impl Iterator<Item = &str> {
        self.assets.iter().filter_map(|(id, status)| {
            (*status == Asset::Included && resources::safe_id(id)).then_some(id.as_str())
        })
    }

    pub fn summary(&self) -> String {
        let mut out = String::new();
        for layer in &self.layers {
            layer.describe(&mut out);
        }
        for (name, font) in &self.fonts {
            let _ = writeln!(out, "Font {name} ({})", font.label());
        }
        for (id, asset) in &self.assets {
            let _ = writeln!(out, "Asset {id} ({})", asset.label());
        }
        out
    }
}

impl Layer {
    fn describe(&self, out: &mut String) {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.local;
        let indent = "  ".repeat(self.depth.min(12));
        let _ = write!(
            out,
            "{indent}{:?} {} [{}] · {width} × {height} px",
            self.kind, self.name, self.id
        );
        if self.depth > 0 {
            let _ = write!(out, " at ({x}, {y})");
        }
        let Layout {
            direction,
            gap,
            padding: [top, right, bottom, left],
            ..
        } = self.layout;
        if direction != Direction::Free {
            let _ = write!(
                out,
                " · {direction:?} · gap {gap} px · padding {top} {right} {bottom} {left} px"
            );
        }
        if let Some(tracks) = &self.layout.tracks {
            out.push_str(" · columns");
            for track in tracks {
                let _ = write!(out, " {track}");
            }
        }
        if self.radius > 0. {
            let _ = write!(out, " · radius {} px", self.radius);
        }
        if let (Some(text), Some(style)) = (&self.text, &self.typography) {
            let _ = write!(
                out,
                " · {text:?} · {} {} px, weight {}",
                style.font_family, style.font_size, style.font_weight
            );
            if style.italic {
                out.push_str(" italic");
            }
            if let Some(height) = style.line_height {
                let _ = write!(out, ", line height {height}");
            }
        }
        for color in &self.colors {
            let _ = write!(out, " · {color}");
        }
        for id in &self.assets {
            let _ = write!(out, " · asset {id}");
        }
        out.push('\n');
        for token in &self.tokens {
            let _ = writeln!(out, "{indent}  {token}");
        }
        for loss in &self.losses {
            let _ = writeln!(out, "{indent}  {loss}");
        }
    }
}

// Labels and visible text can themselves contain a pasted local filename.
pub(super) fn public(value: &str) -> String {
    if value.contains('\\')
        || value.contains(":/")
        || value
            .split_whitespace()
            .any(|word| word.starts_with('/') || word.starts_with("~/") || word.starts_with("../"))
    {
        return "[path omitted]".into();
    }
    value.to_owned()
}
