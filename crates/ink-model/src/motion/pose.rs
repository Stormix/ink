//! Puts the values of a moment into a layer.

use super::*;

/// The place in a layer that a property names.
enum Slot<'a> {
    Number(&'a mut f32),
    Color(&'a mut String),
    Fill(&'a mut Option<Fill>),
    Path(&'a mut PathData),
    Setting(&'a mut Shader, &'a str, Option<usize>),
}

/// The layer with its box after layout, and what no field of it holds.
struct Stage<'a> {
    node: &'a mut Node,
    local: &'a mut Rect,
    shown: &'a mut Shown,
}

/// What the animations of a layer make of one property.
struct Pose<'a> {
    property: &'a Animated,
    instead: Option<KeyValue>,
    more: f32,
}

impl Node {
    /// Shows its animations at the moments that `clock` gives them by name, in milliseconds since
    /// each began. One without a moment does nothing. Returns what else it shows with, or `None`
    /// when nothing plays.
    pub fn animate(
        &mut self,
        local: &mut Rect,
        clock: &dyn Fn(&str) -> Option<f64>,
    ) -> Option<Shown> {
        if self.design.motion.is_empty() {
            return None;
        }
        let motion = std::mem::take(&mut self.design.motion);
        let mut poses: Vec<Pose> = Vec::new();
        let mut strays = Vec::new();
        for (name, animation) in &motion {
            let Some((animation, ms)) = animation.known().zip(clock(name)) else {
                continue;
            };
            let place = animation.place(ms);
            for track in &animation.tracks {
                let Some(value) = track.value(place, animation.ms) else {
                    continue;
                };
                if track.property.is_along() {
                    let route = animation.path.as_ref().zip(value.number());
                    strays.extend(route.and_then(|(route, share)| route.at(share)));
                    continue;
                }
                let known = poses.iter().position(|p| p.property == &track.property);
                let index = known.unwrap_or_else(|| {
                    poses.push(Pose {
                        property: &track.property,
                        instead: None,
                        more: 0.,
                    });
                    poses.len() - 1
                });
                if track.relative {
                    poses[index].more += value.number().unwrap_or_default();
                } else {
                    poses[index].instead = Some(value);
                }
            }
        }
        let mut shown = Shown::default();
        let moves = !poses.is_empty() || !strays.is_empty();
        for pose in poses {
            let is_path = pose.property.kind() == AnimatedKind::Path;
            let mut stage = Stage {
                node: &mut *self,
                local: &mut *local,
                shown: &mut shown,
            };
            shown.reshaped |= pose.apply(&mut stage).is_some() && is_path;
        }
        for stray in strays {
            local.x += stray.x;
            local.y += stray.y;
            self.rotation += stray.turn;
        }
        if moves {
            self.appearance.keep_order();
            if let Some(Fill::Linear { stops, .. } | Fill::Radial { stops, .. }) = &mut self.fill {
                in_order(stops);
            }
        }
        self.design.motion = motion;
        moves.then_some(shown)
    }

    /// The value a property has at rest, for a layer with this box after layout. A part the layer
    /// lacks, such as a glow, has no strength. `None` when the layer has nothing it could name.
    pub fn animated_value(&self, mut local: Rect, property: &Animated) -> Option<KeyValue> {
        let mut node = self.clone();
        let mut stage = Stage {
            node: &mut node,
            local: &mut local,
            shown: &mut Shown::default(),
        };
        stage.slot(&property.parts())?.get()
    }
}

impl Pose<'_> {
    fn apply(self, stage: &mut Stage) -> Option<()> {
        let mut slot = stage.slot(&self.property.parts())?;
        let value = self.instead.or_else(|| slot.get())?;
        slot.set(match value {
            KeyValue::Number(number) => {
                let number = self.property.clamp(number + self.more);
                KeyValue::Number(number.is_finite().then_some(number)?)
            }
            color => color,
        });
        Some(())
    }
}

