//! Lottie files. Layers stay layers, with vector shapes and the author's own keys and curves
//! wherever Lottie has them. The rest becomes pictures, which still move by those keys.
//!
//! What a frame shows always comes from `Scene::at`. A track is only written as it was made when
//! that gives the same values, so a kind of motion this doesn't know can't come out wrong.

mod keys;
mod pictures;
mod shapes;

use super::{
    FilmError, FilmLimits, Guard, Scratch,
    clock::Clock,
    footage::Footage,
    frames::{Reel, Stage},
    scratch::too_large,
};
use crate::{Scene, boolean, export::label};
use ink_model::{Blend, Document, Open, Rect};
use keys::{Form, Guide, Samples, fixed, property};
use pictures::{Picture, Sequence, alone, too_many};
use serde_json::{Value, json};
use shapes::{Need, Shapes, blend, clips, frame_mask, need, plays, recipe};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
    sync::Arc,
};

/// Files are read into memory by everything that plays them.
const MOST_BYTES: u64 = 256 * 1024 * 1024;
/// Numbers kept of layers that change shape. Past this they become pictures.
const MOST_NUMBERS: usize = 40_000_000;
/// Pictures a second for what has to be drawn.
const PICTURE_FPS: u32 = 30;
/// Moments looked at to find how much room a layer needs.
const LOOKS: u32 = 60;

pub(super) struct Job<'a> {
    pub document: &'a Document,
    pub scene: &'a Scene,
    pub stage: &'a Stage,
    pub clock: &'a Clock,
    pub limits: &'a FilmLimits,
    pub guard: &'a Guard,
    pub tool: Option<&'a Path>,
    pub progress: &'a (dyn Fn(u32, u32) + Sync),
}

/// Where a layer is on one frame, in the space of its parent.
#[derive(Clone, Copy)]
struct Place {
    middle: [f32; 2],
    half: [f32; 2],
    turn: f32,
    scale: [f32; 2],
    opacity: f32,
}

impl Place {
    fn of(scene: &Scene, index: usize) -> Self {
        let item = &scene.items[index];
        let half = [item.local.width / 2., item.local.height / 2.];
        let around = item.parent_index.map(|parent| scene.items[parent].world);
        let back = around.unwrap_or_default().invert().unwrap_or_default();
        let own = back.pre_concat(item.world);
        let scale = (own.sx * own.sy - own.kx * own.ky).abs().sqrt();
        let side = |flipped: bool| if flipped { -scale } else { scale };
        Self {
            middle: [item.local.x + half[0], item.local.y + half[1]],
            half,
            turn: item.node.rotation,
            scale: [side(item.node.flip_x), side(item.node.flip_y)],
            opacity: item.node.opacity,
        }
    }
}

pub(super) fn write(
    job: &Job,
    file: &Scratch,
    warnings: &mut Vec<String>,
) -> Result<(), FilmError> {
    let most = job.limits.bytes.min(MOST_BYTES);
    let mut writer = Writer::survey(job)?;
    let layers = writer.main()?;
    let Writer {
        pictures,
        mut assets,
        ..
    } = writer;
    for picture in &pictures {
        let what = match (picture.layer, picture.moves) {
            (None, _) => {
                warnings.push(
                    "Everything became images, because something here blends with what is behind it"
                        .into(),
                );
                continue;
            }
            (_, false) => "became an image, because Lottie can’t describe how it looks",
            (_, true) => "became a series of images, because Lottie can’t describe what changes",
        };
        let index = picture.layer.map_or(0, |(index, _)| index);
        warnings.push(format!("{}: {what}", label(&job.scene.items[index])));
    }
    draw(job, &pictures, &mut assets, most, warnings)?;
    (job.progress)(job.clock.frames, job.clock.frames);

    let [width, height] = job.stage.size;
    let mut movie = json!({
        "v": "5.7.0",
        "fr": job.clock.fps,
        "ip": 0,
        "op": job.clock.frames,
        "w": width,
        "h": height,
        "nm": job.document.name,
        "ddd": 0,
        "layers": layers,
        "markers": [],
        "meta": { "g": "Ink" },
    });
    // The images in it are too large to copy.
    movie["assets"] = Value::Array(assets);
    let failed = |error: io::Error| FilmError::Failed(format!("Could not write: {error}"));
    let mut out = BufWriter::new(File::create(file.path()).map_err(failed)?);
    write_json(&movie, &mut out).map_err(failed)?;
    out.flush().map_err(failed)?;
    file.check_size(most)
}

