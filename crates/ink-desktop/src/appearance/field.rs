//! Number, color and text fields for paints and effects. They type, scrub and conflict the same way
//! as the inspector's own fields, but are addressed by what they edit, since stacks vary in length.

use std::{cell::RefCell, collections::HashMap};

use ink_model::{Command, EffectKind, GradientShape, Node, Paint, Point, Source, parse_color};
use rune::{Drag, El, Key, Phase, TextEdit, row, text, text_input};

use super::{
    crop,
    edges::{self, Edge, EdgeDial},
    light, model,
    motion, send, shader_links,
    shaders::Target,
    stack::{Spot, Stack, edit_effects, edit_look, edit_paint, has_base, paint, size},
    stroke_shape,
    patterns,
    texture::{self, Knob},
};
use crate::{
    design::tokens::{self, Subject},
    inspector,
    overlay::number,
    settings::{self, t, tf},
    state::{Draft, Ink, Shown},
    theme::{ink, kit},
    widgets::{CONTROL, control_inset, is_tight},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Solid,
    Stop(usize),
    Vertex(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dial {
    X,
    Y,
    Blur,
    Spread,
    Color,
    Opacity,
    Depth,
    Refraction,
    Light,
    Angle,
    /// The radius a progressive blur starts with, and the part of the layer it changes over.
    Start,
    From,
    To,
    ColorSplit,
    LightSpread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Color(Spot, Part),
    ShaderColor(Target, usize),
    /// A shader setting other than a color.
    Setting(Target, usize, shader_links::Setting),
    /// The color of the words chosen in a text.
    Words,
    Opacity(Spot),
    Offset(Spot, usize),
    Angle(Spot),
    CropScale(Spot),
    Model(Spot, model::Knob),
    StrokeWidth,
    /// Top, right, bottom, left.
    Side(usize),
    Dashes,
    DashOffset,
    Miter,
    Effect(usize, Dial),
    MotionLength,
    MotionAngle,
    Texture(Knob),
    Pattern(Spot, patterns::Knob),
    Line(stroke_shape::Knob),
    Edge(Edge, EdgeDial),
    /// The document's light, whatever is selected.
    Light(light::Knob),
}

impl Field {
    pub fn is_color(self) -> bool {
        if let Self::Edge(_, knob) = self {
            return knob.is_color();
        }
        matches!(
            self,
            Self::ShaderColor(..)
                | Self::Words
                | Self::Color(..)
                | Self::Effect(_, Dial::Color)
                | Self::Texture(Knob::Color(_))
                | Self::Model(_, model::Knob::Color)
        )
    }

    fn is_numeric(self) -> bool {
        !self.is_color() && self != Self::Dashes
    }

    /// The type of variable that fits.
    pub fn variable_kind(self) -> ink_model::VariableKind {
        match self {
            Self::Setting(_, _, shader_links::Setting::Switch) => ink_model::VariableKind::Boolean,
            _ if self.is_color() => ink_model::VariableKind::Color,
            _ => ink_model::VariableKind::Number,
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::Setting(..) => 0.01,
            Self::StrokeWidth | Self::Side(_) => 0.5,
            _ => 1.,
        }
    }

    /// The property of a layer behind this field, for variables. `None` when a variable can't
    /// hold it.
    pub fn path(self, node: &Node) -> Option<String> {
        match self {
            Self::Color(spot, part) => part_path(node, spot, part),
            Self::ShaderColor(target, index) => shader_links::path(node, target, index, ""),
            Self::Setting(target, index, setting) => {
                shader_links::path(node, target, index, setting.suffix())
            }
            Self::StrokeWidth => Some("stroke.width".into()),
            Self::Side(index) => Some(format!("appearance.stroke.sides.{index}")),
            Self::Edge(edge, knob) => edges::path(node, edge, knob),
            Self::Line(knob) => stroke_shape::path(node, knob),
            Self::MotionLength | Self::MotionAngle => {
                node.appearance.motion_blur?;
                let part = if self == Self::MotionLength {
                    "length"
                } else {
                    "angle"
                };
                Some(format!("appearance.motion_blur.{part}"))
            }
            Self::Effect(index, dial) => {
                let effects = node.effect_list();
                let part = dial.part(&effects.get(index)?.kind)?;
                Some(node.effect_property(index, part))
            }
            _ => None,
        }
    }

    pub fn action(self) -> &'static str {
        match self {
            Self::Color(spot, _)
            | Self::Pattern(spot, _)
            | Self::Opacity(spot)
            | Self::Offset(spot, _)
            | Self::Model(spot, _)
            | Self::Angle(spot) => super::action(spot.stack),
            Self::CropScale(_) => "Crop image",
            Self::StrokeWidth | Self::Side(_) | Self::Dashes | Self::DashOffset | Self::Miter => {
                "Change stroke"
            }
            Self::Effect(..) => "Change effect",
            Self::MotionLength | Self::MotionAngle => "Change motion blur",
            Self::Edge(edge, _) => edge.action(),
            Self::Light(_) => "Change screen light",
            Self::ShaderColor(..) => "Change shader colour",
            Self::Setting(..) => "Change shader setting",
            Self::Words => "Change text colour",
            Self::Texture(_) => "Change texture",
            Self::Line(_) => "Change stroke",
        }
    }
}

impl Dial {
    pub const ALL: [Self; 15] = [
        Self::X,
        Self::Y,
        Self::Blur,
        Self::Spread,
        Self::Color,
        Self::Opacity,
        Self::Depth,
        Self::Refraction,
        Self::Light,
        Self::Angle,
        Self::Start,
        Self::From,
        Self::To,
        Self::ColorSplit,
        Self::LightSpread,
    ];

    /// The part of an effect a dial turns.
    pub fn part(self, kind: &EffectKind) -> Option<&'static str> {
        Some(match (kind, self) {
            (EffectKind::DropShadow(_) | EffectKind::InnerShadow(_), dial) => match dial {
                Self::X => "x",
                Self::Y => "y",
                Self::Blur => "blur",
                Self::Spread => "spread",
                Self::Color => "color",
                Self::Opacity => "opacity",
                _ => return None,
            },
            (EffectKind::LayerBlur(_) | EffectKind::BackdropBlur(_), Self::Blur) => "radius",
            (EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur), dial) => {
                blur.progressive?;
                match dial {
                    Self::Start => "progressive.start",
                    Self::Angle => "progressive.angle",
                    Self::From => "progressive.from",
                    Self::To => "progressive.to",
                    _ => return None,
                }
            }
            (EffectKind::Shader(_), Self::Opacity) => "opacity",
            (EffectKind::Glass(_), dial) => match dial {
                Self::Color => "tint",
                Self::Blur => "frost",
                Self::Depth => "depth",
                Self::Refraction => "refraction",
                Self::Light => "light",
                Self::Angle => "angle",
                Self::ColorSplit => "color_split",
                Self::LightSpread => "light_spread",
                _ => return None,
            },
            _ => return None,
        })
    }
}

