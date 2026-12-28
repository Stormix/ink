//! Draws a shader on its layer, over what is behind it, at several moments, and measures what it
//! adds. Agents get the contact sheet before they commit, and people see the frames in review.

use std::collections::BTreeSet;
use std::sync::Arc;

use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use ink_engine::Engine;
use ink_model::{
    Batch, Command, Document, Effect, EffectKind, Fill, Kind, Mix, Node, Paint, Patch, Rect,
    Shader, Source, effects_patch,
};
use ink_scene::Scene;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::space::union;
use crate::wire::Fault;

pub(crate) const MOMENTS: [f64; 4] = [0., 500., 1500., 3000.];
/// The longest side of one picture, in pixels.
const CELL: f32 = 480.;
/// Channels closer than this are the same color. Rounding alone can move one by a step.
const NEAR: u8 = 2;
/// A smaller share of the layer than this does not count as showing.
const TRACE: f32 = 0.001;
const CLIPPED: f32 = 0.75;
/// Less than all, because the pixels along an edge mix with the background.
const FLAT: f32 = 0.8;
/// Fewer pixels than this say nothing about whether a shader is flat.
const ENOUGH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stack {
    Fill,
    Stroke,
    Effect,
}

/// One entry of a stack, counted from the back with the layer's own fill, stroke or shadow first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    stack: Stack,
    index: usize,
}

/// Where a draft goes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Place {
    pub node_id: String,
    fill: Option<usize>,
    stroke: Option<usize>,
    effect: Option<usize>,
    pub at_ms: Option<Vec<f64>>,
}

#[derive(Clone, Debug)]
pub struct ProofFrame {
    pub at_ms: f64,
    pub png: Arc<[u8]>,
    /// The share of the layer's area that looks different without the shader, from 0 to 1.
    pub changed: f32,
    /// The share that moved since the frame before, where the background stood still.
    pub moved: Option<f32>,
    /// The darkest, average and lightest of the changed pixels, from 0 to 1.
    pub light: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub enum Finding {
    /// Ink cannot run it.
    Broken(String),
    /// It never shows.
    Unseen,
    /// It does not show at these moments.
    Blank(Vec<f64>),
    /// It reads the time, but every frame looks the same.
    Still,
    /// It draws one color in every frame where it shows.
    Flat,
    /// Most of it is pure black or white at these moments.
    Clipped(Vec<f64>),
}

#[derive(Clone, Debug)]
pub struct ShaderProof {
    pub frames: Vec<ProofFrame>,
    pub findings: Vec<Finding>,
    /// The first picture is without the shader, the others are `frames` in order.
    pub sheet: Arc<[u8]>,
    /// The part of the page in every picture.
    pub bounds: Rect,
    /// Pixels per document unit.
    pub scale: f32,
    /// Where each picture is on the sheet, in pixels.
    pub cells: Vec<[u32; 4]>,
}

/// `1500` as “1.5 s”.
pub fn seconds(ms: f64) -> String {
    format!("{} s", ms.round() / 1000.)
}

fn listed(moments: &[f64]) -> String {
    let all: Vec<_> = moments.iter().map(|ms| seconds(*ms)).collect();
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => all.concat(),
    }
}

impl Finding {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Broken(_) => "broken",
            Self::Unseen => "unseen",
            Self::Blank(_) => "blank",
            Self::Still => "still",
            Self::Flat => "flat",
            Self::Clipped(_) => "clipped",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Broken(reason) => format!("Ink can’t run this shader. {reason}"),
            Self::Unseen => "The shader changes nothing you can see. It may be hidden, covered or \
                             the same as what it draws over."
                .into(),
            Self::Blank(at) if at.contains(&0.) => {
                format!(
                    "Nothing shows at {}. Exports use 0 s as the still.",
                    listed(at)
                )
            }
            Self::Blank(at) => format!("Nothing shows at {}.", listed(at)),
            Self::Still => "It reads the time, but every frame looks the same.".into(),
            Self::Flat => "It draws one flat color.".into(),
            Self::Clipped(at) => format!("Mostly pure black or white at {}.", listed(at)),
        }
    }
}

