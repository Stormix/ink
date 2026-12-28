//! Shader fills and effects as source code for the web, React Native, SwiftUI and Android.
//!
//! `shader/port.rs` writes the arithmetic once for each language. The templates here put it in
//! something that draws, plays and has the settings of the design. See `docs/export.md`.

mod archive;
mod names;
mod platforms;
mod template;

use crate::{
    Item,
    shader::{self, Fault, Program},
};
use ink_model::{Blend, EffectKind, Kind, Node, Shader, ShaderValue, Source};

/// Above this a phone may drop frames. The heaviest preset comes to about 900.
const HEAVY: usize = 1500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectTarget {
    Web,
    ReactNative,
    SwiftUi,
    Android,
}

impl EffectTarget {
    pub const ALL: [Self; 4] = [Self::Web, Self::ReactNative, Self::SwiftUi, Self::Android];

    /// The name agents and `ink-cli` use.
    pub fn id(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::ReactNative => "react_native",
            Self::SwiftUi => "swiftui",
            Self::Android => "android",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.id() == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectList {
    Fill,
    Stroke,
    Effect,
}

impl EffectList {
    pub fn id(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Stroke => "stroke",
            Self::Effect => "effect",
        }
    }
}

/// A shader on a layer. Numbers start at 1 and count from the back, as in the inspector, with
/// the layer's own fill, stroke or shadow included.
#[derive(Clone, Copy, Debug)]
pub struct EffectPlace<'a> {
    pub list: EffectList,
    pub number: usize,
    pub shader: &'a Shader,
    pub visible: bool,
    pub opacity: f32,
    pub blend: Blend,
}

/// Every shader on a layer, hidden ones included.
pub fn effect_places(node: &Node) -> Vec<EffectPlace<'_>> {
    let look = &node.appearance;
    // The inspector leaves out a first stroke colour that is there only because a stroke needs one.
    let base = look.stroke.base;
    let unused = !base.visible && base.opacity == 0. && base.blend == Blend::Normal;
    let stroked = node.stroke.is_some() && !unused;
    let fills = look.fills.iter().enumerate().map(|(index, paint)| {
        let number = index + 1 + usize::from(node.fill.is_some());
        (EffectList::Fill, number, paint)
    });
    let strokes = look.stroke.paints.iter().enumerate();
    let strokes = strokes.map(|(index, paint)| {
        let number = index + 1 + usize::from(stroked);
        (EffectList::Stroke, number, paint)
    });
    let paints = fills.chain(strokes).filter_map(|(list, number, paint)| {
        let Source::Shader { shader } = &paint.source else {
            return None;
        };
        paint.pattern.is_none().then_some(EffectPlace {
            list,
            number,
            shader,
            visible: paint.visible,
            opacity: paint.opacity,
            blend: paint.blend,
        })
    });
    let effects = look.effects.iter().enumerate();
    let effects = effects.filter_map(|(index, effect)| {
        let EffectKind::Shader(shader) = &effect.kind else {
            return None;
        };
        Some(EffectPlace {
            list: EffectList::Effect,
            number: index + 1 + usize::from(node.shadow.is_some()),
            shader,
            visible: effect.visible,
            opacity: shader.opacity,
            blend: shader.blend,
        })
    });
    paints.chain(effects).collect()
}

/// What to export, with the parts of the layer around it that change the result.
#[derive(Clone, Debug)]
pub struct EffectSource {
    pub name: String,
    pub shader: Shader,
    pub size: [f32; 2],
    pub corner: f32,
    pub opacity: f32,
    pub blend: Blend,
    list: EffectList,
    /// What the code leaves out because of the layer.
    notes: Vec<String>,
}

impl EffectSource {
    /// A shader alone, such as a preset.
    pub fn new(name: &str, shader: Shader, size: [f32; 2]) -> Self {
        Self {
            name: name.into(),
            shader,
            size,
            corner: 0.,
            opacity: 1.,
            blend: Blend::Normal,
            list: EffectList::Effect,
            notes: Vec::new(),
        }
    }

