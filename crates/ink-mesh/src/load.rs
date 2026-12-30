//! Reads GLB files. Everything is counted before memory is set aside for it, since a file can come
//! from anyone.

use crate::pose::{Action, Channel, Clip, Ease, Joint, Stand, Values};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Quat, Vec3};
use gltf::{
    Accessor, Document, Gltf, Node,
    accessor::{DataType, Dimensions},
    animation::{Interpolation, Property, util::ReadOutputs},
    image::Source,
    json::{Root, validation::Checked},
    material::AlphaMode,
    mesh::Mode,
};
use image::{ImageFormat, ImageReader, Limits};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
};

const MOST_BYTES: usize = 64 << 20;
const MOST_VERTICES: usize = 2_000_000;
const MOST_INDICES: usize = 6_000_000;
const MOST_NODES: usize = 4096;
/// Every part is drawn on its own, once for each direction light comes from.
const MOST_PARTS: usize = 8192;
const MOST_DEPTH: usize = 64;
const MOST_MATERIALS: usize = 256;
const MOST_TEXTURE_SIDE: u32 = 8192;
const LONGEST_NAME: usize = 200;
const MOST_CLIPS: usize = 256;
/// Keys in all clips together.
const MOST_KEYS: usize = 2_000_000;
/// What comes before the description in a file.
const HEADERS: usize = 20;
/// Pixels in all textures together.
const MOST_TEXELS: u64 = 64 << 20;

const DAMAGED: &str = "The model file is damaged";
const SOME_CLIPS: &str = "some animations";
const LINKED: &str = "The model links to other files. Export it as one GLB";

/// Extensions that only refine how a material looks, and how a person hears about each.
const REFINEMENTS: &[(&str, &str)] = &[
    ("KHR_materials_transmission", "glass"),
    ("KHR_materials_volume", "glass"),
    ("KHR_materials_clearcoat", "clear coat"),
    ("KHR_materials_sheen", "sheen"),
    ("KHR_materials_iridescence", "iridescence"),
    ("KHR_materials_anisotropy", "brushed metal"),
    ("KHR_materials_specular", "specular color"),
    ("KHR_materials_emissive_strength", "bright glow"),
    ("KHR_materials_unlit", "unlit materials"),
    ("KHR_texture_transform", "moved or tiled textures"),
];

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub at: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// Triangles with one material, placed in the scene.
#[derive(Debug)]
pub(crate) struct Part {
    pub indices: std::ops::Range<u32>,
    pub material: usize,
    pub place: Mat4,
    /// The object it belongs to, and the box around it there.
    pub joint: usize,
    pub bounds: Bounds,
}

/// What a person or a program calls a material by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    /// The `ink_id` it has from Blender, which stays when it is renamed, or else its name.
    pub id: String,
    pub name: String,
    /// Whether its surfaces say which part of a picture goes where.
    pub is_mapped: bool,
}

#[derive(Debug)]
pub(crate) struct Material {
    /// `None` for one that no surface has or that nothing can be called by.
    pub slot: Option<Slot>,
    pub color: [f32; 4],
    pub emissive: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    /// Pixels below this alpha are holes.
    pub cutoff: f32,
    pub color_map: Option<usize>,
    pub surface_map: Option<usize>,
    pub emissive_map: Option<usize>,
}

/// Straight RGBA rows.
#[derive(Debug)]
pub(crate) struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The box around a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Bounds {
    /// `None` without any points.
    pub(crate) fn around(points: impl Iterator<Item = Vec3>) -> Option<Self> {
        let (min, max) = points.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(min, max), at| {
            (min.min(at), max.max(at))
        });
        min.cmple(max).all().then(|| Self {
            min: min.into(),
            max: max.into(),
        })
    }

    /// Whether there is anything to look at in the box.
    pub(crate) fn is_solid(&self) -> bool {
        let size = Vec3::from(self.max) - Vec3::from(self.min);
        size.is_finite() && size.max_element() > 0.
    }

    pub(crate) fn middle(&self) -> Vec3 {
        (Vec3::from(self.min) + Vec3::from(self.max)) / 2.
    }

    pub(crate) fn radius(&self) -> f32 {
        Vec3::from(self.min).distance(Vec3::from(self.max)) / 2.
    }

    pub(crate) fn corners(&self) -> [Vec3; 8] {
        let pick = |index: usize, axis: usize| match index >> axis & 1 {
            0 => self.min[axis],
            _ => self.max[axis],
        };
        std::array::from_fn(|i| Vec3::new(pick(i, 0), pick(i, 1), pick(i, 2)))
    }
}