impl ShaderProof {
    /// What the frames show, in a sentence.
    pub fn summary(&self) -> String {
        let most = self.frames.iter().map(|f| f.changed).fold(0., f32::max);
        let steps: Vec<_> = self.frames.iter().filter_map(|f| f.moved).collect();
        let moving = steps.iter().filter(|moved| **moved > 0.).count();
        let motion = match (moving, steps.len()) {
            (_, 0) | (0, _) => "stays still".to_owned(),
            (moving, all) if moving == all => "moves between every frame".into(),
            (moving, all) => format!("moves in {moving} of {all} steps"),
        };
        format!(
            "Changes up to {:.0}% of the area and {motion}.",
            most * 100.
        )
    }

    /// The measurements without the pictures.
    pub(crate) fn describe(&self) -> Value {
        let short = |value: f32| (f64::from(value) * 1000.).round() / 1000.;
        let moments: Vec<_> = self
            .frames
            .iter()
            .map(|frame| {
                let [darkest, average, lightest] = frame.light.map(short);
                json!({
                    "at_ms": frame.at_ms,
                    "changed": short(frame.changed),
                    "moved": frame.moved.map(short),
                    "light": { "darkest": darkest, "average": average, "lightest": lightest },
                })
            })
            .collect();
        let findings: Vec<_> = self
            .findings
            .iter()
            .map(|finding| json!({ "kind": finding.kind(), "message": finding.message() }))
            .collect();
        json!({
            "summary": self.summary(),
            "findings": findings,
            "moments": moments,
            "bounds": self.bounds,
            "scale": self.scale,
        })
    }

    /// What a proposal does to the shaders on a page. `None` when it changes none of them.
    pub fn of_change(
        before: &Document,
        after: &Document,
        page: &str,
    ) -> Result<Option<Self>, String> {
        let mut spots = Vec::new();
        let mut broken = None;
        for (id, node) in &after.nodes {
            let old: Vec<_> = before.nodes.get(id).map(shaders).unwrap_or_default();
            for (spot, shader) in shaders(node) {
                let known =
                    |(place, same): &(Spot, &Shader)| place.stack == spot.stack && *same == shader;
                if old.iter().any(known) {
                    continue;
                }
                if let Err(fault) = ink_scene::check_shader(shader) {
                    broken.get_or_insert(match fault.line {
                        Some(line) => format!("Line {line}: {}", fault.message),
                        None => fault.message,
                    });
                }
                spots.push((id.clone(), spot));
            }
        }
        if spots.is_empty() {
            return Ok(None);
        }
        let mut proof = prove(after, page, &spots, &MOMENTS, true)?;
        if let (Some(proof), Some(reason)) = (&mut proof, broken) {
            proof.findings.insert(0, Finding::Broken(reason));
        }
        Ok(proof)
    }
}

/// The edit that puts a draft on its layer, and how that looks. The page is not changed.
pub(crate) fn try_on(
    document: &Document,
    place: &Place,
    shader: Shader,
) -> Result<(Patch, ShaderProof), Fault> {
    let id = &place.node_id;
    let missing = || {
        Fault::new(
            "not_found",
            format!("there is no layer '{id}'; for a layer inside an instance, use its component"),
        )
    };
    let node = document.nodes.get(id).ok_or_else(missing)?;
    let page = document.page_of(id).ok_or_else(missing)?;
    let spot = place.spot()?;
    let patch = put(node, spot, shader)?;
    let mut engine = Engine::new(document.clone()).map_err(Fault::invalid)?;
    engine.apply_on(
        page,
        Batch {
            author: "preview".into(),
            request_id: "preview".into(),
            base_revision: document.revision,
            label: String::new(),
            commands: vec![Command::Update {
                id: id.clone(),
                patch: patch.clone(),
            }],
        },
    )?;
    let moments = place.at_ms.as_deref().unwrap_or(&MOMENTS);
    let spots = [(id.clone(), spot)];
    let proof = prove(engine.document(), page, &spots, moments, false)
        .map_err(|error| Fault::new("rejected", error))?;
    let proof =
        proof.ok_or_else(|| Fault::new("rejected", format!("layer '{id}' has no area to draw")))?;
    Ok((patch, proof))
}

impl Place {
    fn spot(&self) -> Result<Spot, Fault> {
        let (stack, number) = match (self.fill, self.stroke, self.effect) {
            (Some(number), None, None) => (Stack::Fill, number),
            (None, Some(number), None) => (Stack::Stroke, number),
            (None, None, Some(number)) => (Stack::Effect, number),
            _ => return Err(Fault::invalid("layer needs one of fill, stroke and effect")),
        };
        let index = number
            .checked_sub(1)
            .ok_or_else(|| Fault::invalid("fills, strokes and effects count from 1"))?;
        Ok(Spot { stack, index })
    }
}

