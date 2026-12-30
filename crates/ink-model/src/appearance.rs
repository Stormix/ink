//! Layered paints, stroke styling and effects.
//!
//! `Node.fill`, `Node.stroke` and `Node.shadow` stay the first entry of each stack, so documents and
//! clients that only know those keep working. `Appearance` styles that first entry and adds more
//! on top. Renderers and exporters read the merged result from `Node::fills`, `Node::stroke_style`
//! and `Node::effects`.
//!
//! A layer paints from back to front: backdrop blur and glass, drop shadows, outer glow, fills, inner
//! shadows, inner glow, bevel, stroke, children. A clipping layer paints its stroke after its children. Layer blur, then
//! opacity, then the layer's blend mode apply to all of that except the backdrop. Colour
//! adjustments, a fade and a dissolve come between blur and opacity, and the last two also cut the
//! backdrop. See `Finish`.

use super::*;
use std::sync::Arc;

mod bevel;
mod color;
mod color_space;
mod detail;
mod glow;
mod gradient;
mod headroom;
mod finish;
mod light;
mod mask;
mod glass;
mod mesh;
mod model;
mod pattern;
mod soft_edge;
mod softness;
mod stroke_art;
mod texture;
mod presets;
mod uniforms;
pub use presets::{SHADER_PRESETS, ShaderPreset};
pub use bevel::Bevel;
pub use detail::ShaderDetail;
pub use glow::Glow;
pub use mask::MaskMode;
pub use model::{
    MODEL_BYTES, MODEL_LENGTH, MODEL_LENSES, MODEL_LIGHT_PITCH, MODEL_MIME, MODEL_PITCH, MODEL_POSES, ModelArtwork, ModelCamera, ModelLight, ModelPose, ModelView,
};
pub use gradient::{
    GradientStyle, HuePath, Interpolation, MAX_GRADIENT_POINTS, PlainRamp, Ramp, Spread,
    color_channels, from_oklab, to_oklab,
};
pub(crate) use glass::unstored;
pub use headroom::{MAX_HEADROOM, headroom_level, level_code};
pub use light::{FollowLight, LIGHT_HEIGHTS, Light};
pub use pattern::{PATTERN_SCALES, Pattern, Tiling};
pub use soft_edge::{SoftEdge, SoftSide};
pub(crate) use stroke_art::is_bindable as is_bindable_stroke;
pub use stroke_art::{
    ARROW_SIZES, ArrowKind, Arrowhead, BRISTLES, Brush, BrushKind, DOT_SPACING, MAX_GAPS,
    MAX_STROKE_SEED, MAX_WIDTH_FACTOR, MAX_WIDTH_POINTS, MAX_WIGGLE, StrokeArt, WIGGLE_LENGTHS,
    WidthPoint, Wiggle,
};
pub use uniforms::{ShaderControl, ShaderValue};
pub use color::parse_color;
pub use color_space::{
    ColorSpace, convert_code, convert_linear, decode_channel, encode_channel,
};
pub use texture::{
    MAX_NOISE_COLORS, MAX_ROUGH_DEPTH, MAX_TEXTURE_SEED, Noise, RoughEdge, TEXTURE_SIZES,
};
pub use softness::{MotionBlur, ProgressiveBlur};
pub use finish::{Adjust, Dissolve, Fade, Finish, GRAIN};

pub const MAX_PAINTS: usize = 32;
pub const MAX_EFFECTS: usize = 32;
pub const MAX_SHADER_IMAGES: usize = 4;
pub const MAX_SHADER_BYTES: usize = 64 * 1024;
pub const MAX_MESH_SIDE: u32 = 24;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    /// How `Node.fill`, the bottom fill, is mixed in.
    pub fill: Mix,
    /// Fills over `Node.fill`, bottom first.
    pub fills: Vec<Paint>,
    pub stroke: StrokeStyle,
    /// How `Node.shadow`, the first effect, is mixed in.
    pub shadow: Mix,
    /// Effects after `Node.shadow`. Of two shadows, the later one is in front.
    pub effects: Vec<Effect>,
    /// Smears the finished layer along a line, after its layer blurs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion_blur: Option<MotionBlur>,
    /// How the finished layer blends with what is behind it.
    pub blend: Blend,
    /// What the layer's own color codes are for. sRGB without one. Children have their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_space: Option<ColorSpace>,
    /// Stops above white the finished layer and its children reach where there is room for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headroom: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noise: Option<Noise>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rough_edge: Option<RoughEdge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjust: Option<Adjust>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fade: Option<Fade>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dissolve: Option<Dissolve>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outer_glow: Option<Glow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner_glow: Option<Glow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bevel: Option<Bevel>,
    /// The effects that take their direction from `DesignSystem::light`, once there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<FollowLight>,
    /// Fades one side of the finished layer, after its blurs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub soft_edge: Option<SoftEdge>,
    /// Makes the layer a mask for the ones over it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<MaskMode>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    LinearDodge,
    LinearBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl Blend {
    pub const ALL: [Self; 18] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::ColorDodge,
        Self::ColorBurn,
        Self::LinearDodge,
        Self::LinearBurn,
        Self::HardLight,
        Self::SoftLight,
        Self::Difference,
        Self::Exclusion,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminosity,
    ];

    /// Blend name for the inspector. Linear burn and dodge have no equivalent in CSS.
    pub fn css(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::ColorDodge => "color-dodge",
            Self::ColorBurn => "color-burn",
            Self::LinearDodge => "linear-dodge",
            Self::LinearBurn => "linear-burn",
            Self::HardLight => "hard-light",
            Self::SoftLight => "soft-light",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Color => "color",
            Self::Luminosity => "luminosity",
        }
    }
}