fn part_path(node: &Node, spot: Spot, part: Part) -> Option<String> {
    let own = has_base(node, spot.stack);
    let inner = match part {
        Part::Solid => "color".to_owned(),
        Part::Stop(index) => format!("stops.{index}.color"),
        Part::Vertex(index) => format!("mesh.points.{index}.color"),
    };
    let more = match spot.stack {
        Stack::Fill => "fills",
        Stack::Stroke => "stroke.paints",
    };
    Some(match (own, spot.index, spot.stack, part) {
        (true, 0, Stack::Stroke, _) => "stroke.color".into(),
        (true, 0, Stack::Fill, Part::Solid) => "fill".into(),
        (true, 0, Stack::Fill, Part::Stop(_)) => format!("fill.{inner}"),
        (true, 0, ..) => return None,
        (own, index, ..) => {
            let at = index.checked_sub(usize::from(own))?;
            format!("appearance.{more}.{at}.source.{inner}")
        }
    })
}

/// Every property of one paint that can follow a variable.
pub fn paint_paths(node: &Node, spot: Spot, source: &Source) -> Vec<String> {
    let parts: Vec<Part> = match source {
        Source::Solid { .. } => vec![Part::Solid],
        Source::Gradient { stops, .. } => (0..stops.len()).map(Part::Stop).collect(),
        Source::Mesh { mesh } => (0..mesh.points.len()).map(Part::Vertex).collect(),
        Source::Shader { .. } => return shader_links::paint_paths(node, spot, source),
        Source::Image { .. } | Source::Model { .. } => vec![],
    };
    let path = |part| part_path(node, spot, part).unwrap_or_default();
    parts.into_iter().map(path).collect()
}

