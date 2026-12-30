use std::collections::BTreeMap;

use ink_model::{Document, EffectKind, Node, Paint, Shader, Source, families, video_mime};
use ink_scene::{Item, is_picture, text::Fonts};
use serde::{Deserialize, Serialize};

use super::{Layer, public};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Asset {
    Included,
    Missing,
    Unreadable,
    Omitted,
}

impl Asset {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Included => "included",
            Self::Missing => "missing",
            Self::Unreadable => "could not decode",
            Self::Omitted => "omitted",
        }
    }

    fn status(doc: &Document, id: &str) -> Self {
        let Some(asset) = doc.assets.get(id) else {
            return Self::Missing;
        };
        if doc.fonts.iter().any(|face| face.asset == id) {
            return Self::Omitted;
        }
        let decoded = match asset.mime.as_str() {
            "image/png" | "image/jpeg" | "image/webp" => is_picture(asset),
            mime if ink_model::is_video_mime(mime) => video_mime(&asset.data) == Some(mime),
            _ => return Self::Omitted,
        };
        if decoded {
            Self::Included
        } else {
            Self::Unreadable
        }
    }
}

pub(super) fn family_names(node: &Node) -> impl Iterator<Item = &str> {
    let spans = node
        .typography
        .spans
        .iter()
        .filter_map(|s| s.font_family.as_deref());
    std::iter::once(node.font_family.as_str())
        .chain(spans)
        .flat_map(families)
}

pub(super) fn safe_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..")
        && !id.contains(['/', '\\', ':'])
        && !id.contains(char::is_control)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Font {
    Attached,
    Installed,
    Missing,
}

impl Font {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Attached => "attached, file omitted",
            Self::Installed => "available locally",
            Self::Missing => "missing",
        }
    }
}

impl Layer {
    pub(super) fn resources(
        &mut self,
        doc: &Document,
        item: &Item,
        assets: &mut BTreeMap<String, Asset>,
        fonts: &mut BTreeMap<String, Font>,
    ) {
        let node = &item.node;
        if self.typography.is_some() {
            for family in family_names(node) {
                fonts.entry(public(family)).or_insert_with(|| {
                    if !Fonts::of(doc).has(family) {
                        Font::Missing
                    } else if doc
                        .fonts
                        .iter()
                        .any(|face| face.family.eq_ignore_ascii_case(family))
                    {
                        Font::Attached
                    } else {
                        Font::Installed
                    }
                });
            }
            if item.text.as_ref().is_some_and(|block| block.unpainted > 0) {
                self.losses
                    .insert("Some glyphs are missing from the image.".into());
            }
        }
        for paint in node.fills(item.local.width, item.local.height) {
            self.paint(doc, "fill", paint);
        }
        if let Some(stroke) = node.stroke_style() {
            for paint in stroke.paints {
                self.paint(doc, "stroke", paint);
            }
        }
        for effect in node.effects() {
            let name = match effect {
                EffectKind::DropShadow(_) => "drop shadow",
                EffectKind::InnerShadow(_) => "inner shadow",
                EffectKind::LayerBlur(_) => "layer blur",
                EffectKind::BackdropBlur(_) => "backdrop blur",
                EffectKind::Glass(_) => "glass",
                EffectKind::Shader(shader) => {
                    self.shader(doc, &shader);
                    continue;
                }
            };
            self.unsupported(name);
        }
        let look = &node.appearance;
        for (used, name) in [
            (look.noise.is_some(), "noise"),
            (look.rough_edge.is_some(), "rough edge"),
            (look.bevel.is_some(), "bevel"),
            (look.outer_glow.is_some(), "outer glow"),
            (look.inner_glow.is_some(), "inner glow"),
            (look.motion_blur.is_some(), "motion blur"),
            (look.adjust.is_some(), "color adjustment"),
            (look.dissolve.is_some(), "dissolve"),
            (look.fade.is_some(), "fade"),
            (look.soft_edge.is_some(), "soft edge"),
        ] {
            if used {
                self.unsupported(name);
            }
        }
        for id in &self.assets {
            assets
                .entry(id.clone())
                .or_insert_with(|| Asset::status(doc, id));
        }
    }

    fn unsupported(&mut self, name: &str) {
        self.losses.insert(format!(
            "Unsupported effect in the summary · {name}. See the reference image."
        ));
    }

    fn shader(&mut self, doc: &Document, shader: &Shader) {
        self.unsupported("shader");
        // The shader's channels and mask can contain more than the rendered result.
        for id in shader
            .fallback
            .iter()
            .chain(&shader.mask)
            .chain(shader.images.iter().flatten())
        {
            if !doc.assets.contains_key(id) {
                self.losses
                    .insert(format!("Missing shader image {}.", public(id)));
            }
        }
    }

    fn image(&mut self, id: String) {
        if safe_id(&id) {
            self.assets.insert(id);
        } else {
            self.losses
                .insert("An image with an invalid asset ID was omitted.".into());
        }
    }

    fn paint(&mut self, doc: &Document, slot: &str, paint: Paint) {
        if paint.pattern.is_some() {
            self.unsupported("pattern");
            return;
        }
        match paint.source {
            Source::Solid { color } => self.colors.push(format!("{slot} {color}")),
            Source::Image { asset, poster, .. } => {
                if let Some(id) = poster
                    && doc
                        .assets
                        .get(&asset)
                        .is_none_or(|a| ink_model::is_video_mime(&a.mime))
                {
                    self.image(id);
                }
                self.image(asset);
            }
            Source::Shader { shader } => self.shader(doc, &shader),
            Source::Mesh { .. } => self.unsupported("mesh"),
            Source::Model { .. } => self.unsupported("3D model"),
            Source::Gradient { stops, .. } => {
                let colors: Vec<_> = stops.into_iter().map(|stop| stop.color).collect();
                self.colors
                    .push(format!("{slot} gradient {}", colors.join(" → ")));
            }
        }
    }
}