    /// A shader as a layer shows it. `place` has to come from the node of `item`.
    pub fn of(item: &Item, place: &EffectPlace<'_>) -> Self {
        let node = &item.node;
        let name = place
            .shader
            .preset()
            .map_or(&*node.name, |preset| preset.name);
        let size = [item.local.width, item.local.height];
        let side = size[0].min(size[1]);
        let corners = node.shape.corners.unwrap_or([node.radius; 4]);
        let mut notes = Vec::new();
        let corner = match node.kind {
            Kind::Ellipse => {
                if size[0] != size[1] {
                    notes.push("The outline of the ellipse became a box with round ends".into());
                }
                side / 2.
            }
            Kind::Text | Kind::Path => {
                notes.push("The outline of the layer became its box".into());
                0.
            }
            _ => {
                if corners.iter().any(|corner| *corner != corners[0]) {
                    notes.push("The outline uses the top left radius for every corner".into());
                }
                if node.shape.smoothing > 0. {
                    notes.push("The outline has plain round corners without smoothing".into());
                }
                corners[0].min(side / 2.)
            }
        };
        let mut source = Self {
            name: name.into(),
            shader: place.shader.clone(),
            size,
            corner,
            opacity: place.opacity,
            blend: place.blend,
            list: place.list,
            notes,
        };
        if node.appearance.color_space.is_some() {
            source.notes.push(
                "The layer uses Display P3. The code draws the same numbers as sRGB, so colours look less vivid"
                    .into(),
            );
        }
        source
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EffectControl {
    Number { min: f32, max: f32, step: f32 },
    Switch,
    Color,
    Point,
}

/// A setting that stays adjustable in the exported code.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectSetting {
    /// The uniform in the design.
    pub name: String,
    /// The property in the exported code.
    pub key: String,
    pub label: String,
    pub control: EffectControl,
    pub value: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectFile {
    /// Uses forward slashes, inside the folder of the export.
    pub path: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct EffectCode {
    /// The folder in the zip, such as `glowing-wave`.
    pub slug: String,
    pub settings: Vec<EffectSetting>,
    pub files: Vec<EffectFile>,
    /// What the code does differently from the canvas.
    pub warnings: Vec<String>,
}

impl EffectCode {
    pub fn zip(&self) -> Vec<u8> {
        archive::zip(&self.slug, &self.files)
    }
}

/// A program whose settings can change, as far as possible.
struct Prepared {
    program: Program,
    settings: Vec<EffectSetting>,
    warnings: Vec<String>,
}

fn reason(fault: &Fault) -> String {
    match fault.line {
        Some(line) => format!("Ink can’t run it. Line {line}: {}", fault.message),
        None => format!("Ink can’t run it. {}", fault.message),
    }
}

/// Everything that keeps an effect from being exported, for the user. Empty when it can be.
pub fn effect_problems(shader: &Shader) -> Vec<String> {
    let program = match shader::check(shader) {
        Ok(program) => program,
        Err(fault) => return vec![reason(&fault)],
    };
    let mut problems = Vec::new();
    let reads = program.reads();
    if reads.images {
        problems.push("It uses extra images, which the code can’t include yet.".into());
    }
    if shader.mask.is_some() {
        problems.push("It has an image mask. Clear the mask to export it.".into());
    }
    if let Some(why) = program.unportable() {
        problems.push(format!(
            "{why}, which graphics processors handle differently."
        ));
    }
    problems
}

/// Keeps every setting adjustable that can be. One that decides the turns of a loop, or would
/// bring in something the code can't have, keeps its value.
fn prepare(shader: &Shader) -> Result<Prepared, Vec<String>> {
    let problems = effect_problems(shader);
    if !problems.is_empty() {
        return Err(problems);
    }
    let controls = shader.controls();
    let names: Vec<String> = controls
        .iter()
        .map(|control| control.name.clone())
        .collect();
    let fail = |fault: Fault| vec![reason(&fault)];
    let mut warnings = Vec::new();
    // A switch that is off should not require an extra picture in the exported API.
    // A numeric endpoint (e.g. fully opaque tint) can hide both textures.
    // Keep them available as the slider moves, while leaving switches at their design values.
    let variable: Vec<_> = controls
        .iter()
        .filter(|control| !matches!(control.value, ShaderValue::Switch(_)))
        .map(|control| control.name.clone())
        .collect();
    let backdrop = shader::check_live(shader, &variable)
        .or_else(|_| shader::check(shader))
        .map_err(fail)?
        .reads()
        .backdrop;
    let portable = |program: &Program| {
        let reads = program.reads();
        (backdrop || !reads.backdrop) && !reads.images && program.unportable().is_none()
    };
    let program = match shader::check_live(shader, &names) {
        Ok(program) if portable(&program) => program,
        _ => {
            let mut live = Vec::new();
            for control in &controls {
                live.push(control.name.clone());
                let tried = shader::check_live(shader, &live);
                let why = match tried {
                    Ok(program) if portable(&program) => continue,
                    Ok(program) if program.reads().backdrop => {
                        "because it can bring in what’s behind the layer"
                    }
                    Ok(_) => "because other values can’t run everywhere",
                    Err(_) => "because it changes how often the shader repeats a step",
                };
                live.pop();
                warnings.push(format!("{} keeps its value, {why}", control.label));
            }
            shader::check_live(shader, &live).map_err(fail)?
        }
    };
    let live = program.live();
    let used: Vec<_> = live
        .iter()
        .map(|index| &program.controls()[*index])
        .collect();
    let keys = names::keys(used.iter().map(|control| control.name.as_str()));
    let mut settings = Vec::with_capacity(used.len());
    for (used, key) in used.into_iter().zip(keys) {
        let Some(shown) = controls.iter().find(|control| control.name == used.name) else {
            continue;
        };
        let control = match shown.value {
            ShaderValue::Number { min, max, step, .. } => EffectControl::Number { min, max, step },
            ShaderValue::Switch(_) => EffectControl::Switch,
            ShaderValue::Color(_) => EffectControl::Color,
            ShaderValue::Point(_) => EffectControl::Point,
        };
        settings.push(EffectSetting {
            name: used.name.clone(),
            key,
            label: names::line(&shown.label),
            control,
            value: used.value[..usize::from(used.width)].to_vec(),
        });
    }
    // The inspector lists settings in the order of the source.
    let place = |setting: &EffectSetting| names.iter().position(|name| *name == setting.name);
    settings.sort_by_key(place);
    if program.sine_noise() {
        warnings.push(
            "Its noise comes from the last digits of a sine, so the grain can differ between devices"
                .into(),
        );
    }
    if program.cost() > HEAVY {
        warnings.push("It does a lot of work for each pixel. Try it on a slower phone".into());
    }
    Ok(Prepared {
        program,
        settings,
        warnings,
    })
}

/// Writes the code for the chosen platforms, or says what is in the way.
pub fn effect_code(
    source: &EffectSource,
    targets: &[EffectTarget],
) -> Result<EffectCode, Vec<String>> {
    let Prepared {
        program,
        settings,
        mut warnings,
    } = prepare(&source.shader)?;
    let reads = program.reads();
    if source.blend != Blend::Normal {
        let blend = format!("{:?}", source.blend);
        // Code that reads the layer also draws it, so nothing is left to blend with outside.
        warnings.push(if reads.layer {
            format!("The design blends it with the layer using {blend}. The code uses Normal")
        } else {
            format!("The design blends it using {blend}. Set that where you place the effect")
        });
    }
    let outline = |note: &&String| reads.outline || !note.starts_with("The outline");
    warnings.extend(source.notes.iter().filter(outline).cloned());
    let slug = names::slug(&source.name);
    let files = platforms::write(source, &program, &settings, &warnings, targets);
    Ok(EffectCode {
        slug,
        settings,
        files,
        warnings,
    })
}