/// Some players skip what comes before the type of a shape, so that has to be first.
fn write_json(value: &Value, out: &mut impl Write) -> io::Result<()> {
    match value {
        Value::Object(fields) => {
            out.write_all(b"{")?;
            let first = fields.get_key_value("ty").into_iter();
            let rest = fields.iter().filter(|(name, _)| *name != "ty");
            for (index, (name, value)) in first.chain(rest).enumerate() {
                if index > 0 {
                    out.write_all(b",")?;
                }
                serde_json::to_writer(&mut *out, name)?;
                out.write_all(b":")?;
                write_json(value, out)?;
            }
            out.write_all(b"}")
        }
        Value::Array(values) => {
            out.write_all(b"[")?;
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.write_all(b",")?;
                }
                write_json(value, out)?;
            }
            out.write_all(b"]")
        }
        value => Ok(serde_json::to_writer(out, value)?),
    }
}

fn draw(
    job: &Job,
    pictures: &[Picture],
    assets: &mut Vec<Value>,
    most: u64,
    warnings: &mut Vec<String>,
) -> Result<(), FilmError> {
    let mut bytes = 0;
    let mut count = |size: usize| {
        bytes += size as u64;
        if bytes > most {
            Err(too_large(most))
        } else {
            Ok(())
        }
    };
    let first = job.scene.at(job.clock.start);
    for picture in pictures.iter().filter(|picture| !picture.moves) {
        job.guard.check()?;
        let source = picture.draw(&first, job.stage)?;
        count(source.len())?;
        assets.push(picture.asset(&picture.id, source));
    }
    let moving: Vec<_> = pictures.iter().filter(|picture| picture.moves).collect();
    if moving.is_empty() {
        return Ok(());
    }
    let step = job.clock.fps.div_ceil(PICTURE_FPS);
    let total = job.clock.frames;
    let pixels = moving.iter().map(|picture| picture.pixels()).sum::<u64>();
    too_many(pixels * u64::from(total.div_ceil(step)), job.limits.pixels)?;
    if step > 1 {
        warnings.push(format!(
            "The images change {} times a second. Everything else moves smoothly between them",
            job.clock.fps / step
        ));
    }
    let mut footage = Footage::open(
        job.document,
        job.scene,
        job.tool,
        job.clock,
        step,
        job.guard,
        warnings,
    )?;
    let mut reel = Reel {
        scene: job.scene,
        footage: &mut footage,
        clock: job.clock,
        guard: job.guard,
        pixels,
    };
    let mut sequences: Vec<_> = moving.iter().map(|_| Sequence::new()).collect();
    reel.run(
        step,
        |scene| {
            let drawn = moving.iter().map(|picture| picture.draw(scene, job.stage));
            drawn.collect::<Result<Vec<_>, _>>()
        },
        |frame, sources| {
            for (sequence, source) in sequences.iter_mut().zip(sources) {
                count(sequence.add(frame, source))?;
            }
            (job.progress)((frame + step).min(total), total);
            Ok(())
        },
    )?;
    footage.report(warnings);
    for (sequence, picture) in sequences.into_iter().zip(moving) {
        sequence.write(picture, total, assets);
    }
    Ok(())
}

struct Writer<'a> {
    job: &'a Job<'a>,
    /// The scene on the first frame, for everything that never changes.
    first: Scene,
    needs: Vec<Need>,
    /// Whether something in a layer, or the layer's own look, changes.
    stirs: Vec<bool>,
    /// Whether what a layer paints itself changes in a way that is not a track here.
    flickers: Vec<bool>,
    places: HashMap<usize, Vec<Place>>,
    looks: HashMap<usize, Shapes>,
    areas: HashMap<usize, Rect>,
    pictures: Vec<Picture>,
    assets: Vec<Value>,
    count: usize,
}

/// Where a layer is, which its own Lottie layer says and not its shapes.
fn is_place(property: &str) -> bool {
    matches!(
        property,
        "x" | "y" | "rotation" | "scale" | "opacity" | "along"
    )
}