/// Reads a color typed with or without its `#`.
pub fn color_code(text: &str) -> Option<String> {
    let text = text.trim();
    parse_color(text).or_else(|| parse_color(&format!("#{text}")))
}

pub fn part_color(source: &Source, part: Part) -> Option<&String> {
    match (source, part) {
        (Source::Solid { color }, Part::Solid) => Some(color),
        (Source::Gradient { stops, .. }, Part::Stop(index)) => {
            stops.get(index).map(|stop| &stop.color)
        }
        (Source::Mesh { mesh }, Part::Vertex(index)) => {
            mesh.points.get(index).map(|point| &point.color)
        }
        _ => None,
    }
}

fn part_color_mut(source: &mut Source, part: Part) -> Option<&mut String> {
    match (source, part) {
        (Source::Solid { color }, Part::Solid) => Some(color),
        (Source::Gradient { stops, .. }, Part::Stop(index)) => {
            stops.get_mut(index).map(|stop| &mut stop.color)
        }
        (Source::Mesh { mesh }, Part::Vertex(index)) => {
            mesh.points.get_mut(index).map(|point| &mut point.color)
        }
        _ => None,
    }
}

/// The direction of a gradient on screen, in degrees clockwise from the right.
fn angle(source: &Source, [width, height]: [f32; 2]) -> Option<f32> {
    match source {
        Source::Gradient { from, to, .. } => {
            let turn = ((to.y - from.y) * height).atan2((to.x - from.x) * width);
            Some(turn.to_degrees().rem_euclid(360.))
        }
        _ => None,
    }
}

/// Turns a gradient's handles: a linear one about its middle, any other about its centre.
pub fn turn(source: &mut Source, [width, height]: [f32; 2], degrees: f32) {
    let Source::Gradient {
        shape,
        from,
        to,
        side,
        ..
    } = source
    else {
        return;
    };
    let (width, height) = (width.max(1e-3), height.max(1e-3));
    let pivot = if *shape == GradientShape::Linear {
        Point {
            x: (from.x + to.x) / 2.,
            y: (from.y + to.y) / 2.,
        }
    } else {
        *from
    };
    let (sin, cos) = degrees.to_radians().sin_cos();
    for point in [from, to, side] {
        let (x, y) = ((point.x - pivot.x) * width, (point.y - pivot.y) * height);
        *point = Point {
            x: pivot.x + (x * cos - y * sin) / width,
            y: pivot.y + (x * sin + y * cos) / height,
        };
    }
}

// Reading