/// Entries that are in the layer's own `fill` or `stroke`.
fn own(node: &Node, stack: Stack) -> usize {
    usize::from(match stack {
        Stack::Fill => node.fill.is_some(),
        Stack::Stroke => {
            let base = node.appearance.stroke.base;
            node.stroke.is_some() && (base.visible || base.opacity > 0.)
        }
        Stack::Effect => node.shadow.is_some(),
    })
}

fn shaders(node: &Node) -> Vec<(Spot, &Shader)> {
    let look = &node.appearance;
    let paints = [
        (Stack::Fill, &look.fills),
        (Stack::Stroke, &look.stroke.paints),
    ];
    let paints = paints.into_iter().flat_map(|(stack, paints)| {
        let first = own(node, stack);
        paints.iter().enumerate().filter_map(move |(at, paint)| {
            let index = first + at;
            match &paint.source {
                Source::Shader { shader } => Some((Spot { stack, index }, shader)),
                _ => None,
            }
        })
    });
    let first = own(node, Stack::Effect);
    let effects = look.effects.iter().enumerate().filter_map(|(at, effect)| {
        let spot = Spot {
            stack: Stack::Effect,
            index: first + at,
        };
        match &effect.kind {
            EffectKind::Shader(shader) => Some((spot, shader)),
            _ => None,
        }
    });
    paints.chain(effects).collect()
}

fn no_such(name: &str, index: usize, count: usize) -> Fault {
    Fault::invalid(format!(
        "there is no {name} {}; the layer has {count}, and {} adds one",
        index + 1,
        count + 1
    ))
}

/// Replaces one entry, or adds one after the last. The mask, opacity and blending of a shader that
/// is there already stay.
fn put(node: &Node, Spot { stack, index }: Spot, mut shader: Shader) -> Result<Patch, Fault> {
    let first = own(node, stack);
    let mut paints = match stack {
        Stack::Fill => node.appearance.fills.clone(),
        Stack::Stroke if node.stroke.is_none() => {
            return Err(Fault::invalid(
                "the layer has no stroke; give it one with a width first",
            ));
        }
        Stack::Stroke => node.appearance.stroke.paints.clone(),
        Stack::Effect => return put_effect(node, index, shader),
    };
    let name = if stack == Stack::Fill {
        "fill"
    } else {
        "stroke paint"
    };
    let count = first + paints.len();
    if index > count {
        return Err(no_such(name, index, count));
    }
    let replaces_own = index < first;
    if replaces_own {
        let list = match stack {
            Stack::Fill => "appearance.fills.",
            _ => "appearance.stroke.paints.",
        };
        if node
            .design
            .bindings
            .keys()
            .any(|path| path.starts_with(list))
        {
            return Err(Fault::invalid(format!(
                "variables on this layer follow later paints by position, so replacing {name} 1 would move them; use {name} {} to add the shader",
                count + 1
            )));
        }
        let mix = match stack {
            Stack::Fill => node.appearance.fill,
            _ => node.appearance.stroke.base,
        };
        paints.insert(0, Paint::new(Source::Shader { shader }, mix));
    } else if let Some(paint) = paints.get_mut(index - first) {
        if let Source::Shader { shader: old } = &paint.source {
            shader.mask.clone_from(&old.mask);
        }
        paint.source = Source::Shader { shader };
        paint.pattern = None;
    } else {
        paints.push(Paint::new(Source::Shader { shader }, Mix::default()));
    }
    let mut patch = Patch::new();
    if stack == Stack::Stroke {
        let mut stroke = node.appearance.stroke.clone();
        stroke.paints = paints;
        if replaces_own {
            // A stroke always has a color of its own, so that one is hidden instead.
            stroke.base = Mix {
                visible: false,
                opacity: 0.,
                ..Mix::default()
            };
        }
        patch.insert("appearance".into(), json!({ "stroke": stroke }));
        return Ok(patch);
    }
    let mut look = json!({ "fills": paints });
    if replaces_own {
        look["fill"] = json!(Mix::default());
        patch.insert("fill".into(), Value::Null);
        let bindings: Patch = node
            .design
            .bindings
            .keys()
            .filter(|path| *path == "fill" || path.starts_with("fill."))
            .map(|path| (path.clone(), Value::Null))
            .collect();
        if !bindings.is_empty() {
            patch.insert("design".into(), json!({ "bindings": bindings }));
        }
    }
    patch.insert("appearance".into(), look);
    Ok(patch)
}