impl<'a> Writer<'a> {
    fn survey(job: &'a Job<'a>) -> Result<Self, FilmError> {
        let scene = job.scene;
        let count = scene.items.len();
        let first = scene.at(job.clock.start);
        let mut moves = vec![false; count];
        let mut reshapes = vec![false; count];
        let mut scales = vec![false; count];
        let mut fades = vec![false; count];
        for (index, item) in scene.items.iter().enumerate() {
            let animations = item.node.design.motion.values().filter_map(Open::known);
            for track in animations.flat_map(|animation| &animation.tracks) {
                let property = track.property.as_str();
                moves[index] = true;
                reshapes[index] |= !is_place(property);
                scales[index] |= property == "scale";
                fades[index] |= property == "opacity";
            }
        }
        // The outline of a boolean group comes from the layers in it.
        for index in (0..count).rev() {
            if scene.items[index].node.is_boolean() {
                let mut members = boolean::members(&scene.items, index);
                reshapes[index] |= members.any(|at| moves[at] || reshapes[at]);
            }
        }
        let mut needs: Vec<_> = first.items.iter().map(|item| need(&first, item)).collect();
        let mut flickers: Vec<_> = scene.items.iter().map(|item| plays(scene, item)).collect();
        let mut places: HashMap<usize, Vec<Place>> = HashMap::new();
        let mut looks: HashMap<usize, Shapes> = HashMap::new();
        for index in 0..count {
            if moves[index] || reshapes[index] {
                places.insert(index, Vec::new());
            }
            if reshapes[index] {
                if clips(&scene.items[index]) {
                    needs[index] = needs[index].max(Need::Whole);
                }
                if let Some(recipe) = recipe(&first.items[index]) {
                    looks.insert(index, Shapes::new(recipe));
                }
            }
        }
        let mut numbers = 0;
        let frames = if places.is_empty() {
            0
        } else {
            job.clock.frames
        };
        for frame in 0..frames {
            job.guard.check()?;
            let now = scene.at(job.clock.ms(frame));
            for (index, all) in &mut places {
                let mut place = Place::of(&now, *index);
                // Something shrunk to nothing is hidden instead, at its own size.
                if scales[*index] && place.opacity == 0. && scene.items[*index].node.opacity > 0. {
                    place.scale = [0.; 2];
                    if !fades[*index] {
                        place.opacity = scene.items[*index].node.opacity;
                    }
                }
                all.push(place);
                if !reshapes[*index] {
                    continue;
                }
                let item = &now.items[*index];
                needs[*index] = needs[*index].max(need(&now, item));
                let known = looks.get_mut(index);
                let found = known
                    .zip(recipe(item))
                    .filter(|(known, now)| known.matches(now));
                if let Some((known, now)) = found {
                    numbers += now.count();
                    known.add(now.numbers());
                }
                if numbers > MOST_NUMBERS {
                    looks.clear();
                }
            }
            if numbers > MOST_NUMBERS {
                numbers = 0;
            }
        }
        for index in (0..count).filter(|index| reshapes[*index]) {
            let is_known = looks
                .get(&index)
                .is_some_and(|look| look.frames() == frames);
            if needs[index] == Need::Shapes && !is_known {
                needs[index] = Need::Own;
            }
            if needs[index] == Need::Own && clips(&scene.items[index]) {
                needs[index] = Need::Whole;
            }
            flickers[index] |= needs[index] > Need::Shapes;
        }
        let mut stirs = flickers.clone();
        for index in (0..count).rev() {
            stirs[index] |= reshapes[index];
            if let Some(parent) = scene.items[index].parent_index {
                stirs[parent] |= stirs[index] || moves[index];
            }
        }
        let mut writer = Self {
            job,
            first,
            needs,
            stirs,
            flickers,
            places,
            looks,
            areas: HashMap::new(),
            pictures: Vec::new(),
            assets: Vec::new(),
            count: 0,
        };
        writer.find_areas()?;
        Ok(writer)
    }

    fn is_shown(&self, index: usize) -> bool {
        let item = &self.first.items[index];
        // A track can bring back a layer that starts clear.
        item.node.visible && (item.node.opacity > 0. || self.places.contains_key(&index))
    }

    /// Whether a layer with others in it has to be put together before it is placed.
    fn is_isolated(&self, index: usize) -> bool {
        let item = &self.first.items[index];
        let fades = match self.places.get(&index) {
            Some(places) => places.iter().any(|place| place.opacity < 1.),
            None => item.node.opacity < 1.,
        };
        !item.children.is_empty() && (fades || item.node.appearance.blend != Blend::Normal)
    }

    fn is_page(&self) -> bool {
        let mut left = self.job.stage.roots.clone();
        while let Some(index) = left.pop() {
            if !self.is_shown(index) {
                continue;
            }
            if self.needs[index] == Need::Page {
                return true;
            }
            left.extend(&self.first.items[index].children);
        }
        false
    }