fn dial(kind: &EffectKind, dial: Dial) -> Option<String> {
    let value = match (kind, dial) {
        (EffectKind::DropShadow(e) | EffectKind::InnerShadow(e), dial) => match dial {
            Dial::X => e.x,
            Dial::Y => e.y,
            Dial::Blur => e.blur,
            Dial::Spread => e.spread,
            Dial::Opacity => e.opacity * 100.,
            Dial::Color => return Some(e.color.clone()),
            _ => return None,
        },
        (EffectKind::LayerBlur(e) | EffectKind::BackdropBlur(e), Dial::Blur) => e.radius,
        (EffectKind::LayerBlur(e) | EffectKind::BackdropBlur(e), dial) => {
            let ramp = e.progressive?;
            match dial {
                Dial::Start => ramp.start,
                Dial::Angle => ramp.angle,
                Dial::From => ramp.from * 100.,
                Dial::To => ramp.to * 100.,
                _ => return None,
            }
        }
        (EffectKind::Shader(shader), Dial::Opacity) => shader.opacity * 100.,
        (EffectKind::Glass(e), dial) => match dial {
            Dial::Blur => e.frost,
            Dial::Depth => e.depth,
            Dial::Refraction => e.refraction * 100.,
            Dial::Light => e.light * 100.,
            Dial::Angle => e.angle,
            Dial::ColorSplit => e.color_split * 100.,
            Dial::LightSpread => e.light_spread * 100.,
            Dial::Color => return Some(e.tint.clone()),
            _ => return None,
        },
        _ => return None,
    };
    Some(number(value))
}

fn read(shown: &Shown, id: &str, field: Field) -> Option<String> {
    let node = shown.node(id)?;
    let stroke = &node.appearance.stroke;
    Some(match field {
        // `shared` reads these, because no single layer has them.
        Field::Words | Field::Light(_) => return None,
        Field::Texture(knob) => texture::read(node, knob)?,
        Field::Pattern(spot, knob) => patterns::read(shown, id, spot, knob)?,
        Field::Line(knob) => stroke_shape::read(node, knob)?,
        Field::Setting(target, index, setting) => {
            let Source::Shader { shader } = target.source(shown, id)? else {
                return None;
            };
            number(shader_links::read(&shader, index, setting)?)
        }
        Field::ShaderColor(target, index) => {
            let Source::Shader { shader } = target.source(shown, id)? else {
                return None;
            };
            let ink_model::ShaderValue::Color(color) =
                shader.controls().into_iter().nth(index)?.value
            else {
                return None;
            };
            color
        }
        Field::Color(spot, part) => part_color(&paint(shown, id, spot)?.source, part)?.clone(),
        Field::Opacity(spot) => number(paint(shown, id, spot)?.opacity * 100.),
        Field::Offset(spot, index) => {
            number(paint(shown, id, spot)?.source.stops()?.get(index)?.offset * 100.)
        }
        Field::Angle(spot) => number(angle(&paint(shown, id, spot)?.source, size(shown, id))?),
        Field::Model(spot, knob) => model::read(shown, id, spot, knob)?,
        Field::CropScale(spot) => {
            let source = paint(shown, id, spot)?.source;
            number(crop::scale(shown, &source, size(shown, id))? * 100.)
        }
        Field::StrokeWidth => number(node.stroke.as_ref()?.width),
        Field::Side(index) => number(stroke.sides?[index]),
        Field::Dashes => {
            let parts: Vec<_> = stroke.dashes.iter().map(|part| number(*part)).collect();
            parts.join(" ")
        }
        Field::DashOffset => number(stroke.dash_offset),
        Field::Miter => number(stroke.miter),
        Field::Effect(index, which) => dial(&node.effect_list().get(index)?.kind, which)?,
        Field::Edge(edge, knob) => edges::read(&node.appearance, edge, knob)?,
        Field::MotionLength => number(node.appearance.motion_blur?.length),
        Field::MotionAngle => number(node.appearance.motion_blur?.angle),
    })
}

/// What every selected layer shares, or nothing when they differ.
pub fn shared(s: &Ink, field: Field) -> Option<String> {
    if field == Field::Words {
        return crate::typography::words_color(s);
    }
    if let Field::Light(knob) = field {
        return light::read(s, knob);
    }
    let mut values = s.selection.iter().map(|id| read(s.shown(), id, field));
    let first = values.next()??;
    values
        .all(|value| value.as_ref() == Some(&first))
        .then_some(first)
}

// Writing