/// A model that is ready to draw.
#[derive(Debug)]
pub struct Model {
    pub(crate) digest: u64,
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) parts: Vec<Part>,
    pub(crate) materials: Vec<Material>,
    /// By image in the file. Those that no material uses stay out of memory.
    pub(crate) textures: Vec<Option<Texture>>,
    pub(crate) joints: Vec<Joint>,
    pub(crate) actions: Vec<Action>,
    bounds: Bounds,
    missing: Vec<&'static str>,
}

impl Model {
    pub fn read(glb: &[u8]) -> Result<Self, String> {
        if glb.len() > MOST_BYTES {
            return Err("Choose a model up to 64 MB".into());
        }
        if !glb.starts_with(b"glTF") {
            return Err("Ink can use GLB models. Export as glTF Binary".into());
        }
        // The parser counts on a length that holds at least the header.
        if word(glb, 8).is_none_or(|length| length < 12) {
            return Err(DAMAGED.into());
        }
        let failed = |error| format!("Can’t read the model: {error}");
        let Gltf { document, blob } = Gltf::from_slice_without_validation(glb).map_err(failed)?;
        let mut json = document.into_json();
        check_references(&json)?;
        let has_sound_clips = has_sound_clips(&json);
        if !has_sound_clips {
            json.animations.clear();
        }
        let mut slots = named(&json).into_iter();
        let file = Gltf {
            document: Document::from_json(json).map_err(failed)?,
            blob,
        };
        let has_links = file.buffers().any(|buffer| {
            matches!(buffer.source(), gltf::buffer::Source::Uri(_)) || buffer.index() > 0
        });
        if has_links {
            return Err(LINKED.into());
        }
        let data = file.blob.as_deref().unwrap_or_default();
        if file.buffers().any(|buffer| buffer.length() > data.len()) {
            return Err("The model file is cut short".into());
        }
        if file.nodes().len() > MOST_NODES || file.materials().len() >= MOST_MATERIALS {
            return Err("The model has too many objects or materials".into());
        }
        let mut reading = Reading {
            data,
            vertices: vec![],
            indices: vec![],
            parts: vec![],
            seen: BTreeMap::new(),
            joints: vec![],
            missing: BTreeSet::new(),
            fallback: file.materials().len(),
        };
        let scene = file.default_scene().or_else(|| file.scenes().next());
        for node in scene.ok_or("The model is empty")?.nodes() {
            reading.node(&node, None, Mat4::IDENTITY, 0)?;
        }
        for name in file.extensions_used() {
            let known = REFINEMENTS.iter().find(|(known, _)| *known == name);
            reading.missing.extend(known.map(|(_, label)| *label));
        }
        let actions = reading.actions(&file);
        if !has_sound_clips {
            reading.missing.insert(SOME_CLIPS);
        }
        let materials = file.materials().map(|material| {
            if material.normal_texture().is_some() {
                reading.missing.insert("normal maps");
            }
            if material.alpha_mode() == AlphaMode::Blend {
                reading.missing.insert("see-through materials");
            }
            let surface = material.pbr_metallic_roughness();
            let mut map = |info: Option<gltf::texture::Info>| {
                let info = info?;
                if info.tex_coord() > 0 {
                    reading.missing.insert("second UV maps");
                }
                Some(info.texture().source().index())
            };
            Material {
                slot: slots.next().flatten(),
                color: surface.base_color_factor(),
                emissive: material.emissive_factor(),
                metallic: surface.metallic_factor(),
                roughness: surface.roughness_factor(),
                cutoff: match material.alpha_mode() {
                    AlphaMode::Mask => material.alpha_cutoff().unwrap_or(0.5),
                    _ => 0.,
                },
                color_map: map(surface.base_color_texture()),
                surface_map: map(surface.metallic_roughness_texture()),
                emissive_map: map(material.emissive_texture()),
            }
        });
        let mut materials: Vec<_> = materials.collect();
        materials.push(Material {
            slot: None,
            color: [0.8, 0.8, 0.8, 1.],
            emissive: [0.; 3],
            metallic: 0.,
            roughness: 0.5,
            cutoff: 0.,
            color_map: None,
            surface_map: None,
            emissive_map: None,
        });
        let textures = textures(&file, data, &materials)?;
        let bounds = reading
            .bounds()
            .ok_or("The model has no surfaces to draw")?;
        let mut hash = DefaultHasher::new();
        glb.hash(&mut hash);
        Ok(Self {
            digest: hash.finish(),
            vertices: reading.vertices,
            indices: reading.indices,
            parts: reading.parts,
            materials,
            textures,
            joints: reading.joints,
            actions,
            bounds,
            missing: reading.missing.into_iter().collect(),
        })
    }

    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// The materials that show on the model.
    pub fn slots(&self) -> impl Iterator<Item = &Slot> {
        self.materials
            .iter()
            .filter_map(|material| material.slot.as_ref())
    }