    /// The room that pictures and isolated layers need, in their own space, over all frames.
    fn find_areas(&mut self) -> Result<(), FilmError> {
        if self.is_page() {
            return Ok(());
        }
        // The layer, whether what is in it counts, and whether it changes.
        let mut wanted = Vec::new();
        let mut left = self.job.stage.roots.clone();
        while let Some(index) = left.pop() {
            if !self.is_shown(index) {
                continue;
            }
            match self.needs[index] {
                Need::Whole => {
                    wanted.push((index, true, self.stirs[index]));
                    continue;
                }
                _ if self.is_isolated(index) => wanted.push((index, true, self.stirs[index])),
                Need::Own => wanted.push((index, false, self.flickers[index])),
                _ => {}
            }
            left.extend(&self.first.items[index].children);
        }
        let mut measure = |scene: &Scene, moving: bool| {
            for (index, whole, moves) in &wanted {
                if moving && !moves {
                    continue;
                }
                let Some(alone) = alone(scene, *index, *whole) else {
                    continue;
                };
                let reach = alone.items[0].reach;
                self.areas
                    .entry(*index)
                    .and_modify(|area| *area = crate::geometry::union(*area, reach))
                    .or_insert(reach);
            }
        };
        measure(&self.first, false);
        if wanted.iter().any(|(.., moves)| *moves) {
            for frame in self.job.clock.some(LOOKS) {
                self.job.guard.check()?;
                measure(&self.job.scene.at(self.job.clock.ms(frame)), true);
            }
        }
        Ok(())
    }

    fn next(&mut self, what: &str) -> String {
        self.count += 1;
        format!("{what}-{}", self.count)
    }

    /// The layers of the file, front first.
    fn main(&mut self) -> Result<Vec<Value>, FilmError> {
        let stage = self.job.stage;
        let mut out = Vec::new();
        if let Some([r, g, b]) = stage.background {
            let place = still_place([0., 0.], [1., 1.]);
            let mut layer = self.layer(1, "Background", place, None);
            layer["sw"] = json!(stage.size[0]);
            layer["sh"] = json!(stage.size[1]);
            layer["sc"] = json!(format!("#{r:02x}{g:02x}{b:02x}"));
            out.push(layer);
        }
        if self.is_page() {
            let moves = super::clock::moves(self.job.scene);
            let id = self.next("picture");
            let mut layer = self.layer(
                if moves { 0 } else { 2 },
                "Picture",
                still_place([0., 0.], [1., 1.]),
                None,
            );
            layer["refId"] = json!(id);
            layer["w"] = json!(stage.size[0]);
            layer["h"] = json!(stage.size[1]);
            out.push(layer);
            self.pictures.push(Picture {
                id,
                layer: None,
                area: stage.area,
                scale: stage.scale,
                size: stage.size,
                moves,
            });
            out.reverse();
            return Ok(out);
        }
        let scale = stage.scale * 100.;
        let canvas = json!({
            "a": fixed(json!([keys::n(stage.area.x), keys::n(stage.area.y)])),
            "p": fixed(json!([0, 0])),
            "s": fixed(json!([scale, scale])),
            "r": fixed(0),
            "o": fixed(100),
        });
        let canvas = self.layer(3, "Canvas", canvas, None);
        let canvas_id = canvas["ind"].as_u64();
        out.push(canvas);
        // Layers around the chosen ones only place them.
        let mut around: HashMap<usize, Option<u64>> = HashMap::new();
        for root in stage.roots.clone() {
            let parents = std::iter::successors(self.first.items[root].parent_index, |at| {
                self.first.items[*at].parent_index
            });
            let mut parents: Vec<_> = parents.collect();
            parents.reverse();
            let mut holder = canvas_id;
            for index in parents {
                if let Some(known) = around.get(&index) {
                    holder = *known;
                    continue;
                }
                let mut place = self.place(index, [0., 0.], 1.);
                place["o"] = fixed(100);
                let name = self.name(index);
                let layer = self.layer(3, &name, place, holder);
                holder = layer["ind"].as_u64();
                around.insert(index, holder);
                out.push(layer);
            }
            self.item(&mut out, root, holder)?;
        }
        out.reverse();
        Ok(out)
    }

    fn name(&self, index: usize) -> String {
        label(&self.first.items[index]).to_owned()
    }