fn set_dial(kind: &mut EffectKind, which: Dial, value: f32) -> bool {
    let (positive, share) = (value.max(0.), (value / 100.).clamp(0., 1.));
    match (kind, which) {
        (EffectKind::DropShadow(e) | EffectKind::InnerShadow(e), which) => match which {
            Dial::X => e.x = value,
            Dial::Y => e.y = value,
            Dial::Blur => e.blur = positive,
            Dial::Spread => e.spread = value,
            Dial::Opacity => e.opacity = share,
            _ => return false,
        },
        (EffectKind::LayerBlur(e) | EffectKind::BackdropBlur(e), Dial::Blur) => {
            e.radius = positive;
        }
        (EffectKind::LayerBlur(e) | EffectKind::BackdropBlur(e), which) => {
            let Some(ramp) = &mut e.progressive else {
                return false;
            };
            match which {
                Dial::Start => ramp.start = positive,
                Dial::Angle => ramp.angle = value.rem_euclid(360.),
                Dial::From => ramp.from = share.min(ramp.to),
                Dial::To => ramp.to = share.max(ramp.from),
                _ => return false,
            }
        }
        (EffectKind::Shader(shader), Dial::Opacity) => shader.opacity = share,
        (EffectKind::Glass(e), which) => match which {
            Dial::Blur => e.frost = positive,
            Dial::Depth => e.depth = positive,
            Dial::Refraction => e.refraction = share,
            Dial::Light => e.light = share,
            Dial::ColorSplit => e.color_split = share,
            Dial::LightSpread => e.light_spread = share,
            Dial::Angle => e.angle = value.rem_euclid(360.),
            _ => return false,
        },
        _ => return false,
    }
    true
}

fn set_effect_color(kind: &mut EffectKind, color: &str) -> bool {
    match kind {
        EffectKind::DropShadow(e) | EffectKind::InnerShadow(e) => e.color = color.into(),
        EffectKind::Glass(e) => e.tint = color.into(),
        EffectKind::LayerBlur(_) | EffectKind::BackdropBlur(_) | EffectKind::Shader(_) => {
            return false;
        }
    }
    true
}

pub fn write_color(s: &Ink, ids: &[String], field: Field, color: &str) -> Vec<Command> {
    match field {
        Field::Words => crate::typography::write_words_color(s, color),
        Field::Edge(edge, knob) => edges::write_color(s, ids, edge, knob, color),
        Field::Texture(knob) => texture::write_color(s, ids, knob, color),
        Field::Model(spot, _) => model::write_color(s, ids, spot, color),
        Field::ShaderColor(target, index) => target.edit(s, ids, |shader| {
            let Some(control) = shader.controls().into_iter().nth(index) else {
                return false;
            };
            matches!(control.value, ink_model::ShaderValue::Color(_))
                && shader.set_uniform(&control.name, serde_json::json!(color))
        }),
        Field::Color(spot, part) => edit_paint(s, ids, spot, |paint, _| {
            part_color_mut(&mut paint.source, part).is_some_and(|own| {
                *own = color.into();
                true
            })
        }),
        Field::Effect(index, Dial::Color) => edit_effects(s, ids, |effects| {
            effects
                .get_mut(index)
                .is_some_and(|effect| set_effect_color(&mut effect.kind, color))
        }),
        _ => vec![],
    }
}