fn put_effect(node: &Node, index: usize, mut shader: Shader) -> Result<Patch, Fault> {
    let mut effects = node.effect_list();
    let count = effects.len();
    if index > count {
        return Err(no_such("effect", index, count));
    }
    let follows =
        |path: &String| path.starts_with("appearance.effects.") || path.starts_with("shadow.");
    if index < own(node, Stack::Effect) && node.design.bindings.keys().any(follows) {
        return Err(Fault::invalid(format!(
            "variables on this layer follow its effects by position, so replacing effect 1 would move them; use effect {} to add the shader",
            count + 1
        )));
    }
    if let Some(effect) = effects.get_mut(index) {
        if let EffectKind::Shader(old) = &effect.kind {
            shader.mask.clone_from(&old.mask);
            shader.opacity = old.opacity;
            shader.blend = old.blend;
        }
        effect.kind = EffectKind::Shader(shader);
    } else {
        effects.push(Effect {
            visible: true,
            kind: EffectKind::Shader(shader),
        });
    }
    Ok(effects_patch(effects))
}

fn hide(node: &mut Node, Spot { stack, index }: Spot) {
    let first = own(node, stack);
    let Some(at) = index.checked_sub(first) else {
        return;
    };
    let look = &mut node.appearance;
    let visible = match stack {
        Stack::Fill => look.fills.get_mut(at).map(|paint| &mut paint.visible),
        Stack::Stroke => look
            .stroke
            .paints
            .get_mut(at)
            .map(|paint| &mut paint.visible),
        Stack::Effect => look.effects.get_mut(at).map(|effect| &mut effect.visible),
    };
    if let Some(visible) = visible {
        *visible = false;
    }
}

fn scene(document: &Document, page: &str) -> Result<Scene, String> {
    Ok(ink_scene::resolve(&document.page_view(page)?))
}

/// One moment with and without the shader, as straight RGBA rows.
struct Shot {
    at_ms: f64,
    reach: Rect,
    with: Vec<u8>,
    without: Vec<u8>,
}

/// `None` when none of the layers is on the page with an area. `one_if_still` takes a single frame
/// when nothing on the page moves.
fn prove(
    document: &Document,
    page: &str,
    spots: &[(String, Spot)],
    moments: &[f64],
    one_if_still: bool,
) -> Result<Option<ShaderProof>, String> {
    // Entries are counted before any of them is hidden, and hiding moves none.
    let mut bare = document.clone();
    for (id, spot) in spots {
        if let Some(node) = bare.nodes.get_mut(id) {
            hide(node, *spot);
        }
    }
    let with = scene(document, page)?;
    let without = scene(&bare, page)?;
    let moments = if one_if_still && !with.has_motion() {
        &moments[..1]
    } else {
        moments
    };
    let ids: BTreeSet<_> = spots.iter().map(|(id, _)| id.as_str()).collect();
    let mut played = Vec::new();
    for ms in moments {
        let (with, without) = (with.at(*ms), without.at(*ms));
        let reach = ids
            .iter()
            .filter_map(|id| with.get(id).map(|item| item.reach))
            .filter(|reach| reach.width > 0. && reach.height > 0.)
            .reduce(union);
        let Some(reach) = reach else {
            return Ok(None);
        };
        played.push((*ms, reach, with, without));
    }
    let Some(area) = played.iter().map(|(_, reach, ..)| *reach).reduce(union) else {
        return Ok(None);
    };
    // Enough of the page around the layer to judge it against, also for a thin one.
    let margin = (area.width.max(area.height) * 0.08).max(8.);
    let area = Rect {
        x: area.x - margin,
        y: area.y - margin,
        width: area.width + margin * 2.,
        height: area.height + margin * 2.,
    };
    let scale = (CELL / area.width.max(area.height)).min(2.);
    let pixels = |side: f32| (f64::from(side) * f64::from(scale)).round() as usize;
    let size = [pixels(area.width), pixels(area.height)];
    let draw = |scene: &Scene| {
        let rows = ink_scene::raster(document, scene, area, scale)?;
        if rows.len() == size[0] * size[1] * 4 {
            Ok(rows)
        } else {
            Err("the preview has an unexpected size".to_owned())
        }
    };
    let mut shots = Vec::new();
    for (at_ms, reach, with, without) in played {
        shots.push(Shot {
            at_ms,
            reach,
            with: draw(&with)?,
            without: draw(&without)?,
        });
    }

    let mut frames: Vec<ProofFrame> = Vec::new();
    let mut looks = Vec::new();
    for (index, shot) in shots.iter().enumerate() {
        let before = index.checked_sub(1).map(|before| &shots[before]);
        let seen = Seen::new(shot, before, area, scale, size);
        frames.push(ProofFrame {
            at_ms: shot.at_ms,
            png: encode(&shot.with, size)?.into(),
            changed: seen.share(seen.changed),
            moved: before.map(|_| seen.share(seen.moved)),
            light: seen.light(),
        });
        looks.push(seen);
    }
    let animated = spots.iter().any(|(id, spot)| {
        let node = document.nodes.get(id);
        let all = node.map(shaders).unwrap_or_default();
        let own = all.into_iter().find(|(place, _)| place == spot);
        own.is_some_and(|(_, shader)| {
            ink_scene::check_shader(shader).is_ok_and(|program| program.animated())
        })
    });
    let findings = judge(&frames, &looks, animated);
    let (sheet, cells) = sheet(&shots, size)?;
    Ok(Some(ShaderProof {
        frames,
        findings,
        sheet: sheet.into(),
        bounds: area,
        scale,
        cells,
    }))
}