    /// What the file has that pictures of it leave out.
    pub fn missing(&self) -> &[&'static str] {
        &self.missing
    }
}

/// The materials in a GLB, also in one that `outline` made.
pub fn slots(glb: &[u8]) -> Result<Vec<Slot>, String> {
    let glb = outline(glb, usize::MAX).ok_or(DAMAGED)?;
    let json = Root::from_slice(&glb[HEADERS..]).map_err(|_| DAMAGED)?;
    Ok(named(&json).into_iter().flatten().collect())
}

/// The clips in a GLB, also in one that `outline` made. They are the ones a model read from it has.
pub fn clips(glb: &[u8]) -> Result<Vec<Clip>, String> {
    let glb = outline(glb, usize::MAX).ok_or(DAMAGED)?;
    let json = Root::from_slice(&glb[HEADERS..]).map_err(|_| DAMAGED)?;
    let mut out: Vec<Clip> = Vec::new();
    if !has_sound_clips(&json) {
        return Ok(out);
    }
    let scene = json.scene.map_or(0, |scene| scene.value());
    let roots = json.scenes.get(scene).map(|scene| &scene.nodes);
    let mut left: Vec<_> = roots
        .into_iter()
        .flatten()
        .map(|node| node.value())
        .collect();
    let mut shown = BTreeSet::new();
    while let Some(node) = left.pop() {
        let children = json.nodes.get(node).and_then(|node| node.children.as_ref());
        if shown.insert(node) {
            left.extend(children.into_iter().flatten().map(|node| node.value()));
        }
    }
    for (index, animation) in json.animations.iter().enumerate() {
        let moves = |channel: &&gltf::json::animation::Channel| {
            channel.target.path != Checked::Valid(Property::MorphTargetWeights)
                && shown.contains(&channel.target.node.value())
        };
        // The format asks for the first and last moment of every channel.
        let edge = |value: &Option<Value>| Some(value.as_ref()?.get(0)?.as_f64()? as f32);
        let times = animation
            .channels
            .iter()
            .filter(moves)
            .filter_map(|channel| {
                let sampler = &animation.samplers[channel.sampler.value()];
                let input = &json.accessors[sampler.input.value()];
                Some((edge(&input.min)?, edge(&input.max)?))
            });
        let (start, end) = times.fold((f32::INFINITY, 0f32), |(start, end), (first, last)| {
            (start.min(first), end.max(last))
        });
        out.extend(clip(animation.name.as_deref(), index, [start, end], &out));
    }
    Ok(out)
}

/// `None` for one that takes no time.
fn clip(name: Option<&str>, index: usize, [start, end]: [f32; 2], known: &[Clip]) -> Option<Clip> {
    if end <= start {
        return None;
    }
    let name = name.map(str::trim);
    let name = name.filter(|name| !name.is_empty() && name.len() <= LONGEST_NAME);
    let name = name.map_or_else(|| format!("Clip {}", index + 1), str::to_owned);
    let is_free = |name: &String| known.iter().all(|clip| clip.name != *name);
    let numbered = (2..).map(|number| format!("{name} {number}"));
    Some(Clip {
        name: std::iter::once(name.clone())
            .chain(numbered)
            .find(is_free)?,
        ms: ((end - start) * 1000.).round(),
    })
}