/// Visibility, opacity and blend mode of a paint kept in one of the node's own properties.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mix {
    pub visible: bool,
    pub opacity: f32,
    pub blend: Blend,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            visible: true,
            opacity: 1.,
            blend: Blend::Normal,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paint {
    pub visible: bool,
    pub opacity: f32,
    pub blend: Blend,
    pub source: Source,
    /// Copies of another layer, in place of `source`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Pattern>,
}

impl Default for Paint {
    fn default() -> Self {
        Self::new(Source::default(), Mix::default())
    }
}

impl Paint {
    pub fn new(source: Source, mix: Mix) -> Self {
        Self {
            visible: mix.visible,
            opacity: mix.opacity,
            blend: mix.blend,
            source,
            pattern: None,
        }
    }

    pub fn mix(&self) -> Mix {
        Mix {
            visible: self.visible,
            opacity: self.opacity,
            blend: self.blend,
        }
    }

    fn shows(&self) -> bool {
        self.visible && self.opacity > 0.
    }
}

/// What a paint draws. Points are fractions of the layer's box, so (0, 0) is its top left corner
/// and (1, 1) its bottom right one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    Solid {
        color: String,
    },
    /// Linear: runs from `from` to `to`, in bands along `side`.
    /// Radial: an ellipse around `from` that reaches `to` and `side`.
    /// Angular: turns clockwise around `from`, starting towards `to` and passing `side` at a
    /// quarter turn.
    Gradient {
        shape: GradientShape,
        from: Point,
        to: Point,
        side: Point,
        stops: Vec<Stop>,
        /// How colors mix, repeats, a diamond shape, free points and dithering.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<GradientStyle>,
    },
    Mesh {
        mesh: Mesh,
    },
    Shader {
        shader: Shader,
    },
    /// A 3D model, drawn to fit the box. It has no background of its own.
    Model {
        model: ModelView,
    },
    Image {
        asset: String,
        #[serde(default)]
        fit: ImageFit,
        /// The part of the picture to fit into the box, as fractions of the picture. It can reach
        /// past the edges, which leaves that area unpainted.
        #[serde(default)]
        crop: Option<ImageCrop>,
        /// Where `asset` came from. The asset always holds the last copy that was loaded.
        #[serde(default)]
        link: Option<Link>,
        /// When `asset` is a video, the image asset that shows while it isn't playing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        poster: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ImageCrop {
    /// Maps image fractions to crop fractions before fitting. The columns are the two
    /// axes of the image and the location of its top left corner.
    Transform([f32; 6]),
    Rect(Rect),
}

impl ImageCrop {
    pub fn matrix(self) -> [f32; 6] {
        match self {
            Self::Transform(matrix) => matrix,
            Self::Rect(rect) => {
                let (a, d) = (1. / rect.width, 1. / rect.height);
                [a, 0., 0., d, -rect.x * a, -rect.y * d]
            }
        }
    }

    pub fn valid(self) -> bool {
        match self {
            Self::Rect(crop) => {
                [crop.x, crop.y, crop.width, crop.height]
                    .into_iter()
                    .all(|value| value.abs() <= 1000.)
                    && crop.width >= 0.001
                    && crop.height >= 0.001
            }
            Self::Transform([a, b, c, d, x, y]) => {
                let det = a * d - b * c;
                [a, b, c, d].into_iter().all(|v| v.abs() <= 1000.)
                    && det != 0.
                    && [d, -b, -c, a, c * y - d * x, b * x - a * y]
                        .into_iter()
                        .all(|v| (v / det).abs() <= 1000.)
            }
        }
    }
}