fn differs(a: &[u8], b: &[u8]) -> bool {
    a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > NEAR)
}

/// What the pixels of the layer show at one moment.
struct Seen {
    all: usize,
    changed: usize,
    moved: usize,
    clipped: usize,
    colors: Vec<[u8; 3]>,
    /// Darkest, sum and lightest.
    luma: [f64; 3],
}

impl Seen {
    fn new(shot: &Shot, before: Option<&Shot>, area: Rect, scale: f32, size: [usize; 2]) -> Self {
        let mut seen = Self {
            all: 0,
            changed: 0,
            moved: 0,
            clipped: 0,
            colors: Vec::new(),
            luma: [1., 0., 0.],
        };
        let span = |from: f32, length: f32, most: usize| {
            let start = (from * scale).floor().max(0.) as usize;
            let end = ((from + length) * scale).ceil().max(0.) as usize;
            start.min(most)..end.min(most)
        };
        let reach = shot.reach;
        for y in span(reach.y - area.y, reach.height, size[1]) {
            for x in span(reach.x - area.x, reach.width, size[0]) {
                let at = (y * size[0] + x) * 4;
                let at = at..at + 4;
                let (with, without) = (&shot.with[at.clone()], &shot.without[at.clone()]);
                seen.all += 1;
                if let Some(before) = before
                    && differs(with, &before.with[at.clone()])
                    && !differs(without, &before.without[at])
                {
                    seen.moved += 1;
                }
                if differs(with, without) {
                    seen.add([with[0], with[1], with[2]]);
                }
            }
        }
        seen
    }

    fn add(&mut self, color: [u8; 3]) {
        self.changed += 1;
        self.colors.push(color);
        let black = color.iter().all(|value| *value <= NEAR);
        let white = color.iter().all(|value| *value >= 255 - NEAR);
        self.clipped += usize::from(black || white);
        let [r, g, b] = color.map(f64::from);
        let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.;
        self.luma = [
            self.luma[0].min(luma),
            self.luma[1] + luma,
            self.luma[2].max(luma),
        ];
    }

    fn share(&self, part: usize) -> f32 {
        part as f32 / self.all.max(1) as f32
    }

    fn light(&self) -> [f32; 3] {
        if self.changed == 0 {
            return [0.; 3];
        }
        let [low, sum, high] = self.luma;
        [low, sum / self.changed as f64, high].map(|value| value as f32)
    }

    fn is_flat(&self) -> bool {
        if self.changed < ENOUGH {
            return false;
        }
        let middle: [u8; 3] = std::array::from_fn(|lane| {
            let mut values: Vec<_> = self.colors.iter().map(|color| color[lane]).collect();
            let half = values.len() / 2;
            *values.select_nth_unstable(half).1
        });
        let near = self.colors.iter().filter(|color| !differs(*color, &middle));
        near.count() as f32 >= self.changed as f32 * FLAT
    }

    fn is_clipped(&self) -> bool {
        self.changed >= ENOUGH && self.clipped as f32 >= self.changed as f32 * CLIPPED
    }
}