/// A GLB with everything the file says and none of its points and pictures. `None` when that is
/// longer than `most` bytes or the file is damaged.
pub fn outline(glb: &[u8], most: usize) -> Option<Vec<u8>> {
    let end = HEADERS.checked_add(word(glb, 12)? as usize)?;
    let mut outline = glb.get(..end).filter(|_| end <= most)?.to_vec();
    outline[8..12].copy_from_slice(&u32::try_from(end).ok()?.to_le_bytes());
    Some(outline)
}

fn word(glb: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*glb.get(at..)?.first_chunk()?))
}

/// By index in the file. `None` for a material that no surface has or that has no name.
fn named(json: &Root) -> Vec<Option<Slot>> {
    let mut mapped = BTreeMap::new();
    for primitive in json.meshes.iter().flat_map(|mesh| &mesh.primitives) {
        let has_map = primitive
            .attributes
            .keys()
            .any(|key| matches!(key, Checked::Valid(gltf::Semantic::TexCoords(0))));
        if let Some(material) = primitive.material {
            *mapped.entry(material.value()).or_insert(true) &= has_map;
        }
    }
    let is_short = |text: &String| !text.trim().is_empty() && text.len() <= LONGEST_NAME;
    let materials = json.materials.iter().enumerate();
    let mut taken = BTreeSet::new();
    let slots = materials.map(|(index, material)| {
        let extras = material.extras.as_ref();
        let extras: Option<Value> = extras.and_then(|it| serde_json::from_str(it.get()).ok());
        let id = extras.and_then(|extras| Some(extras.get("ink_id")?.as_str()?.to_owned()));
        let id = id.filter(is_short);
        let name = material.name.clone().filter(is_short);
        let is_mapped = *mapped.get(&index)?;
        let mut slot = Slot {
            id: id.clone().or_else(|| name.clone())?,
            name: name.or(id)?,
            is_mapped,
        };
        // Files that aren't from Blender can use a name twice.
        if !taken.insert(slot.id.clone()) {
            let number = (2..).find(|number| !taken.contains(&format!("{} {number}", slot.id)))?;
            slot.id = format!("{} {number}", slot.id);
            slot.name = format!("{} {number}", slot.name);
            taken.insert(slot.id.clone());
        }
        Some(slot)
    });
    slots.collect()
}

/// The parser's own checks panic on these instead of refusing them.
fn check_references(json: &Root) -> Result<(), String> {
    let mut primitives = json.meshes.iter().flat_map(|mesh| &mesh.primitives);
    let has_points = primitives.all(|primitive| {
        let mut used = primitive.attributes.values();
        used.all(|accessor| accessor.value() < json.accessors.len())
    });
    let has_pictures = json.images.iter().all(|image| match &image.buffer_view {
        Some(view) => view.value() < json.buffer_views.len() && image.mime_type.is_some(),
        None => image.uri.is_some(),
    });
    if !has_points || !has_pictures {
        return Err(DAMAGED.into());
    }
    Ok(())
}

/// The same for clips. A model is still worth showing without them.
fn has_sound_clips(json: &Root) -> bool {
    json.animations.iter().all(|clip| {
        let mut channels = clip.channels.iter();
        let mut samplers = clip.samplers.iter();
        channels.all(|channel| {
            channel.sampler.value() < clip.samplers.len()
                && channel.target.node.value() < json.nodes.len()
                && matches!(channel.target.path, Checked::Valid(_))
        }) && samplers.all(|sampler| {
            sampler.input.value() < json.accessors.len()
                && sampler.output.value() < json.accessors.len()
                && matches!(sampler.interpolation, Checked::Valid(_))
        })
    })
}