fn write_number(s: &Ink, ids: &[String], field: Field, value: f32) -> Vec<Command> {
    let positive = value.max(0.);
    let share = (value / 100.).clamp(0., 1.);
    let stroke = |edit: &dyn Fn(&mut ink_model::StrokeStyle)| {
        edit_look(s, ids, |_, look| {
            edit(&mut look.stroke);
            Some(Default::default())
        })
    };
    match field {
        Field::Opacity(spot) => edit_paint(s, ids, spot, |paint, _| {
            paint.opacity = share;
            true
        }),
        Field::Offset(spot, index) => edit_paint(s, ids, spot, |paint, _| {
            paint
                .source
                .stops_mut()
                .is_some_and(|stops| super::paints::move_stop(stops, index, share))
        }),
        Field::Angle(spot) => edit_paint(s, ids, spot, |paint, size| {
            let Some(now) = angle(&paint.source, size) else {
                return false;
            };
            turn(&mut paint.source, size, value - now);
            true
        }),
        Field::Model(spot, knob) => model::write(s, ids, spot, knob, value),
        Field::CropScale(spot) => {
            let shown = s.committed();
            edit_paint(s, ids, spot, |paint, size| {
                crop::rescale(shown, &mut paint.source, size, value / 100.)
            })
        }
        Field::StrokeWidth => edit_look(s, ids, |node: &Node, look| {
            let mut stroke = node.stroke.clone()?;
            stroke.width = positive;
            look.stroke.sides = None;
            Some(crate::state::patch([("stroke", serde_json::json!(stroke))]))
        }),
        Field::Side(index) => edit_look(s, ids, |node, look| {
            let width = node.stroke.as_ref()?.width;
            look.stroke.sides.get_or_insert([width; 4])[index] = positive;
            Some(Default::default())
        }),
        Field::Texture(knob) => texture::write_number(s, ids, knob, value),
        Field::Pattern(spot, knob) => patterns::write(s, ids, spot, knob, value),
        Field::Line(knob) => stroke_shape::write(s, ids, knob, value),
        Field::Setting(target, index, setting) => target.edit(s, ids, |shader| {
            shader_links::write(shader, index, setting, value)
        }),
        Field::DashOffset => stroke(&|style| style.dash_offset = value),
        Field::Miter => stroke(&|style| style.miter = value.clamp(1., 1000.)),
        Field::Effect(index, which) => edit_effects(s, ids, |effects| {
            effects
                .get_mut(index)
                .is_some_and(|effect| set_dial(&mut effect.kind, which, value))
        }),
        Field::Edge(edge, knob) => edges::write(s, ids, edge, knob, value),
        Field::Light(knob) => light::write(s, knob, value),
        Field::MotionLength | Field::MotionAngle => motion::edit(s, ids, |blur| {
            let Some(blur) = blur else {
                return false;
            };
            if field == Field::MotionLength {
                blur.length = positive;
            } else {
                blur.angle = value.rem_euclid(360.);
            }
            true
        }),
        Field::ShaderColor(..) | Field::Words | Field::Color(..) | Field::Dashes => vec![],
    }
}

fn write(s: &Ink, ids: &[String], field: Field, typed: &str) -> Option<Vec<Command>> {
    if field.is_color() {
        return Some(write_color(s, ids, field, &color_code(typed)?));
    }
    if field == Field::Dashes {
        let parts = if typed.trim().is_empty() {
            vec![]
        } else {
            settings::expr::list(typed)?
        };
        if parts.len() > 32 || parts.iter().any(|part| *part < 0.) {
            return None;
        }
        return Some(edit_look(s, ids, |_, look| {
            look.stroke.dashes.clone_from(&parts);
            Some(Default::default())
        }));
    }
    Some(write_number(s, ids, field, settings::number(typed)?))
}

// Typing and dragging

/// Fields being typed in, and where each one started.
#[derive(Default)]
pub struct Typing {
    /// Filled in while a field is drawn, because a field has to keep one editor from before it gets
    /// focus. A new one would lose the selection a click makes.
    editors: RefCell<HashMap<Field, TextEdit>>,
    drafts: HashMap<Field, Draft>,
}

fn capture(s: &mut Ink, field: Field) {
    let draft = Draft {
        base: s.revision(),
        text: shared(s, field).unwrap_or_default(),
        ids: s.selection.clone(),
    };
    s.ext.appearance.typing.drafts.insert(field, draft);
}

