//! What a timeline needs: the properties of a layer that can move, and changes to keys.

use super::*;

/// Keys closer than this are one key.
const SAME_PLACE: f32 = 1e-4;

/// A property that can move, with words for a menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Animatable {
    pub property: Animated,
    /// The part of the layer it belongs to, such as `Fill 2`.
    pub group: String,
    pub label: String,
}

impl Track {
    /// Puts a key at a place from 0 to 1, or changes the one that is there. Returns its index.
    pub fn set_key(&mut self, at: f32, value: KeyValue) -> usize {
        let at = at.clamp(0., 1.);
        let mut keys = self.keys.iter();
        if let Some(index) = keys.position(|key| (key.at - at).abs() < SAME_PLACE) {
            self.keys[index].value = value;
            return index;
        }
        let index = self.keys.partition_point(|key| key.at < at);
        // A key put into a stretch leaves both halves with its easing.
        let before = index.checked_sub(1).map(|index| self.keys[index].easing);
        let key = Keyframe {
            at,
            value,
            easing: before.flatten(),
        };
        self.keys.insert(index, key);
        index
    }
}

impl Animation {
    pub fn track(&self, property: &Animated) -> Option<&Track> {
        self.tracks.iter().find(|track| track.property == *property)
    }

    /// Records a value that a property should show at a place from 0 to 1. `rest` is what it has
    /// without motion, from `Node::animated_value`, and a new track starts there.
    pub fn record(&mut self, property: &Animated, at: f32, value: KeyValue, rest: KeyValue) {
        let track = self.tracks.iter().position(|t| t.property == *property);
        let track = track.unwrap_or_else(|| {
            let (first, last) = if at < SAME_PLACE {
                (value.clone(), (1., value.clone()))
            } else {
                (rest.clone(), (at.min(1.), value.clone()))
            };
            let key = |at, value| Keyframe {
                at,
                value,
                easing: None,
            };
            self.tracks.push(Track {
                property: property.clone(),
                keys: vec![key(0., first), key(last.0, last.1)],
                relative: false,
            });
            self.tracks.len() - 1
        });
        let track = &mut self.tracks[track];
        let numbers = value.number().zip(rest.number());
        let more = numbers.filter(|_| track.relative);
        track.set_key(
            at,
            more.map_or(value, |(value, rest)| KeyValue::Number(value - rest)),
        );
    }
}

struct List<'a> {
    node: &'a Node,
    out: Vec<Animatable>,
}