fn judge(frames: &[ProofFrame], looks: &[Seen], animated: bool) -> Vec<Finding> {
    let blank: Vec<_> = frames
        .iter()
        .filter(|frame| frame.changed < TRACE)
        .map(|frame| frame.at_ms)
        .collect();
    if blank.len() == frames.len() {
        return vec![Finding::Unseen];
    }
    let mut findings = Vec::new();
    if !blank.is_empty() {
        findings.push(Finding::Blank(blank));
    }
    let mut steps = frames.iter().filter_map(|frame| frame.moved).peekable();
    if animated && steps.peek().is_some() && steps.all(|moved| moved == 0.) {
        findings.push(Finding::Still);
    }
    let shown = frames.iter().zip(looks);
    let shown: Vec<_> = shown.filter(|(frame, _)| frame.changed >= TRACE).collect();
    if shown.iter().all(|(_, look)| look.is_flat()) {
        findings.push(Finding::Flat);
    }
    let clipped: Vec<_> = shown
        .iter()
        .filter(|(_, look)| look.is_clipped())
        .map(|(frame, _)| frame.at_ms)
        .collect();
    if !clipped.is_empty() {
        findings.push(Finding::Clipped(clipped));
    }
    findings
}

fn encode(rgba: &[u8], [width, height]: [usize; 2]) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(rgba, width as u32, height as u32, ExtendedColorType::Rgba8)
        .map_err(|error| error.to_string())?;
    Ok(png)
}

const GAP: usize = 16;
const LABEL: usize = 28;

/// Lays the pictures out in rows with their moments under them. The pixels are copied, not drawn
/// again, so they are the ones that were measured.
fn sheet(shots: &[Shot], [width, height]: [usize; 2]) -> Result<(Vec<u8>, Vec<[u32; 4]>), String> {
    let Some(first) = shots.first() else {
        return Err("there is nothing to put on the sheet".into());
    };
    let without = ("Without".to_owned(), &first.without);
    let shown = shots.iter().map(|shot| (seconds(shot.at_ms), &shot.with));
    let pictures: Vec<_> = std::iter::once(without).chain(shown).collect();
    let columns = match pictures.len() {
        2 | 4 => 2,
        _ => 3,
    };
    let column = width.max(80);
    let rows = pictures.len().div_ceil(columns);
    let size = [
        GAP + (column + GAP) * columns,
        GAP + (height + LABEL + GAP) * rows,
    ];

    let mut page = Document::default();
    let mut add = |node: Node| {
        page.roots.push(node.id.clone());
        page.nodes.insert(node.id.clone(), node);
    };
    let solid = |color: &str| {
        Some(Fill::Solid {
            color: color.into(),
        })
    };
    add(Node {
        id: "paper".into(),
        width: size[0] as f32,
        height: size[1] as f32,
        fill: solid("#F4F4F2"),
        ..Node::default()
    });
    let mut cells = Vec::new();
    for (index, (label, _)) in pictures.iter().enumerate() {
        let x = GAP + (column + GAP) * (index % columns);
        let y = GAP + (height + LABEL + GAP) * (index / columns);
        cells.push([x, y, width, height]);
        add(Node {
            id: format!("label-{index}"),
            kind: Kind::Text,
            text: label.clone(),
            x: x as f32,
            y: (y + height + 6) as f32,
            width: column as f32,
            height: 20.,
            font_family: "Inter".into(),
            font_size: 16.,
            fill: solid("#1F2023"),
            ..Node::default()
        });
    }
    let area = Rect {
        x: 0.,
        y: 0.,
        width: size[0] as f32,
        height: size[1] as f32,
    };
    let mut rgba = ink_scene::raster(&page, &ink_scene::resolve(&page), area, 1.)?;
    if rgba.len() != size[0] * size[1] * 4 {
        return Err("the contact sheet has an unexpected size".into());
    }
    for ([left, top, ..], (_, picture)) in cells.iter().zip(&pictures) {
        for y in 0..height {
            for x in 0..width {
                let from = (y * width + x) * 4;
                let to = ((top + y) * size[0] + left + x) * 4;
                let alpha = u32::from(picture[from + 3]);
                // A checkerboard shows where the page itself is empty.
                let paper = if (x / 8 + y / 8) % 2 == 0 { 255 } else { 226 };
                for lane in 0..3 {
                    let color = u32::from(picture[from + lane]);
                    let mixed = (color * alpha + paper * (255 - alpha) + 127) / 255;
                    rgba[to + lane] = mixed as u8;
                }
                rgba[to + 3] = 255;
            }
        }
    }
    let cells = cells.into_iter().map(|cell| cell.map(|v| v as u32));
    Ok((encode(&rgba, size)?, cells.collect()))
}