impl Default for Source {
    fn default() -> Self {
        Self::Solid {
            color: "#D4D4D8".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientShape {
    #[default]
    Linear,
    Radial,
    Angular,
}

/// Where a linked image is loaded from, only ever when the user asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Link {
    /// Relative to the folder of the design file, with forward slashes.
    File {
        path: String,
    },
    Web {
        url: String,
    },
}

/// A grid of colored vertices joined by curves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mesh {
    /// Patches across and down. There is one more vertex than patches each way.
    pub columns: u32,
    pub rows: u32,
    /// Vertices in rows from the top left.
    pub points: Vec<MeshPoint>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeshPoint {
    pub position: Point,
    pub color: String,
    /// Curve handles towards the neighbouring vertices. A missing one keeps that end straight.
    pub left: Option<Point>,
    pub right: Option<Point>,
    pub up: Option<Point>,
    pub down: Option<Point>,
}

impl Default for Mesh {
    fn default() -> Self {
        Self::even(1, 1, |_, _| "#D4D4D8".into())
    }
}

impl Mesh {
    /// A flat grid over the whole box.
    pub fn even(columns: u32, rows: u32, color: impl Fn(f32, f32) -> String) -> Self {
        let at = |index: u32, count: u32| index as f32 / count as f32;
        let points = (0..=rows)
            .flat_map(|row| (0..=columns).map(move |column| (column, row)))
            .map(|(column, row)| {
                let (x, y) = (at(column, columns), at(row, rows));
                MeshPoint {
                    position: Point { x, y },
                    color: color(x, y),
                    ..MeshPoint::default()
                }
            })
            .collect();
        Self {
            columns,
            rows,
            points,
        }
    }

    pub fn index(&self, column: u32, row: u32) -> usize {
        (row * (self.columns + 1) + column) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeAlign {
    Inside,
    Center,
    Outside,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Join {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// Styles `Node.stroke`, which turns the stroke on and holds its width and bottom color.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StrokeStyle {
    /// How the bottom color is mixed in. Hide it to show only `paints`.
    pub base: Mix,
    /// Paints over the bottom color, bottom first.
    pub paints: Vec<Paint>,
    /// Inside for frames, rectangles and ellipses, and centered for paths and text, unless set.
    pub align: Option<StrokeAlign>,
    /// Top, right, bottom and left widths for frames and rectangles, instead of one width.
    pub sides: Option<[f32; 4]>,
    pub cap: Cap,
    pub join: Join,
    pub miter: f32,
    /// Alternating dash and gap lengths. Empty draws a solid line.
    pub dashes: Vec<f32>,
    pub dash_offset: f32,
    /// How the width changes from the start of each contour to its end. Even without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_profile: Option<Vec<WidthPoint>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brush: Option<Brush>,
    /// What open contours start and end with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_arrow: Option<Arrowhead>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_arrow: Option<Arrowhead>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wiggle: Option<Wiggle>,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            base: Mix::default(),
            paints: vec![],
            align: None,
            sides: None,
            cap: Cap::Butt,
            join: Join::Miter,
            miter: 4.,
            dashes: vec![],
            dash_offset: 0.,
            width_profile: None,
            brush: None,
            start_arrow: None,
            end_arrow: None,
            wiggle: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Effect {
    pub visible: bool,
    pub kind: EffectKind,
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            visible: true,
            kind: EffectKind::DropShadow(ShadowEffect::default()),
        }
    }
}

/// Blurs have a standard deviation of half their radius, like `Shadow::blur`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectKind {
    DropShadow(ShadowEffect),
    InnerShadow(ShadowEffect),
    LayerBlur(BlurEffect),
    /// Blurs what is behind the layer, inside its shape.
    BackdropBlur(BlurEffect),
    Glass(Glass),
    Shader(Shader),
}

/// Keep the entire imported object, including parameters this version cannot interpret.
/// A fill uses its enclosing paint's mix. An effect uses its own opacity and blend.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shader {
    pen: Arc<Value>,
    /// Keep a linked fragment portable without changing the original relative URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_code: Option<Arc<str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<String>,
    /// Asset IDs by channel. A missing image must not change later channel numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Option<String>>,
    /// Empty for positional channels, otherwise one Pen sampler name per channel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_uniforms: Vec<String>,
    #[serde(default = "shader_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub blend: Blend,
    #[serde(default, skip_serializing_if = "ShaderDetail::is_full")]
    pub detail: ShaderDetail,
}

fn shader_opacity() -> f32 {
    1.
}

impl Shader {
    pub fn from_pen(value: Value) -> Self {
        Self {
            pen: Arc::new(value),
            linked_code: None,
            fallback: None,
            mask: None,
            images: Vec::new(),
            image_uniforms: Vec::new(),
            opacity: 1.,
            blend: Blend::Normal,
            detail: ShaderDetail::Full,
        }
    }

    pub fn pen(&self) -> Value {
        self.pen_ref().clone()
    }

    pub fn pen_ref(&self) -> &Value {
        self.pen.as_ref()
    }

    fn assets(&self) -> impl Iterator<Item = &str> {
        self.fallback
            .iter()
            .chain(&self.mask)
            .chain(self.images.iter().flatten())
            .map(String::as_str)
    }

    fn validate(&self) -> Result<(), String> {
        if self.pen.get("type").and_then(Value::as_str) != Some("shader") {
            return Err("expected a Pen shader object".into());
        }
        if !unit(self.opacity) {
            return Err("shader opacity must be from 0 to 1".into());
        }
        if self.images.len() > MAX_SHADER_IMAGES {
            return Err(format!(
                "a shader can have up to {MAX_SHADER_IMAGES} images"
            ));
        }
        if self
            .linked_code
            .as_ref()
            .is_some_and(|source| source.len() > MAX_SHADER_BYTES)
        {
            return Err("a linked shader can have up to 64 KiB of source".into());
        }
        if !self.image_uniforms.is_empty()
            && (self.image_uniforms.len() != self.images.len()
                || self
                    .image_uniforms
                    .iter()
                    .any(|name| !self.pen["uniforms"].get(name).is_some_and(Value::is_string)))
        {
            return Err("each named shader image needs a matching Pen uniform".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowEffect {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: String,
    pub opacity: f32,
    pub blend: Blend,
}

impl Default for ShadowEffect {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 4.,
            blur: 16.,
            spread: 0.,
            color: "#00000040".into(),
            opacity: 1.,
            blend: Blend::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BlurEffect {
    pub radius: f32,
    /// Changes the radius across the layer, ending at `radius`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progressive: Option<ProgressiveBlur>,
}

impl Default for BlurEffect {
    fn default() -> Self {
        Self::even(16.)
    }
}

/// Bends and frosts what is behind the layer, like a slab with rounded edges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Glass {
    /// Drawn over the backdrop. Its alpha is the strength of the tint.
    pub tint: String,
    /// Width of the curved edge.
    pub depth: f32,
    /// How far the edge bends the backdrop, from 0 to 1.
    pub refraction: f32,
    /// Blur radius of the backdrop.
    pub frost: f32,
    /// Strength of the lit rim, from 0 to 1.
    pub light: f32,
    /// Where the light comes from, in degrees clockwise from the right.
    pub angle: f32,
    /// How far the edge pulls red and blue apart, from 0 to 1.
    #[serde(skip_serializing_if = "glass::is_unset")]
    pub color_split: f32,
    /// How far the lit rim reaches across the curved edge, from 0 to 1.
    #[serde(skip_serializing_if = "glass::is_unset")]
    pub light_spread: f32,
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            tint: "#FFFFFF1F".into(),
            depth: 20.,
            refraction: 0.5,
            frost: 8.,
            light: 0.6,
            angle: 225.,
            color_split: 0.,
            light_spread: 0.,
        }
    }
}

/// Everything needed to draw a node's stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct Strokes {
    /// Top, right, bottom, left. All equal unless the box has a width per edge.
    pub widths: [f32; 4],
    pub align: StrokeAlign,
    pub cap: Cap,
    pub join: Join,
    pub miter: f32,
    pub dashes: Vec<f32>,
    pub dash_offset: f32,
    pub art: StrokeArt,
    /// Visible paints, bottom first.
    pub paints: Vec<Paint>,
}

impl Strokes {
    /// The width, when every edge has the same one.
    pub fn uniform(&self) -> Option<f32> {
        let [width, rest @ ..] = self.widths;
        rest.iter().all(|side| *side == width).then_some(width)
    }

    pub fn widest(&self) -> f32 {
        self.widths.into_iter().fold(0., f32::max)
    }

    /// How far the stroke reaches past each edge of the shape.
    pub fn outset(&self) -> [f32; 4] {
        let share = match self.align {
            StrokeAlign::Inside => 0.,
            StrokeAlign::Center => 0.5,
            StrokeAlign::Outside => 1.,
        };
        self.widths.map(|width| width * share)
    }

    /// How much of the shape the stroke covers along each edge.
    pub fn inset(&self) -> [f32; 4] {
        let share = match self.align {
            StrokeAlign::Inside => 1.,
            StrokeAlign::Center => 0.5,
            StrokeAlign::Outside => 0.,
        };
        self.widths.map(|width| width * share)
    }
}

impl Node {
    /// Visible fills from back to front, in a box of the given size.
    pub fn fills(&self, width: f32, height: f32) -> Vec<Paint> {
        let base = self
            .fill
            .as_ref()
            .map(|fill| Paint::new(Source::of(fill, width, height), self.appearance.fill));
        base.into_iter()
            .chain(self.appearance.fills.iter().cloned())
            .filter(Paint::shows)
            .collect()
    }

    pub fn has_fill(&self) -> bool {
        let base = self.appearance.fill;
        (self.fill.is_some() && base.visible && base.opacity > 0.)
            || self.appearance.fills.iter().any(Paint::shows)
    }

    /// The stroke, if it paints anything.
    pub fn stroke_style(&self) -> Option<Strokes> {
        let stroke = self.stroke.as_ref()?;
        let style = &self.appearance.stroke;
        let boxed = matches!(self.kind, Kind::Frame | Kind::Rectangle);
        let widths = style.sides.filter(|_| boxed).unwrap_or([stroke.width; 4]);
        let base = Paint::new(
            Source::Solid {
                color: stroke.color.clone(),
            },
            style.base,
        );
        let paints: Vec<_> = std::iter::once(base)
            .chain(style.paints.iter().cloned())
            .filter(Paint::shows)
            .collect();
        if paints.is_empty() || widths.iter().all(|width| *width <= 0.) {
            return None;
        }
        Some(Strokes {
            widths,
            align: self.stroke_align(),
            cap: style.cap,
            join: style.join,
            miter: style.miter,
            dashes: if style.dashes.iter().sum::<f32>() > 0. {
                style.dashes.clone()
            } else {
                vec![]
            },
            dash_offset: style.dash_offset,
            art: style.art(),
            paints,
        })
    }

    pub fn stroke_align(&self) -> StrokeAlign {
        self.appearance.stroke.align.unwrap_or(match self.kind {
            Kind::Path | Kind::Text => StrokeAlign::Center,
            _ => StrokeAlign::Inside,
        })
    }

    /// Visible effects in order, starting with `Node.shadow`.
    pub fn effects(&self) -> Vec<EffectKind> {
        let mix = self.appearance.shadow;
        let base = self.shadow.as_ref().filter(|_| mix.visible).map(|shadow| {
            EffectKind::DropShadow(ShadowEffect {
                x: shadow.x,
                y: shadow.y,
                blur: shadow.blur,
                spread: shadow.spread,
                color: shadow.color.clone(),
                opacity: mix.opacity,
                blend: mix.blend,
            })
        });
        let more = self.appearance.effects.iter();
        base.into_iter()
            .chain(more.filter(|effect| effect.visible).map(|e| e.kind.clone()))
            .collect()
    }

    /// Every effect, hidden ones included, from back to front.
    pub fn effect_list(&self) -> Vec<Effect> {
        let mix = self.appearance.shadow;
        let base = self.shadow.as_ref().map(|shadow| Effect {
            visible: mix.visible,
            kind: EffectKind::DropShadow(ShadowEffect {
                x: shadow.x,
                y: shadow.y,
                blur: shadow.blur,
                spread: shadow.spread,
                color: shadow.color.clone(),
                opacity: mix.opacity,
                blend: mix.blend,
            }),
        });
        let more = self.appearance.effects.iter().cloned();
        base.into_iter().chain(more).collect()
    }

    /// Replaces every effect.
    pub fn set_effects(&mut self, effects: Vec<Effect>) {
        let (shadow, mix, more) = split_effects(effects);
        self.shadow = shadow;
        self.appearance.shadow = mix;
        self.appearance.effects = more;
    }

    /// The property path for a part of an effect, such as `color` or `blur`.
    pub fn effect_property(&self, index: usize, part: &str) -> String {
        match (self.shadow.is_some(), index) {
            (true, 0) if part == "opacity" => "appearance.shadow.opacity".into(),
            (true, 0) => format!("shadow.{part}"),
            (first, _) => {
                let at = index - usize::from(first);
                format!("appearance.effects.{at}.kind.{part}")
            }
        }
    }

    /// The effect and the part of it that a property path names.
    pub fn effect_part<'a>(&self, path: &'a str) -> Option<(usize, &'a str)> {
        if path == "appearance.shadow.opacity" {
            return Some((0, "opacity"));
        }
        if let Some(part) = path.strip_prefix("shadow.") {
            return Some((0, part));
        }
        let (index, rest) = path.strip_prefix("appearance.effects.")?.split_once('.')?;
        let index = index.parse::<usize>().ok()? + usize::from(self.shadow.is_some());
        Some((index, rest.strip_prefix("kind.")?))
    }

    /// Images any of the node's paints use, hidden ones included.
    pub fn images(&self) -> impl Iterator<Item = &str> {
        let base = match &self.fill {
            Some(Fill::Image { asset, .. }) => Some(asset.as_str()),
            _ => None,
        };
        base.into_iter().chain(self.appearance.images())
    }

    /// Rewrites every color as `#RRGGBB` or `#RRGGBBAA`. Text that is not a color stays, so
    /// validation can reject it.
    pub fn normalize_colors(&mut self) {
        match &mut self.fill {
            Some(Fill::Solid { color }) => normalize(color),
            Some(Fill::Linear { stops, .. } | Fill::Radial { stops, .. }) => {
                stops.iter_mut().for_each(|stop| normalize(&mut stop.color));
            }
            Some(Fill::Image { .. }) | None => {}
        }
        if let Some(stroke) = &mut self.stroke {
            normalize(&mut stroke.color);
        }
        if let Some(shadow) = &mut self.shadow {
            normalize(&mut shadow.color);
        }
        self.appearance.normalize_colors();
        self.typography.normalize_colors();
    }
}

/// The first effect goes into the layer's own `shadow` when that can hold it.
fn split_effects(mut effects: Vec<Effect>) -> (Option<Shadow>, Mix, Vec<Effect>) {
    let Some(Effect {
        visible,
        kind: EffectKind::DropShadow(shadow),
    }) = effects.first().cloned()
    else {
        return (None, Mix::default(), effects);
    };
    effects.remove(0);
    let mix = Mix {
        visible,
        opacity: shadow.opacity,
        blend: shadow.blend,
    };
    let shadow = Shadow {
        x: shadow.x,
        y: shadow.y,
        blur: shadow.blur,
        spread: shadow.spread,
        color: shadow.color,
    };
    (Some(shadow), mix, effects)
}

/// The change that makes `effects` everything a layer has.
pub fn effects_patch(effects: Vec<Effect>) -> Patch {
    let (shadow, mix, more) = split_effects(effects);
    let look = serde_json::json!({ "shadow": mix, "effects": more });
    Patch::from_iter([
        ("shadow".to_owned(), serde_json::json!(shadow)),
        ("appearance".to_owned(), look),
    ])
}

fn normalize(color: &mut String) {
    if let Some(parsed) = parse_color(color) {
        *color = parsed;
    }
}

impl Source {
    /// The same paint as a plain fill, in a box of the given size.
    pub fn of(fill: &Fill, width: f32, height: f32) -> Self {
        match fill {
            Fill::Solid { color } => Self::Solid {
                color: color.clone(),
            },
            Fill::Linear { angle, stops } => {
                let [from, to, side] = linear_handles(*angle, width, height);
                Self::Gradient {
                    shape: GradientShape::Linear,
                    from,
                    to,
                    side,
                    stops: stops.clone(),
                    style: None,
                }
            }
            Fill::Radial {
                center,
                radius,
                stops,
            } => Self::Gradient {
                shape: GradientShape::Radial,
                from: *center,
                to: Point {
                    x: center.x + radius,
                    y: center.y,
                },
                side: Point {
                    x: center.x,
                    y: center.y + radius,
                },
                stops: stops.clone(),
                style: None,
            },
            Fill::Image { asset, fit } => Self::Image {
                asset: asset.clone(),
                fit: *fit,
                crop: None,
                link: None,
                poster: None,
            },
        }
    }

    /// The plain fill that draws the same thing, for paints one can express.
    pub fn plain(&self) -> Option<Fill> {
        match self {
            Self::Solid { color } => Some(Fill::Solid {
                color: color.clone(),
            }),
            Self::Image {
                asset,
                fit,
                crop: None,
                link: None,
                poster: None,
            } => Some(Fill::Image {
                asset: asset.clone(),
                fit: *fit,
            }),
            _ => None,
        }
    }

    pub fn stops(&self) -> Option<&Vec<Stop>> {
        match self {
            Self::Gradient { stops, .. } => Some(stops),
            _ => None,
        }
    }

    pub fn stops_mut(&mut self) -> Option<&mut Vec<Stop>> {
        match self {
            Self::Gradient { stops, .. } => Some(stops),
            _ => None,
        }
    }

    /// What a gradient has beyond its line and stops, if that changes anything.
    pub fn gradient_style(&self) -> Option<&GradientStyle> {
        match self {
            Self::Gradient { style, .. } => style.as_ref().filter(|style| !style.is_plain()),
            _ => None,
        }
    }

    fn normalize_colors(&mut self) {
        match self {
            Self::Solid { color } => normalize(color),
            Self::Gradient { stops, .. } => {
                stops.iter_mut().for_each(|stop| normalize(&mut stop.color));
            }
            Self::Mesh { mesh } => mesh
                .points
                .iter_mut()
                .for_each(|point| normalize(&mut point.color)),
            Self::Model { model } => model.normalize_colors(),
            Self::Image { .. } | Self::Shader { .. } => {}
        }
    }

    fn validate(&self) -> Result<(), String> {
        let fine = match self {
            Self::Solid { color } => is_color(color),
            Self::Gradient {
                shape,
                from,
                to,
                side,
                stops,
                style,
            } => {
                if let Some(style) = style {
                    style.validate(*shape, stops.len())?;
                }
                [from, to, side].into_iter().all(near)
                    && (2..=1024).contains(&stops.len())
                    && stops
                        .iter()
                        .all(|stop| is_color(&stop.color) && unit(stop.offset))
                    && stops
                        .windows(2)
                        .all(|pair| pair[0].offset <= pair[1].offset)
            }
            Self::Mesh { mesh } => return mesh.validate(),
            Self::Shader { shader } => return shader.validate(),
            Self::Model { model } => return model.validate(),
            Self::Image { crop, link, .. } => {
                if let Some(link) = link {
                    link.validate()?;
                }
                crop.is_none_or(ImageCrop::valid)
            }
        };
        if fine {
            Ok(())
        } else {
            Err("invalid paint".into())
        }
    }
}

/// Ends of a gradient line whose first and last stops touch opposite corners of the box, and the
/// point beside its start.
pub fn linear_handles(angle: f32, width: f32, height: f32) -> [Point; 3] {
    let (width, height) = (width.max(1e-3), height.max(1e-3));
    let (sin, cos) = angle.to_radians().sin_cos();
    let half = ((width * cos).abs() + (height * sin).abs()) / 2.;
    let at = |x: f32, y: f32| Point {
        x: x / width + 0.5,
        y: y / height + 0.5,
    };
    let (x, y) = (cos * half, sin * half);
    [at(-x, -y), at(x, y), at(-x - y * 2., -y + x * 2.)]
}

impl Mesh {
    fn validate(&self) -> Result<(), String> {
        let sides = 1..=MAX_MESH_SIDE;
        if !sides.contains(&self.columns) || !sides.contains(&self.rows) {
            return Err(format!(
                "a mesh needs 1 to {MAX_MESH_SIDE} columns and rows"
            ));
        }
        let count = (self.columns + 1) * (self.rows + 1);
        if self.points.len() != count as usize {
            return Err(format!("this mesh needs {count} points"));
        }
        let fine = self.points.iter().all(|point| {
            let handles = [point.left, point.right, point.up, point.down];
            is_color(&point.color) && near(&point.position) && handles.iter().flatten().all(near)
        });
        if fine {
            Ok(())
        } else {
            Err("invalid mesh color or coordinate".into())
        }
    }
}

impl Link {
    pub fn validate(&self) -> Result<(), String> {
        let (text, fine) = match self {
            Self::File { path } => (path, is_relative(path)),
            Self::Web { url } => (
                url,
                ["https://", "http://"].iter().any(|scheme| {
                    url.get(..scheme.len())
                        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
                        && url.len() > scheme.len()
                }),
            ),
        };
        if fine && text.len() <= 4096 && !text.contains(char::is_control) {
            Ok(())
        } else {
            Err("an image link must be a relative path or an http address".into())
        }
    }
}

/// Neither rooted nor on another drive or server, so a design cannot name one.
fn is_relative(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('/') && !path.contains(['\\', ':'])
}

fn is_color(value: &str) -> bool {
    value.starts_with('#')
        && matches!(value.len(), 7 | 9)
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn unit(value: f32) -> bool {
    (0.0..=1.0).contains(&value)
}

fn size(value: f32) -> bool {
    (0.0..=10_000_000.0).contains(&value)
}

fn offset(value: f32) -> bool {
    size(value.abs())
}

/// Within a sensible distance of the box, in fractions of it.
fn near(point: &Point) -> bool {
    point.x.abs() <= 10_000. && point.y.abs() <= 10_000.
}

impl Mix {
    fn validate(&self) -> Result<(), String> {
        if unit(self.opacity) {
            Ok(())
        } else {
            Err("a paint's opacity must be from 0 to 1".into())
        }
    }
}

fn paints(paints: &[Paint]) -> Result<(), String> {
    if paints.len() > MAX_PAINTS {
        return Err(format!("a layer can have {MAX_PAINTS} paints in a stack"));
    }
    paints.iter().try_for_each(|paint| {
        paint.mix().validate()?;
        paint.pattern.as_ref().map_or(Ok(()), Pattern::validate)?;
        paint.source.validate()
    })
}

impl StrokeStyle {
    fn validate(&self) -> Result<(), String> {
        self.base.validate()?;
        paints(&self.paints)?;
        self.validate_art()?;
        let fine = self.sides.is_none_or(|sides| sides.into_iter().all(size))
            && (1.0..=1000.0).contains(&self.miter)
            && self.dashes.len() <= 32
            && self.dashes.iter().copied().all(size)
            && offset(self.dash_offset);
        if fine {
            Ok(())
        } else {
            Err("invalid stroke style".into())
        }
    }
}

impl EffectKind {
    fn validate(&self) -> Result<(), String> {
        let fine = match self {
            Self::DropShadow(shadow) | Self::InnerShadow(shadow) => {
                is_color(&shadow.color)
                    && offset(shadow.x)
                    && offset(shadow.y)
                    && offset(shadow.spread)
                    && size(shadow.blur)
                    && unit(shadow.opacity)
            }
            Self::LayerBlur(blur) | Self::BackdropBlur(blur) => blur.is_valid(),
            Self::Shader(shader) => return shader.validate(),
            Self::Glass(glass) => {
                is_color(&glass.tint)
                    && size(glass.depth)
                    && size(glass.frost)
                    && unit(glass.refraction)
                    && unit(glass.light)
                    && offset(glass.angle)
                    && unit(glass.color_split)
                    && unit(glass.light_spread)
            }
        };
        if fine {
            Ok(())
        } else {
            Err("invalid effect".into())
        }
    }
}

impl Appearance {
    /// Checks everything except that images exist. See `images`.
    pub fn validate(&self) -> Result<(), String> {
        self.fill.validate()?;
        self.shadow.validate()?;
        paints(&self.fills)?;
        self.stroke.validate()?;
        self.validate_texture()?;
        self.validate_finish()?;
        self.validate_headroom()?;
        if let Some(blur) = &self.motion_blur {
            blur.validate()?;
        }
        if self.effects.len() > MAX_EFFECTS {
            return Err(format!("a layer can have {MAX_EFFECTS} effects"));
        }
        for glow in self.outer_glow.iter().chain(&self.inner_glow) {
            glow.validate()?;
        }
        self.bevel.as_ref().map_or(Ok(()), Bevel::validate)?;
        self.soft_edge.as_ref().map_or(Ok(()), SoftEdge::validate)?;
        self.effects
            .iter()
            .try_for_each(|effect| effect.kind.validate())
    }

    /// Whether a glow, bevel or soft edge shows.
    pub fn has_edges(&self) -> bool {
        self.has_edges_with(self.bevel.as_ref())
    }

    pub fn has_edges_with(&self, bevel: Option<&Bevel>) -> bool {
        let mut glows = self.outer_glow.iter().chain(&self.inner_glow);
        glows.any(Glow::shows)
            || bevel.is_some_and(Bevel::shows)
            || self.soft_edge.as_ref().is_some_and(SoftEdge::shows)
    }

    fn all_paints(&self) -> impl Iterator<Item = &Paint> {
        self.fills.iter().chain(&self.stroke.paints)
    }

    pub fn images(&self) -> impl Iterator<Item = &str> {
        let paints = self.all_paints().filter_map(|paint| match &paint.source {
            Source::Image { asset, .. } => Some(asset.as_str()),
            Source::Model { model } => Some(model.asset.as_str()),
            _ => None,
        });
        paints.chain(self.stills())
    }

    pub fn models(&self) -> impl Iterator<Item = &ModelView> {
        self.all_paints().filter_map(|paint| match &paint.source {
            Source::Model { model } => Some(model),
            _ => None,
        })
    }

    /// Images that have to be pictures, because nothing plays a video in their place.
    pub(crate) fn stills(&self) -> impl Iterator<Item = &str> {
        let posters = self.all_paints().filter_map(|paint| match &paint.source {
            Source::Image { poster, .. } => poster.as_deref(),
            _ => None,
        });
        let fills = self.all_paints().filter_map(|paint| match &paint.source {
            Source::Shader { shader } => Some(shader),
            _ => None,
        });
        let effects = self.effects.iter().filter_map(|effect| match &effect.kind {
            EffectKind::Shader(shader) => Some(shader),
            _ => None,
        });
        posters.chain(fills.chain(effects).flat_map(Shader::assets))
    }

    pub fn normalize_colors(&mut self) {
        self.normalize_texture();
        for paint in self.fills.iter_mut().chain(&mut self.stroke.paints) {
            paint.source.normalize_colors();
        }
        for glow in self.outer_glow.iter_mut().chain(&mut self.inner_glow) {
            glow.normalize_colors();
        }
        self.bevel.iter_mut().for_each(Bevel::normalize_colors);
        for effect in &mut self.effects {
            match &mut effect.kind {
                EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => {
                    normalize(&mut shadow.color);
                }
                EffectKind::Glass(glass) => normalize(&mut glass.tint),
                EffectKind::LayerBlur(_) | EffectKind::BackdropBlur(_) | EffectKind::Shader(_) => {}
            }
        }
    }
}

impl Appearance {
    /// Multiplies every length. Points in the box, ratios and colors stay.
    pub fn scale(&mut self, by: f32) {
        self.scale_texture(by);
        self.scale_patterns(by);
        self.scale_finish(by);
        let stroke = &mut self.stroke;
        let lengths = stroke
            .sides
            .iter_mut()
            .flatten()
            .chain(&mut stroke.dashes)
            .chain([&mut stroke.dash_offset]);
        for length in lengths {
            *length *= by;
        }
        self.stroke.scale_art(by);
        if let Some(blur) = &mut self.motion_blur {
            blur.length *= by;
        }
        for glow in self.outer_glow.iter_mut().chain(&mut self.inner_glow) {
            glow.scale(by);
        }
        self.bevel.iter_mut().for_each(|bevel| bevel.scale(by));
        self.soft_edge.iter_mut().for_each(|edge| edge.scale(by));
        for effect in &mut self.effects {
            match &mut effect.kind {
                EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => {
                    for length in [
                        &mut shadow.x,
                        &mut shadow.y,
                        &mut shadow.blur,
                        &mut shadow.spread,
                    ] {
                        *length *= by;
                    }
                }
                EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur) => blur.scale(by),
                EffectKind::Shader(_) => {}
                EffectKind::Glass(glass) => {
                    glass.depth *= by;
                    glass.frost *= by;
                }
            }
        }
    }
}

impl Node {
    /// How far a visible stroke covers the layer inside each edge, and reaches past it outside.
    pub fn stroke_extents(&self) -> [[f32; 4]; 2] {
        self.stroke_style().map_or([[0.; 4]; 2], |stroke| {
            let (factor, stray) = (stroke.art.widest(), stroke.art.stray(stroke.widest()));
            [stroke.inset(), stroke.outset()].map(|sides| sides.map(|side| side * factor + stray))
        })
    }
}