impl Slot<'_> {
    fn get(&self) -> Option<KeyValue> {
        Some(match self {
            Self::Number(number) => KeyValue::Number(**number),
            Self::Color(color) => KeyValue::Color((*color).clone()),
            Self::Fill(Some(Fill::Solid { color })) => KeyValue::Color(color.clone()),
            Self::Fill(_) => return None,
            Self::Path(path) => KeyValue::Path(Outline::new(path)),
            Self::Setting(shader, name, axis) => match (setting(shader, name)?, axis) {
                (ShaderValue::Number { value, .. }, None) => KeyValue::Number(value),
                (ShaderValue::Color(color), None) => KeyValue::Color(parse_color(&color)?),
                (ShaderValue::Point(point), Some(axis)) => KeyValue::Number(point[*axis]),
                _ => return None,
            },
        })
    }

    /// Leaves the layer as it is when the value is of another type.
    fn set(&mut self, value: KeyValue) {
        match (self, value) {
            (Self::Number(slot), KeyValue::Number(number)) => **slot = number,
            (Self::Color(slot), KeyValue::Color(color)) => **slot = color,
            (Self::Fill(slot), KeyValue::Color(color)) => **slot = Some(Fill::Solid { color }),
            (Self::Path(slot), KeyValue::Path(outline)) => **slot = outline.path().clone(),
            (Self::Setting(shader, name, axis), value) => {
                let value = match (setting(shader, name), axis, value) {
                    (Some(ShaderValue::Number { .. }), None, KeyValue::Number(number)) => {
                        serde_json::json!(number)
                    }
                    (Some(ShaderValue::Color(_)), None, KeyValue::Color(color)) => {
                        serde_json::json!(color)
                    }
                    (Some(ShaderValue::Point(mut at)), Some(axis), KeyValue::Number(number)) => {
                        at[*axis] = number;
                        serde_json::json!(at)
                    }
                    _ => return,
                };
                shader.set_uniform(name, value);
            }
            _ => {}
        }
    }
}

fn setting(shader: &Shader, name: &str) -> Option<ShaderValue> {
    let controls = shader.controls().into_iter();
    let mut named = controls.filter(|control| control.name == name);
    Some(named.next()?.value)
}

fn index(part: &str) -> Option<usize> {
    part.parse().ok()
}

fn axis<'a>(point: &'a mut Point, axis: &str) -> Option<&'a mut f32> {
    match axis {
        "x" => Some(&mut point.x),
        "y" => Some(&mut point.y),
        _ => None,
    }
}

impl Stage<'_> {
    fn slot<'a>(&'a mut self, parts: &[&'a str]) -> Option<Slot<'a>> {
        let node = &mut *self.node;
        // Other layers take their size from what is in them.
        let has_size = matches!(
            node.kind,
            Kind::Frame | Kind::Rectangle | Kind::Ellipse | Kind::Path
        );
        Some(Slot::Number(match parts {
            ["x"] => &mut self.local.x,
            ["y"] => &mut self.local.y,
            ["width"] if has_size => &mut self.local.width,
            ["height"] if has_size => &mut self.local.height,
            ["scale"] => &mut self.shown.scale,
            ["along"] => &mut self.shown.along,
            ["tilt", part] => {
                let tilt = self.shown.tilt.get_or_insert_default();
                match *part {
                    "x" => &mut tilt.x,
                    "y" => &mut tilt.y,
                    "distance" => &mut tilt.distance,
                    _ => return None,
                }
            }
            ["draw", part] => {
                let drawn = self.shown.drawn.get_or_insert_default();
                match *part {
                    "start" => &mut drawn.start,
                    "end" => &mut drawn.end,
                    _ => return None,
                }
            }
            ["path"] if node.kind == Kind::Path => return Some(Slot::Path(&mut node.path)),
            ["rotation"] => &mut node.rotation,
            ["opacity"] => &mut node.opacity,
            ["radius"] => &mut node.radius,
            ["shape", "corners", side] => {
                let all = [node.radius; 4];
                node.shape
                    .corners
                    .get_or_insert(all)
                    .get_mut(index(side)?)?
            }
            ["shape", "smoothing"] => &mut node.shape.smoothing,
            ["fill"] => return Some(Slot::Fill(&mut node.fill)),
            ["fill", rest @ ..] => match (node.fill.as_mut()?, rest) {
                (Fill::Linear { angle, .. }, ["angle"]) => angle,
                (Fill::Radial { radius, .. }, ["radius"]) => radius,
                (Fill::Radial { center, .. }, ["center", at]) => axis(center, at)?,
                (Fill::Linear { stops, .. } | Fill::Radial { stops, .. }, rest) => {
                    return stop(stops, rest);
                }
                _ => return None,
            },
            ["stroke", "color"] => return Some(Slot::Color(&mut node.stroke.as_mut()?.color)),
            ["stroke", "width"] => &mut node.stroke.as_mut()?.width,
            ["shadow", part] => {
                let shadow = node.shadow.as_mut()?;
                match *part {
                    "x" => &mut shadow.x,
                    "y" => &mut shadow.y,
                    "blur" => &mut shadow.blur,
                    "spread" => &mut shadow.spread,
                    "color" => return Some(Slot::Color(&mut shadow.color)),
                    _ => return None,
                }
            }
            ["appearance", "stroke", "sides", side] => {
                let all = [node.stroke.as_ref()?.width; 4];
                let sides = &mut node.appearance.stroke.sides;
                sides.get_or_insert(all).get_mut(index(side)?)?
            }
            ["appearance", rest @ ..] => return look(&mut node.appearance, rest),
            _ => return None,
        }))
    }
}