    fn layer(&mut self, kind: u8, name: &str, place: Value, parent: Option<u64>) -> Value {
        self.count += 1;
        let mut layer = json!({
            "ddd": 0, "ty": kind, "ind": self.count, "nm": name, "sr": 1, "ks": place, "ao": 0,
            "ip": 0, "op": self.job.clock.frames, "st": 0, "bm": 0,
        });
        if let Some(parent) = parent {
            layer["parent"] = json!(parent);
        }
        layer
    }

    fn guides(&self, index: usize) -> Vec<Guide> {
        let (clock, node) = (self.job.clock, &self.job.scene.items[index].node);
        let animations = node.design.motion.values().filter_map(Open::known);
        let tracks = animations
            .flat_map(|animation| animation.tracks.iter().map(move |track| (animation, track)));
        let pieces = tracks.filter_map(|(animation, track)| keys::pieces(animation, track, clock));
        pieces
            .filter_map(|pieces| Guide::new(pieces, clock.frames))
            .collect()
    }

    /// Where a layer is. `origin` is the point of its own space that its content starts at, with
    /// `scale` units of that content for each of its own.
    fn place(&self, index: usize, origin: [f32; 2], scale: f32) -> Value {
        let still = vec![Place::of(&self.first, index)];
        let all = self.places.get(&index).filter(|all| !all.is_empty());
        let guides = if all.is_some() {
            self.guides(index)
        } else {
            Vec::new()
        };
        let all = all.unwrap_or(&still);
        let track = |values: &dyn Fn(&Place) -> Vec<f32>| {
            let samples: Samples = all.iter().map(|place| Arc::from(values(place))).collect();
            property(&samples, &guides, Form::Numbers)
        };
        let (x, x_moves) = track(&|place| vec![place.middle[0]]);
        let (y, y_moves) = track(&|place| vec![place.middle[1]]);
        let at = if x_moves || y_moves {
            json!({ "s": true, "x": x, "y": y })
        } else {
            fixed(json!([x["k"], y["k"]]))
        };
        let anchor = |place: &Place| {
            [0, 1]
                .map(|axis| (place.half[axis] - origin[axis]) * scale)
                .to_vec()
        };
        json!({
            "a": track(&anchor).0,
            "p": at,
            "s": track(&|place| place.scale.map(|side| side * 100. / scale).to_vec()).0,
            "r": track(&|place| vec![place.turn]).0,
            "o": track(&|place| vec![place.opacity * 100.]).0,
        })
    }

    /// Adds a layer and everything in it, back first.
    fn item(
        &mut self,
        out: &mut Vec<Value>,
        index: usize,
        parent: Option<u64>,
    ) -> Result<(), FilmError> {
        self.job.guard.check()?;
        if !self.is_shown(index) {
            return Ok(());
        }
        let name = self.name(index);
        let item = &self.first.items[index];
        let mode = blend(item.node.appearance.blend);
        let is_leaf = item.children.is_empty();
        if self.needs[index] == Need::Whole || is_leaf && self.needs[index] == Need::Own {
            let whole = self.needs[index] == Need::Whole;
            if let Some(mut layer) = self.picture(index, whole, parent, true) {
                layer["bm"] = json!(mode);
                out.push(layer);
            }
            return Ok(());
        }
        if is_leaf {
            let [fills, mut shapes] = self.shapes(index);
            shapes.extend(fills);
            if !shapes.is_empty() {
                let place = self.place(index, [0., 0.], 1.);
                let mut layer = self.layer(4, &name, place, parent);
                layer["shapes"] = json!(shapes);
                layer["bm"] = json!(mode);
                out.push(layer);
            }
            return Ok(());
        }
        if !self.is_isolated(index) {
            let place = self.place(index, [0., 0.], 1.);
            let layer = self.layer(3, &name, place, parent);
            let holder = layer["ind"].as_u64();
            out.push(layer);
            return self.content(out, index, holder);
        }
        let Some(area) = self.areas.get(&index).copied() else {
            return Ok(());
        };
        // Springs can swing further between the moments that were looked at.
        let area = crate::geometry::grow(area, 2. + area.width.max(area.height) * 0.05);
        let mut inside = Vec::new();
        let shift = still_place([-area.x, -area.y], [1., 1.]);
        let holder = self.layer(3, "Origin", shift, None);
        let holder_id = holder["ind"].as_u64();
        inside.push(holder);
        self.content(&mut inside, index, holder_id)?;
        let id = self.composition(inside);
        let place = self.place(index, [area.x, area.y], 1.);
        let mut layer = self.layer(0, &name, place, parent);
        layer["refId"] = json!(id);
        layer["w"] = json!(area.width.ceil() as u32);
        layer["h"] = json!(area.height.ceil() as u32);
        layer["bm"] = json!(mode);
        out.push(layer);
        Ok(())
    }