/// Whether a field is being typed in for the layers selected now. One that keeps focus while the
/// selection changes starts over.
fn is_drafting(s: &Ink, field: Field) -> bool {
    let draft = s.ext.appearance.typing.drafts.get(&field);
    draft.is_some_and(|draft| draft.ids == s.selection)
}

/// Shows the current value in an editor until someone types in it.
fn sync(
    editors: &mut HashMap<Field, TextEdit>,
    field: Field,
    now: Option<String>,
) -> &mut TextEdit {
    let edit = editors.entry(field).or_insert_with(|| TextEdit::new(""));
    if let Some(now) = now.filter(|now| *now != edit.text) {
        edit.replace_text(now);
    }
    edit
}

/// The value to show, or nothing while the field is being typed in.
fn fresh(s: &Ink, field: Field) -> Option<String> {
    (!is_drafting(s, field)).then(|| shared(s, field).unwrap_or_default())
}

/// The editor behind a field.
fn editor(s: &mut Ink, field: Field) -> &mut TextEdit {
    let now = fresh(s, field);
    let typing = &mut s.ext.appearance.typing;
    if now.is_some() {
        typing.drafts.remove(&field);
    }
    sync(typing.editors.get_mut(), field, now)
}

fn begin(s: &mut Ink, field: Field) {
    s.finish_drafts();
    editor(s, field);
    capture(s, field);
}

/// Covers typing that arrives without a focus change before it, or after the selection changed.
fn typed(s: &mut Ink, field: Field) {
    if !is_drafting(s, field) {
        capture(s, field);
    }
}

/// Commits a field to the layers it was opened on. False when it lost to a newer edit.
fn commit(s: &mut Ink, field: Field) -> bool {
    let typing = &mut s.ext.appearance.typing;
    let Some(draft) = typing.drafts.remove(&field) else {
        return true;
    };
    let Some(edit) = typing.editors.get_mut().get(&field) else {
        return true;
    };
    let (text, focused) = (edit.text.clone(), edit.focused);
    let mut kept = true;
    if text != draft.text {
        if draft.ids.iter().any(|id| s.committed().node(id).is_none()) {
            s.fail(
                "A layer was deleted while you were editing it",
                tf("You typed: {0}", &[&text]),
            );
            kept = false;
        } else if let Some(commands) = write(s, &draft.ids, field, &text) {
            kept = s.apply_from(draft.base, field.action(), commands);
        }
    }
    editor(s, field);
    if focused {
        capture(s, field);
    }
    kept
}

/// Commits every field being typed in.
pub fn commit_drafts(s: &mut Ink) -> bool {
    let open: Vec<Field> = s.ext.appearance.typing.drafts.keys().copied().collect();
    open.into_iter()
        .fold(true, |kept, field| commit(s, field) && kept)
}

fn leave(s: &mut Ink, field: Field) {
    commit(s, field);
    s.ext.appearance.typing.drafts.remove(&field);
}

fn scrub(s: &mut Ink, field: Field, value: f32, done: bool) {
    let ids = inspector::grab(s).ids;
    let commands = write_number(s, &ids, field, value);
    send(s, field.action(), commands, done);
}

fn value(s: &Ink, field: Field) -> f32 {
    shared(s, field)
        .and_then(|text| text.parse().ok())
        .unwrap_or(0.)
}