struct Reading<'a> {
    data: &'a [u8],
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    parts: Vec<Part>,
    /// Joints by object in the file.
    seen: BTreeMap<usize, usize>,
    joints: Vec<Joint>,
    missing: BTreeSet<&'static str>,
    /// The material for surfaces that have none.
    fallback: usize,
}

impl Reading<'_> {
    fn node(
        &mut self,
        node: &Node,
        above: Option<usize>,
        around: Mat4,
        depth: usize,
    ) -> Result<(), String> {
        // The format promises a tree, and the parser doesn't check.
        let joint = self.joints.len();
        if depth > MOST_DEPTH || self.seen.insert(node.index(), joint).is_some() {
            return Err("The objects in the model are nested in a way Ink can’t read".into());
        }
        let rest = Mat4::from_cols_array_2d(&node.transform().matrix());
        let (by, turn, stretch) = node.transform().decomposed();
        let stand = Stand {
            stretch: stretch.into(),
            turn: Quat::from_array(turn),
            by: by.into(),
        };
        self.joints.push(Joint { above, rest, stand });
        let place = around * rest;
        if !place.is_finite() {
            return Err("An object in the model has no valid position".into());
        }
        if let Some(mesh) = node.mesh() {
            if node.skin().is_some() {
                self.missing.insert("skeletons");
            }
            for primitive in mesh.primitives() {
                self.primitive(&primitive, joint, place)?;
            }
        }
        for child in node.children() {
            self.node(&child, Some(joint), place, depth + 1)?;
        }
        Ok(())
    }

    fn primitive(
        &mut self,
        primitive: &gltf::Primitive,
        joint: usize,
        place: Mat4,
    ) -> Result<(), String> {
        if primitive.mode() != Mode::Triangles {
            self.missing.insert("lines and points");
            return Ok(());
        }
        if primitive.get(&gltf::Semantic::Colors(0)).is_some() {
            self.missing.insert("vertex colors");
        }
        if primitive.morph_targets().len() > 0 {
            self.missing.insert("shape keys");
        }
        let positions = primitive.get(&gltf::Semantic::Positions);
        let positions = positions.ok_or("A surface in the model has no points")?;
        let count = positions.count();
        self.check(&positions, &[DataType::F32], Dimensions::Vec3, count)?;
        let normals = primitive.get(&gltf::Semantic::Normals);
        if let Some(normals) = &normals {
            self.check(normals, &[DataType::F32], Dimensions::Vec3, count)?;
        }
        let uv = primitive.get(&gltf::Semantic::TexCoords(0));
        if let Some(uv) = &uv {
            let types = [DataType::F32, DataType::U8, DataType::U16];
            self.check(uv, &types, Dimensions::Vec2, count)?;
        }
        let corners = match primitive.indices() {
            Some(indices) => {
                let types = [DataType::U8, DataType::U16, DataType::U32];
                self.check(&indices, &types, Dimensions::Scalar, indices.count())?;
                indices.count()
            }
            None => count,
        };
        if corners < 3 {
            return Ok(());
        }
        // Without normals every triangle is flat and needs corners of its own.
        let added = if normals.is_some() { count } else { corners };
        if self.vertices.len() + added > MOST_VERTICES
            || self.indices.len() + corners > MOST_INDICES
            || self.parts.len() >= MOST_PARTS
        {
            return Err("The model is too detailed. Join its objects or use fewer points".into());
        }

        let data = self.data;
        let reader = primitive.reader(|_| Some(data));
        let at: Vec<[f32; 3]> = reader.read_positions().ok_or(DAMAGED)?.collect();
        let uv: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
            Some(uv) => uv.into_f32().collect(),
            None => vec![[0.; 2]; count],
        };
        let mut order: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..count as u32).collect(),
        };
        order.truncate(order.len() / 3 * 3);
        let fits = at.len() == count
            && uv.len() == count
            && at.iter().flatten().all(|value| value.is_finite())
            && order.iter().all(|index| (*index as usize) < count);
        if !fits {
            return Err(DAMAGED.into());
        }
        let first = self.vertices.len() as u32;
        let start = self.indices.len() as u32;
        match reader.read_normals() {
            Some(normals) => {
                let each = at.iter().zip(normals).zip(&uv);
                self.vertices
                    .extend(each.map(|((&at, normal), &uv)| Vertex { at, normal, uv }));
                self.indices.extend(order.iter().map(|index| first + index));
            }
            None => {
                for triangle in order.as_chunks::<3>().0 {
                    let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(at[triangle[i] as usize]));
                    let normal = (b - a).cross(c - a).normalize_or_zero().into();
                    for &index in triangle {
                        self.indices.push(self.vertices.len() as u32);
                        self.vertices.push(Vertex {
                            at: at[index as usize],
                            normal,
                            uv: uv[index as usize],
                        });
                    }
                }
            }
        }
        let points = order.iter().map(|index| Vec3::from(at[*index as usize]));
        let bounds = Bounds::around(points).ok_or(DAMAGED)?;
        self.parts.push(Part {
            joint,
            bounds,
            indices: start..self.indices.len() as u32,
            material: primitive.material().index().unwrap_or(self.fallback),
            place,
        });
        Ok(())
    }

    /// Clips that can't be read are left out, since the model shows without them too.
    fn actions(&mut self, file: &Gltf) -> Vec<Action> {
        let mut left = MOST_KEYS;
        let mut out: Vec<Action> = Vec::new();
        let mut known = Vec::new();
        for animation in file.animations() {
            let read = animation
                .channels()
                .map(|channel| self.channel(&channel, &mut left));
            let channels: Option<Vec<_>> = read.collect();
            let Some(channels) = channels.filter(|_| out.len() < MOST_CLIPS) else {
                self.missing.insert(SOME_CLIPS);
                continue;
            };
            let channels: Vec<Channel> = channels.into_iter().flatten().collect();
            let times = || channels.iter().flat_map(|channel| &channel.times).copied();
            let start = times().fold(f32::INFINITY, f32::min);
            let end = times().fold(0., f32::max);
            let Some(clip) = clip(animation.name(), animation.index(), [start, end], &known) else {
                continue;
            };
            known.push(clip.clone());
            out.push(Action {
                clip,
                start,
                end,
                channels,
            });
        }
        out
    }

    /// Nothing inside for one that moves something in a way that pictures leave out. `None` for one
    /// that can't be read.
    fn channel(
        &mut self,
        channel: &gltf::animation::Channel,
        left: &mut usize,
    ) -> Option<Option<Channel>> {
        let target = channel.target();
        let Some(&joint) = self.seen.get(&target.node().index()) else {
            return Some(None);
        };
        let sampler = channel.sampler();
        let (input, output) = (sampler.input(), sampler.output());
        let ease = match sampler.interpolation() {
            Interpolation::Step => Ease::Hold,
            Interpolation::Linear => Ease::Straight,
            Interpolation::CubicSpline => Ease::Smooth,
        };
        let (shape, types): (_, &[DataType]) = match target.property() {
            Property::MorphTargetWeights => {
                self.missing.insert("shape keys");
                return Some(None);
            }
            Property::Rotation => (
                Dimensions::Vec4,
                &[
                    DataType::F32,
                    DataType::I8,
                    DataType::U8,
                    DataType::I16,
                    DataType::U16,
                ],
            ),
            Property::Translation | Property::Scale => (Dimensions::Vec3, &[DataType::F32]),
        };
        let count = input.count();
        *left = left.checked_sub(count)?;
        self.check(&input, &[DataType::F32], Dimensions::Scalar, count)
            .ok()?;
        let each = if ease == Ease::Smooth { 3 } else { 1 };
        self.check(&output, types, shape, count.checked_mul(each)?)
            .ok()?;
        let data = self.data;
        let reader = channel.reader(|_| Some(data));
        let times: Vec<f32> = reader.read_inputs()?.collect();
        let vectors = |values: gltf::accessor::Iter<[f32; 3]>| values.map(Vec3::from).collect();
        let values = match reader.read_outputs()? {
            ReadOutputs::Translations(values) => Values::Move(vectors(values)),
            ReadOutputs::Scales(values) => Values::Stretch(vectors(values)),
            ReadOutputs::Rotations(values) => {
                Values::Turn(values.into_f32().map(Quat::from_array).collect())
            }
            ReadOutputs::MorphTargetWeights(_) => return None,
        };
        let (found, is_finite) = match &values {
            Values::Move(values) | Values::Stretch(values) => {
                (values.len(), values.iter().all(|value| value.is_finite()))
            }
            Values::Turn(values) => (values.len(), values.iter().all(|value| value.is_finite())),
        };
        let is_ordered = times.is_sorted() && times.iter().all(|time| time.is_finite());
        let is_whole = !times.is_empty() && found == times.len() * each;
        (is_whole && is_finite && is_ordered).then_some(Some(Channel {
            joint,
            times,
            values,
            ease,
        }))
    }

    /// The parser trusts that an accessor has the type its use asks for and that it isn't empty.
    fn check(
        &self,
        accessor: &Accessor,
        types: &[DataType],
        shape: Dimensions,
        count: usize,
    ) -> Result<(), String> {
        if accessor.sparse().is_some() {
            return Err("The model stores its points in a form Ink can’t read".into());
        }
        let view = accessor.view().ok_or(DAMAGED)?;
        let stride = view.stride().unwrap_or(accessor.size());
        let end = count
            .checked_sub(1)
            .and_then(|last| last.checked_mul(stride))
            .and_then(|last| last.checked_add(accessor.offset() + accessor.size()));
        let is_inside = end.is_some_and(|end| end <= view.length())
            && view
                .offset()
                .checked_add(view.length())
                .is_some_and(|end| end <= self.data.len());
        let is_valid = types.contains(&accessor.data_type())
            && accessor.dimensions() == shape
            && accessor.count() == count
            && stride >= accessor.size();
        if !is_inside || !is_valid {
            return Err(DAMAGED.into());
        }
        Ok(())
    }

    fn bounds(&self) -> Option<Bounds> {
        let points = self.parts.iter().flat_map(|part| {
            let indices =
                self.indices[part.indices.start as usize..part.indices.end as usize].iter();
            let points = indices.map(|index| Vec3::from(self.vertices[*index as usize].at));
            points.map(|at| part.place.transform_point3(at))
        });
        Bounds::around(points).filter(Bounds::is_solid)
    }
}