impl List<'_> {
    fn add(&mut self, group: &str, path: &str, label: &str) {
        if let Ok(property) = Animated::new(path) {
            self.out.push(Animatable {
                property,
                group: group.into(),
                label: label.into(),
            });
        }
    }

    fn parts(&mut self, group: &str, path: &str, parts: &[(&str, &str)]) {
        for (part, label) in parts {
            self.add(group, &format!("{path}.{part}"), label);
        }
    }

    fn stops(&mut self, group: &str, path: &str, stops: &[Stop]) {
        for index in 0..stops.len() {
            let number = index + 1;
            let path = format!("{path}.stops.{index}");
            self.add(group, &format!("{path}.color"), &format!("Stop {number}"));
            let label = format!("Stop {number} position");
            self.add(group, &format!("{path}.offset"), &label);
        }
    }

    fn settings(&mut self, group: &str, path: &str, shader: &Shader) {
        for control in shader.controls() {
            let path = format!("{path}.pen.uniforms.{}", control.name);
            match control.value {
                ShaderValue::Number { .. } | ShaderValue::Color(_) => {
                    self.add(group, &path, &control.label);
                }
                ShaderValue::Point(_) => {
                    for (index, axis) in ["x", "y"].iter().enumerate() {
                        let label = format!("{} {axis}", control.label);
                        self.add(group, &format!("{path}.{index}"), &label);
                    }
                }
                ShaderValue::Switch(_) => {}
            }
        }
    }

    fn paint(&mut self, group: &str, path: &str, paint: &Paint) {
        self.add(group, &format!("{path}.opacity"), "Opacity");
        let path = format!("{path}.source");
        match &paint.source {
            Source::Solid { .. } => self.add(group, &format!("{path}.color"), "Color"),
            Source::Gradient { stops, .. } => {
                self.stops(group, &path, stops);
                let ends = [
                    ("from.x", "Start x"),
                    ("from.y", "Start y"),
                    ("to.x", "End x"),
                    ("to.y", "End y"),
                    ("side.x", "Side x"),
                    ("side.y", "Side y"),
                ];
                self.parts(group, &path, &ends);
            }
            Source::Mesh { mesh } => {
                for index in 0..mesh.points.len() {
                    let path = format!("{path}.mesh.points.{index}");
                    let label = format!("Point {}", index + 1);
                    self.add(group, &format!("{path}.color"), &label);
                    self.add(group, &format!("{path}.position.x"), &format!("{label} x"));
                    self.add(group, &format!("{path}.position.y"), &format!("{label} y"));
                }
            }
            Source::Shader { shader } => self.settings(group, &format!("{path}.shader"), shader),
            Source::Model { model } => {
                let path = format!("{path}.model");
                for ModelPose { clip, .. } in &model.poses {
                    self.add(group, &format!("{path}.poses.{clip}.at"), clip);
                }
                let camera = [
                    ("yaw", "Camera turn"),
                    ("pitch", "Camera tilt"),
                    ("lens", "Lens"),
                    ("blur", "Lens blur"),
                    ("focus", "Focus"),
                ];
                self.parts(group, &format!("{path}.camera"), &camera);
                if model.camera.distance.is_some() {
                    self.add(group, &format!("{path}.camera.distance"), "Camera distance");
                }
                if model.camera.target.is_some() {
                    let middle = [("0", "Camera x"), ("1", "Camera y"), ("2", "Camera z")];
                    self.parts(group, &format!("{path}.camera.target"), &middle);
                }
                let light = [
                    ("yaw", "Light turn"),
                    ("pitch", "Light height"),
                    ("color", "Light color"),
                    ("strength", "Light strength"),
                    ("fill", "Studio"),
                    ("shadow", "Ground shadow"),
                ];
                self.parts(group, &format!("{path}.light"), &light);
            }
            Source::Image { .. } => {}
        }
    }

    fn layer(&mut self) {
        let group = "Layer";
        self.add(group, "x", "X");
        self.add(group, "y", "Y");
        if !matches!(self.node.kind, Kind::Text | Kind::Group | Kind::Instance) {
            self.add(group, "width", "Width");
            self.add(group, "height", "Height");
        }
        self.add(group, "rotation", "Rotation");
        self.add(group, "scale", "Scale");
        let mut motion = self.node.design.motion.values().filter_map(Open::known);
        if motion.any(|animation| animation.path.is_some()) {
            self.add(group, "along", "Along path");
        }
        let tilt = [
            ("x", "Tilt X"),
            ("y", "Tilt Y"),
            ("distance", "View distance"),
        ];
        self.parts(group, "tilt", &tilt);
        if self.node.kind == Kind::Path {
            self.add(group, "path", "Shape");
        }
        self.add(group, "opacity", "Opacity");
        if !matches!(self.node.kind, Kind::Frame | Kind::Rectangle) {
            return;
        }
        if self.node.shape.polygon.is_some() {
            self.add("Corners", "radius", "Radius");
            return;
        }
        if self.node.shape.corners.is_none() {
            self.add("Corners", "radius", "All corners");
        }
        let corners = [
            ("corners.0", "Top left"),
            ("corners.1", "Top right"),
            ("corners.2", "Bottom right"),
            ("corners.3", "Bottom left"),
            ("smoothing", "Smoothing"),
        ];
        self.parts("Corners", "shape", &corners);
    }

    fn fills(&mut self) {
        let node = self.node;
        let look = &node.appearance;
        match &node.fill {
            Some(Fill::Linear { stops, .. }) => {
                self.stops("Fill", "fill", stops);
                self.add("Fill", "fill.angle", "Angle");
            }
            Some(Fill::Radial { stops, .. }) => {
                self.stops("Fill", "fill", stops);
                let place = [
                    ("center.x", "Center x"),
                    ("center.y", "Center y"),
                    ("radius", "Radius"),
                ];
                self.parts("Fill", "fill", &place);
            }
            Some(Fill::Image { .. }) => {}
            Some(Fill::Solid { .. }) | None => self.add("Fill", "fill", "Color"),
        }
        if node.fill.is_some() {
            self.add("Fill", "appearance.fill.opacity", "Opacity");
        }
        for (index, paint) in look.fills.iter().enumerate() {
            let number = index + 1 + usize::from(node.fill.is_some());
            let path = format!("appearance.fills.{index}");
            self.paint(&format!("Fill {number}"), &path, paint);
        }
    }

    fn strokes(&mut self) {
        let node = self.node;
        if node.stroke.is_none() {
            return;
        }
        let style = &node.appearance.stroke;
        self.add("Stroke", "stroke.color", "Color");
        self.parts("Stroke", "draw", &[("start", "Start"), ("end", "End")]);
        self.add("Stroke", "appearance.stroke.base.opacity", "Opacity");
        if style.sides.is_none() {
            self.add("Stroke", "stroke.width", "Width");
        }
        if matches!(node.kind, Kind::Frame | Kind::Rectangle) {
            let sides = [
                ("sides.0", "Top width"),
                ("sides.1", "Right width"),
                ("sides.2", "Bottom width"),
                ("sides.3", "Left width"),
            ];
            self.parts("Stroke", "appearance.stroke", &sides);
        }
        for index in 0..style.dashes.len() {
            let kind = if index % 2 == 0 { "Dash" } else { "Gap" };
            let path = format!("appearance.stroke.dashes.{index}");
            self.add("Stroke", &path, &format!("{kind} {}", index / 2 + 1));
        }
        if !style.dashes.is_empty() {
            self.add("Stroke", "appearance.stroke.dash_offset", "Dash offset");
        }
        for (index, paint) in style.paints.iter().enumerate() {
            let path = format!("appearance.stroke.paints.{index}");
            self.paint(&format!("Stroke {}", index + 2), &path, paint);
        }
    }

    fn effects(&mut self) {
        const SHADOW: [(&str, &str); 5] = [
            ("x", "X"),
            ("y", "Y"),
            ("blur", "Blur"),
            ("spread", "Spread"),
            ("color", "Color"),
        ];
        let node = self.node;
        if node.shadow.is_some() {
            self.parts("Shadow", "shadow", &SHADOW);
            self.add("Shadow", "appearance.shadow.opacity", "Opacity");
        }
        let effects = &node.appearance.effects;
        for (index, effect) in effects.iter().enumerate() {
            let (name, parts): (&str, &[(&str, &str)]) = match &effect.kind {
                EffectKind::DropShadow(_) => ("Shadow", &SHADOW),
                EffectKind::InnerShadow(_) => ("Inner shadow", &SHADOW),
                EffectKind::LayerBlur(_) => ("Layer blur", &[("radius", "Radius")]),
                EffectKind::BackdropBlur(_) => ("Background blur", &[("radius", "Radius")]),
                EffectKind::Glass(_) => (
                    "Glass",
                    &[
                        ("tint", "Tint"),
                        ("depth", "Depth"),
                        ("refraction", "Refraction"),
                        ("frost", "Frost"),
                        ("light", "Light"),
                        ("angle", "Light angle"),
                        ("color_split", "Color split"),
                        ("light_spread", "Light spread"),
                    ],
                ),
                EffectKind::Shader(_) => ("Shader", &[]),
            };
            // Numbers match the list of effects, which starts with the layer's own shadow.
            let number = index + 1 + usize::from(node.shadow.is_some());
            let group = format!("{name} {number}");
            let path = format!("appearance.effects.{index}.kind");
            self.parts(&group, &path, parts);
            match &effect.kind {
                EffectKind::DropShadow(_) | EffectKind::InnerShadow(_) => {
                    self.add(&group, &format!("{path}.opacity"), "Opacity");
                }
                EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur)
                    if blur.progressive.is_some() =>
                {
                    let ramp = [
                        ("progressive.start", "Start radius"),
                        ("progressive.angle", "Direction"),
                        ("progressive.from", "From"),
                        ("progressive.to", "To"),
                    ];
                    self.parts(&group, &path, &ramp);
                }
                EffectKind::Shader(shader) => {
                    self.add(&group, &format!("{path}.opacity"), "Opacity");
                    self.settings(&group, &path, shader);
                }
                _ => {}
            }
        }
    }

    fn finish(&mut self) {
        const GLOW: &[(&str, &str)] = &[
            ("color", "Color"),
            ("blur", "Blur"),
            ("spread", "Spread"),
            ("opacity", "Opacity"),
        ];
        let sections: [(&str, &str, &[(&str, &str)]); 10] = [
            (
                "Adjust",
                "adjust",
                &[
                    ("exposure", "Exposure"),
                    ("contrast", "Contrast"),
                    ("highlights", "Highlights"),
                    ("shadows", "Shadows"),
                    ("warmth", "Warmth"),
                    ("saturation", "Saturation"),
                ],
            ),
            (
                "Fade",
                "fade",
                &[
                    ("opacity", "Opacity"),
                    ("start", "Start"),
                    ("end", "End"),
                    ("angle", "Direction"),
                ],
            ),
            (
                "Dissolve",
                "dissolve",
                &[("amount", "Amount"), ("size", "Grain size")],
            ),
            (
                "Motion blur",
                "motion_blur",
                &[("length", "Length"), ("angle", "Angle")],
            ),
            ("Outer glow", "outer_glow", GLOW),
            ("Inner glow", "inner_glow", GLOW),
            (
                "Bevel",
                "bevel",
                &[
                    ("light", "Strength"),
                    ("depth", "Depth"),
                    ("angle", "Light angle"),
                    ("highlight", "Highlight"),
                    ("shade", "Shade"),
                ],
            ),
            ("Soft edge", "soft_edge", &[("depth", "Depth")]),
            (
                "Noise",
                "noise",
                &[
                    ("opacity", "Opacity"),
                    ("density", "Density"),
                    ("size", "Grain size"),
                ],
            ),
            (
                "Rough edge",
                "rough_edge",
                &[("depth", "Depth"), ("size", "Size")],
            ),
        ];
        for (group, path, parts) in sections {
            self.parts(group, &format!("appearance.{path}"), parts);
        }
        let noise = self.node.appearance.noise.as_ref();
        for index in 0..noise.map_or(0, |noise| noise.colors.len()) {
            let path = format!("appearance.noise.colors.{index}");
            self.add("Noise", &path, &format!("Color {}", index + 1));
        }
        self.add("Brightness", "appearance.headroom", "Above white");
    }
}

/// Everything about a layer that a track can change, in inspector order. Pass a resolved layer, so
/// that instances list what their component has.
pub fn animatable(node: &Node) -> Vec<Animatable> {
    let mut list = List { node, out: vec![] };
    list.layer();
    list.fills();
    list.strokes();
    list.effects();
    list.finish();
    list.out
}