pub fn build(s: &Ink, field: Field, label: &'static str, help: &'static str) -> El {
    let k = &*kit();
    let key = format!("{field:?}");
    let mut tag = row()
        .key(format!("scrub/{key}"))
        .h_full()
        .pl(control_inset())
        .pr(6.)
        .items_center()
        .child(text(t(label)).font(k.ty.ui).color(k.c.text_muted));
    let short = matches!(
        field,
        Field::Offset(..)
            | Field::Setting(..)
            | Field::CropScale(_)
            | Field::Effect(_, Dial::Opacity)
            | Field::Edge(_, EdgeDial::Opacity)
    );
    if !is_tight() && !short {
        tag = tag.min_w(40.);
    }
    if field.is_numeric() {
        tag = tag
            .cursor(rune::Cursor::ResizeEw)
            .on_drag(move |s: &mut Ink, d: &mut Drag, tx| match d.phase {
                Phase::Down => {
                    s.finish_drafts();
                    s.cancel_preview();
                    inspector::grab(s);
                    d.data = value(s, field);
                }
                Phase::Up if d.cancelled() => s.cancel_preview(),
                phase => {
                    let step = if tx.mods().shift { 10. } else { 1. } * field.step();
                    let next = d.data + (d.dx / 2.).round() * step;
                    if phase == Phase::Up && next == d.data {
                        s.cancel_preview();
                    } else {
                        scrub(s, field, next, phase == Phase::Up);
                    }
                }
            });
    }
    let mut editors = s.ext.appearance.typing.editors.borrow_mut();
    let edit = &*sync(&mut editors, field, fresh(s, field));
    let id = format!("field/{key}");
    let input = text_input(edit, k.ty.mono)
        .key(id)
        .single_line()
        .grow(1.)
        .min_w(0.)
        .pl(if field.is_color() {
            3.
        } else if !label.is_empty() {
            0.
        } else if matches!(field, Field::Opacity(_)) && !super::paints::is_narrow() {
            7.
        } else {
            control_inset()
        })
        .pr(4.)
        .color(k.c.text_base)
        .placeholder(
            t(if field == Field::Dashes && shared(s, field).is_some() {
                "Solid"
            } else {
                "Mixed"
            }),
            k.c.text_faint,
        )
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(true)
        .label(t(help))
        .on_edit(move |s: &mut Ink| editor(s, field))
        .on_input_change(move |s: &mut Ink, _| typed(s, field))
        .on_submit(move |s: &mut Ink, tx| {
            commit(s, field);
            tx.blur();
        })
        .on_focus_change(move |s: &mut Ink, focused, tx| {
            if focused {
                begin(s, field);
                crate::widgets::select_on_entry(s, tx, move |s| {
                    s.ext.appearance.typing.editors.get_mut().get_mut(&field)
                });
            } else {
                leave(s, field);
            }
        })
        .on_input_key(move |s: &mut Ink, e, tx| match e.key {
            Key::Escape => {
                s.cancel_preview();
                s.ext.appearance.typing.drafts.remove(&field);
                editor(s, field);
                tx.blur();
                true
            }
            Key::Up | Key::Down if field.is_numeric() => {
                let sign = if e.key == Key::Up { 1. } else { -1. };
                let step = if e.mods.shift { 10. } else { 1. } * field.step();
                commit(s, field);
                let next = value(s, field) + sign * step;
                s.ext.appearance.typing.drafts.remove(&field);
                scrub(s, field, next, true);
                editor(s, field);
                capture(s, field);
                true
            }
            _ => false,
        });
    row()
        .key(format!("box/{key}"))
        .h(CONTROL)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .hover(ink().context.field_hover)
        .focus_within_ring(1., 0., k.c.border_focus)
        .help(t(help))
        .children((!label.is_empty()).then_some(tag))
        .child(input)
}

/// `build` for a number that can follow a variable.
pub fn linked(
    s: &Ink,
    layer: &mut Vec<El>,
    field: Field,
    label: &'static str,
    help: &'static str,
) -> El {
    tokens::control(s, layer, Subject::Look(field), label, |_, link| {
        build(s, field, label, help).child(link)
    })
}

/// Whether a paint of the first selected layer is of the kind a control needs.
pub fn first_paint(s: &Ink, spot: Spot) -> Option<Paint> {
    paint(s.shown(), s.selection.first()?, spot)
}

pub fn first_stack(s: &Ink, stack: Stack) -> Vec<Paint> {
    let Some(id) = s.selection.first() else {
        return vec![];
    };
    let shown = s.shown();
    shown.node(id).map_or(vec![], |node| {
        super::stack::paints(node, size(shown, id), stack)
    })
}