fn textures(
    file: &Gltf,
    data: &[u8],
    materials: &[Material],
) -> Result<Vec<Option<Texture>>, String> {
    let maps = |m: &Material| [m.color_map, m.surface_map, m.emissive_map];
    let used: BTreeSet<_> = materials.iter().flat_map(maps).flatten().collect();
    let mut left = MOST_TEXELS;
    let read = |image: gltf::Image| {
        if !used.contains(&image.index()) {
            return Ok(None);
        }
        let Source::View { view, .. } = image.source() else {
            return Err(LINKED.into());
        };
        let end = view.offset().checked_add(view.length());
        let bytes = end.and_then(|end| data.get(view.offset()..end));
        let bytes = bytes.ok_or(DAMAGED)?;
        // The label in the file can be wrong, so look at the picture.
        let format = match image::guess_format(bytes) {
            Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg)) => format,
            _ => return Err("The model has a texture that isn’t a PNG or JPEG".to_string()),
        };
        let reader = || {
            let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
            let mut limits = Limits::default();
            limits.max_image_width = Some(MOST_TEXTURE_SIDE);
            limits.max_image_height = Some(MOST_TEXTURE_SIDE);
            reader.limits(limits);
            reader
        };
        let failed = |error| format!("Can’t read a texture in the model: {error}");
        let (width, height) = reader().into_dimensions().map_err(failed)?;
        left = left
            .checked_sub(u64::from(width) * u64::from(height))
            .ok_or("The textures in the model are too large")?;
        let picture = reader().decode().map_err(failed)?.into_rgba8();
        Ok(Some(Texture {
            width,
            height,
            rgba: picture.into_raw(),
        }))
    };
    file.images().map(read).collect()
}

/// What keeps normals square to a surface that is stretched. It can point the other way.
pub(crate) fn normal_matrix(place: Mat4) -> Mat3 {
    let [x, y, z] = [0, 1, 2].map(|axis| place.col(axis).truncate());
    Mat3::from_cols(y.cross(z), z.cross(x), x.cross(y))
}