    fn composition(&mut self, mut layers: Vec<Value>) -> String {
        let id = self.next("group");
        layers.reverse();
        self.assets.push(json!({ "id": id, "layers": layers }));
        id
    }

    /// What a layer paints and what is in it, in the space of the layer.
    fn content(
        &mut self,
        out: &mut Vec<Value>,
        index: usize,
        parent: Option<u64>,
    ) -> Result<(), FilmError> {
        let name = self.name(index);
        let origin = still_place([0., 0.], [1., 1.]);
        let is_clipping = clips(&self.first.items[index]);
        let mut above = Vec::new();
        if self.needs[index] == Need::Own {
            out.extend(self.picture(index, false, parent, false));
        } else {
            let [mut shapes, strokes] = self.shapes(index);
            if is_clipping {
                above = strokes;
            } else {
                shapes.splice(0..0, strokes);
            }
            if !shapes.is_empty() {
                let mut layer = self.layer(4, &name, origin.clone(), parent);
                layer["shapes"] = json!(shapes);
                out.push(layer);
            }
        }
        let item = &self.first.items[index];
        let children = item.children.clone();
        let cuts = is_clipping && (item.overflows || self.stirs[index]);
        let mask = if cuts { frame_mask(item) } else { None };
        let size = [item.local.width, item.local.height].map(|side| side.ceil().max(1.) as u32);
        if let Some(mask) = mask {
            let mut inside = Vec::new();
            for child in children {
                self.item(&mut inside, child, None)?;
            }
            let id = self.composition(inside);
            let mut layer = self.layer(0, &format!("{name} content"), origin.clone(), parent);
            layer["refId"] = json!(id);
            layer["w"] = json!(size[0]);
            layer["h"] = json!(size[1]);
            layer["hasMask"] = json!(true);
            layer["masksProperties"] = mask;
            out.push(layer);
        } else {
            for child in children {
                self.item(out, child, parent)?;
            }
        }
        if !above.is_empty() {
            let mut layer = self.layer(4, &format!("{name} stroke"), origin, parent);
            layer["shapes"] = json!(above);
            out.push(layer);
        }
        Ok(())
    }

    /// The fills and strokes of a layer, front first.
    fn shapes(&mut self, index: usize) -> [Vec<Value>; 2] {
        if let Some(shapes) = self.looks.remove(&index) {
            return shapes.write(&self.guides(index));
        }
        let recipe = recipe(&self.first.items[index]);
        recipe.map_or_else(Default::default, |recipe| Shapes::new(recipe).write(&[]))
    }

    /// A layer that shows a picture of another. With `placed`, it also moves like that one.
    fn picture(
        &mut self,
        index: usize,
        whole: bool,
        parent: Option<u64>,
        placed: bool,
    ) -> Option<Value> {
        let area = self.areas.get(&index).copied();
        let area = area.filter(|area| area.width > 0. && area.height > 0.)?;
        // An isolated layer was measured with everything in it, which is only more room.
        let moves = if whole {
            self.stirs[index]
        } else {
            self.flickers[index]
        };
        let area = if moves {
            crate::geometry::grow(area, 1.)
        } else {
            area
        };
        let id = self.next("picture");
        let scale = self.job.stage.scale;
        let picture = Picture::new(id.clone(), (index, whole), area, scale, moves);
        let (origin, scale) = ([picture.area.x, picture.area.y], picture.scale);
        let place = if placed {
            self.place(index, origin, scale)
        } else {
            still_place(origin, [1. / scale; 2])
        };
        let name = self.name(index);
        let mut layer = self.layer(if moves { 0 } else { 2 }, &name, place, parent);
        layer["refId"] = json!(id);
        if moves {
            layer["w"] = json!(picture.size[0]);
            layer["h"] = json!(picture.size[1]);
        }
        self.pictures.push(picture);
        Some(layer)
    }
}

/// A place that never changes, for content that starts at its own origin.
fn still_place(at: [f32; 2], scale: [f32; 2]) -> Value {
    json!({
        "a": fixed(json!([0, 0])),
        "p": fixed(json!(at.map(keys::n))),
        "s": fixed(json!(scale.map(|side| keys::n(side * 100.)))),
        "r": fixed(0),
        "o": fixed(100),
    })
}