/// Parts that a layer lacks start without strength, as they do between two prototype screens.
fn look<'a>(look: &'a mut Appearance, parts: &[&'a str]) -> Option<Slot<'a>> {
    Some(Slot::Number(match parts {
        ["fill", "opacity"] => &mut look.fill.opacity,
        ["shadow", "opacity"] => &mut look.shadow.opacity,
        ["stroke", "base", "opacity"] => &mut look.stroke.base.opacity,
        ["stroke", "dashes", at] => look.stroke.dashes.get_mut(index(at)?)?,
        ["stroke", "dash_offset"] => &mut look.stroke.dash_offset,
        ["stroke", "miter"] => &mut look.stroke.miter,
        ["stroke", "paints", at, rest @ ..] => {
            return paint(look.stroke.paints.get_mut(index(at)?)?, rest);
        }
        ["fills", at, rest @ ..] => return paint(look.fills.get_mut(index(at)?)?, rest),
        ["effects", at, "kind", rest @ ..] => {
            return effect(&mut look.effects.get_mut(index(at)?)?.kind, rest);
        }
        ["adjust", part] => {
            let adjust = look.adjust.get_or_insert_default();
            match *part {
                "exposure" => &mut adjust.exposure,
                "contrast" => &mut adjust.contrast,
                "highlights" => &mut adjust.highlights,
                "shadows" => &mut adjust.shadows,
                "warmth" => &mut adjust.warmth,
                "saturation" => &mut adjust.saturation,
                _ => return None,
            }
        }
        ["fade", part] => {
            let fade = look.fade.get_or_insert(Fade {
                opacity: 1.,
                ..Fade::default()
            });
            match *part {
                "angle" => &mut fade.angle,
                "start" => &mut fade.start,
                "end" => &mut fade.end,
                "opacity" => &mut fade.opacity,
                _ => return None,
            }
        }
        ["dissolve", part] => {
            let dissolve = look.dissolve.get_or_insert(Dissolve {
                amount: 0.,
                ..Dissolve::default()
            });
            match *part {
                "amount" => &mut dissolve.amount,
                "size" => &mut dissolve.size,
                _ => return None,
            }
        }
        ["motion_blur", part] => {
            let blur = look.motion_blur.get_or_insert(MotionBlur {
                length: 0.,
                ..MotionBlur::default()
            });
            match *part {
                "length" => &mut blur.length,
                "angle" => &mut blur.angle,
                _ => return None,
            }
        }
        ["noise", rest @ ..] => {
            let noise = look.noise.get_or_insert_with(|| Noise {
                opacity: 0.,
                ..Noise::default()
            });
            match rest {
                ["colors", at] => {
                    return Some(Slot::Color(noise.colors.get_mut(index(at)?)?));
                }
                ["size"] => &mut noise.size,
                ["density"] => &mut noise.density,
                ["opacity"] => &mut noise.opacity,
                _ => return None,
            }
        }
        ["rough_edge", part] => {
            let edge = look.rough_edge.get_or_insert(RoughEdge {
                depth: 0.,
                ..RoughEdge::default()
            });
            match *part {
                "depth" => &mut edge.depth,
                "size" => &mut edge.size,
                _ => return None,
            }
        }
        [side @ ("outer_glow" | "inner_glow"), part] => {
            let glow = if *side == "outer_glow" {
                &mut look.outer_glow
            } else {
                &mut look.inner_glow
            };
            let glow = glow.get_or_insert_with(|| Glow {
                opacity: 0.,
                ..Glow::default()
            });
            match *part {
                "color" => return Some(Slot::Color(&mut glow.color)),
                "blur" => &mut glow.blur,
                "spread" => &mut glow.spread,
                "opacity" => &mut glow.opacity,
                _ => return None,
            }
        }
        ["bevel", part] => {
            let bevel = look.bevel.get_or_insert_with(|| Bevel {
                light: 0.,
                ..Bevel::default()
            });
            match *part {
                "highlight" => return Some(Slot::Color(&mut bevel.highlight)),
                "shade" => return Some(Slot::Color(&mut bevel.shade)),
                "depth" => &mut bevel.depth,
                "light" => &mut bevel.light,
                "angle" => &mut bevel.angle,
                _ => return None,
            }
        }
        ["soft_edge", "depth"] => {
            let edge = look.soft_edge.get_or_insert(SoftEdge {
                depth: 0.,
                ..SoftEdge::default()
            });
            &mut edge.depth
        }
        ["headroom"] => look.headroom.get_or_insert(0.),
        _ => return None,
    }))
}

fn paint<'a>(paint: &'a mut Paint, parts: &[&'a str]) -> Option<Slot<'a>> {
    if parts == ["opacity"] {
        return Some(Slot::Number(&mut paint.opacity));
    }
    let ["source", parts @ ..] = parts else {
        return None;
    };
    match (&mut paint.source, parts) {
        (Source::Solid { color }, ["color"]) => Some(Slot::Color(color)),
        (Source::Gradient { from, .. }, ["from", at]) => axis(from, at).map(Slot::Number),
        (Source::Gradient { to, .. }, ["to", at]) => axis(to, at).map(Slot::Number),
        (Source::Gradient { side, .. }, ["side", at]) => axis(side, at).map(Slot::Number),
        (Source::Gradient { stops, .. }, parts) => stop(stops, parts),
        (Source::Mesh { mesh }, ["mesh", "points", at, rest @ ..]) => {
            let point = mesh.points.get_mut(index(at)?)?;
            match rest {
                ["color"] => Some(Slot::Color(&mut point.color)),
                ["position", at] => axis(&mut point.position, at).map(Slot::Number),
                _ => None,
            }
        }
        (Source::Shader { shader }, ["shader", "pen", "uniforms", rest @ ..]) => {
            uniform(shader, rest)
        }
        (Source::Model { model }, ["model", rest @ ..]) => view(model, rest),
        _ => None,
    }
}

fn view<'a>(model: &'a mut ModelView, parts: &[&'a str]) -> Option<Slot<'a>> {
    let ModelView {
        camera,
        light,
        poses,
        ..
    } = model;
    Some(Slot::Number(match parts {
        ["camera", "yaw"] => &mut camera.yaw,
        ["camera", "pitch"] => &mut camera.pitch,
        ["camera", "lens"] => &mut camera.lens,
        ["camera", "blur"] => &mut camera.blur,
        ["camera", "focus"] => &mut camera.focus,
        // Without one the camera fits the model in, wherever that is.
        ["camera", "distance"] => camera.distance.as_mut()?,
        ["camera", "target", at] => camera.target.as_mut()?.get_mut(index(at)?)?,
        ["light", "yaw"] => &mut light.yaw,
        ["light", "pitch"] => &mut light.pitch,
        ["light", "strength"] => &mut light.strength,
        ["light", "fill"] => &mut light.fill,
        ["light", "shadow"] => &mut light.shadow,
        ["light", "color"] => return Some(Slot::Color(&mut light.color)),
        ["poses", clip @ .., "at"] => {
            let clip = clip.join(".");
            &mut poses.iter_mut().find(|pose| pose.clip == clip)?.at
        }
        _ => return None,
    }))
}

fn stop<'a>(stops: &'a mut [Stop], parts: &[&'a str]) -> Option<Slot<'a>> {
    let ["stops", at, part] = parts else {
        return None;
    };
    let stop = stops.get_mut(index(at)?)?;
    match *part {
        "color" => Some(Slot::Color(&mut stop.color)),
        "offset" => Some(Slot::Number(&mut stop.offset)),
        _ => None,
    }
}

fn uniform<'a>(shader: &'a mut Shader, parts: &[&'a str]) -> Option<Slot<'a>> {
    match parts {
        [name] => Some(Slot::Setting(shader, name, None)),
        [name, "0"] => Some(Slot::Setting(shader, name, Some(0))),
        [name, "1"] => Some(Slot::Setting(shader, name, Some(1))),
        _ => None,
    }
}

fn effect<'a>(kind: &'a mut EffectKind, parts: &[&'a str]) -> Option<Slot<'a>> {
    Some(Slot::Number(match (kind, parts) {
        (EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow), [part]) => match *part {
            "x" => &mut shadow.x,
            "y" => &mut shadow.y,
            "blur" => &mut shadow.blur,
            "spread" => &mut shadow.spread,
            "opacity" => &mut shadow.opacity,
            "color" => return Some(Slot::Color(&mut shadow.color)),
            _ => return None,
        },
        (EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur), ["radius"]) => {
            &mut blur.radius
        }
        (EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur), ["progressive", part]) => {
            let ramp = blur.progressive.as_mut()?;
            match *part {
                "start" => &mut ramp.start,
                "angle" => &mut ramp.angle,
                "from" => &mut ramp.from,
                "to" => &mut ramp.to,
                _ => return None,
            }
        }
        (EffectKind::Glass(glass), [part]) => match *part {
            "tint" => return Some(Slot::Color(&mut glass.tint)),
            "depth" => &mut glass.depth,
            "refraction" => &mut glass.refraction,
            "frost" => &mut glass.frost,
            "light" => &mut glass.light,
            "color_split" => &mut glass.color_split,
            "light_spread" => &mut glass.light_spread,
            "angle" => &mut glass.angle,
            _ => return None,
        },
        (EffectKind::Shader(shader), ["opacity"]) => &mut shader.opacity,
        (EffectKind::Shader(shader), ["pen", "uniforms", rest @ ..]) => {
            return uniform(shader, rest);
        }
        _ => return None,
    }))
}

/// Two tracks can take a stop past the next one, which gradients don't allow.
fn in_order(stops: &mut [Stop]) {
    let mut last = 0.;
    for stop in stops {
        stop.offset = stop.offset.max(last);
        last = stop.offset;
    }
}

impl Appearance {
    fn keep_order(&mut self) {
        for paint in self.fills.iter_mut().chain(&mut self.stroke.paints) {
            if let Some(stops) = paint.source.stops_mut() {
                in_order(stops);
            }
        }
        if let Some(fade) = &mut self.fade {
            fade.end = fade.end.max(fade.start);
        }
        for effect in &mut self.effects {
            if let EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur) = &mut effect.kind
                && let Some(ramp) = &mut blur.progressive
            {
                ramp.to = ramp.to.max(ramp.from);
            }
        }
    }
}
