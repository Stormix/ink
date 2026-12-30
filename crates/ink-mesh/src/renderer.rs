//! Draws a model off screen on the GPU layer Rune draws with, and reads the picture back.

use crate::{
    Artwork, Bounds, Model, Pose, Print, View,
    load::{Material, Texture, Vertex, normal_matrix},
    view::SOFTEST,
};
use bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use glam::{
    Mat4, Vec3, Vec4,
    camera::rh::{proj::directx, view::look_to_mat4},
};
use rune_core::task::block_on;
use rune_gpu::util::DeviceExt;
use std::{
    collections::{HashMap, hash_map::Entry},
    num::NonZeroU64,
    sync::{Arc, Mutex, PoisonError, Weak, mpsc},
};

/// Directions the studio light arrives from. The shader has the same number.
const SKY: usize = 64;
const SKY_SIDE: u32 = 512;
const KEY_SIDE: u32 = 2048;
const SAMPLES: u32 = 4;
/// Pictures that are averaged for a final one, each a fraction of a pixel aside.
const PASSES: usize = 8;
/// A soft picture is an average of what many points of the lens see.
const SOFT_PASSES: usize = 64;
/// Without a GPU, where every pass takes long.
const SLOW_PASSES: usize = 16;
/// Poses of one model to keep, for views beside each other.
const STANCES: usize = 3;
/// Turning by this each time spreads any number of points evenly around a circle.
const GOLDEN: f32 = 2.399_963_2;
const MOST_SIDE: u32 = 8192;
const MOST_PIXELS: u64 = 16 << 20;
/// Video memory that a pixel of a picture takes while it is drawn.
const PIXEL_BYTES: u64 = 72;
/// Video memory for models and picture sizes that may be drawn again soon.
const MODEL_BYTES: u64 = 512 << 20;
const TARGET_BYTES: u64 = 384 << 20;
/// Of layers on models.
const ARTWORK_BYTES: u64 = 256 << 20;
/// Shadow maps to hand to the GPU at once, so that it can draw the window in between.
const BATCH: usize = 8;
/// Uniforms for different passes share a buffer, this far apart.
const STEP: u64 = 256;

const DEPTH: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Depth32Float;
const SHADOW: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Depth16Unorm;
const LINEAR: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Rgba16Float;
const FINISHED: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Rgba8UnormSrgb;

/// Straight sRGB rows with alpha.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// For a picture that is replaced within a moment.
    Draft,
    Final,
}

/// What a view does to the model itself.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look<'a> {
    pub prints: &'a [Print],
    pub poses: &'a [Pose],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Scene {
    /// First, since drawing the shadow of the key light reads only this.
    key: Mat4,
    camera: Mat4,
    eye: Vec4,
    towards: Vec4,
    color: Vec4,
    ground: Vec4,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Surface {
    color: [f32; 4],
    emissive: [f32; 3],
    metallic: f32,
    roughness: f32,
    cutoff: f32,
    rest: [f32; 2],
}

/// Where a part goes, as rows, and how its normals turn, as columns.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Place {
    rows: [[f32; 4]; 3],
    normal: [[f32; 3]; 3],
}

pub(crate) struct Renderer {
    device: rune_gpu::Device,
    queue: rune_gpu::Queue,
    /// The first thing that went wrong on the device since the last picture.
    fault: Arc<Mutex<Option<String>>>,
    layouts: Layouts,
    pipelines: Pipelines,
    smoothly: rune_gpu::Sampler,
    closer: rune_gpu::Sampler,
    key_map: rune_gpu::TextureView,
    scenes: rune_gpu::Buffer,
    key_casting: rune_gpu::BindGroup,
    /// The model, light and stance that the key map was drawn for.
    key_of: Option<(u64, Mat4, u64)>,
    /// Stances so far, to tell them apart.
    stances: u64,
    is_software: bool,
    models: Cache<Loaded>,
    artwork: Cache<(Weak<Artwork>, rune_gpu::TextureView)>,
    targets: Cache<Target>,
}

/// What was used last is at the end, with the bytes it takes.
struct Cache<T> {
    kept: Vec<(T, u64)>,
    most: u64,
}

impl<T> Cache<T> {
    fn new(most: u64) -> Self {
        Self { kept: vec![], most }
    }

    fn take(&mut self, is_it: impl Fn(&T) -> bool) -> Option<T> {
        let index = self.kept.iter().position(|(kept, _)| is_it(kept))?;
        Some(self.kept.remove(index).0)
    }

    fn keep_only(&mut self, is_wanted: impl Fn(&T) -> bool) {
        self.kept.retain(|(kept, _)| is_wanted(kept));
    }

    /// Lets go of what was used longest ago to make room, also for one that is too large to stay.
    fn keep(&mut self, value: T, bytes: u64) {
        self.kept.push((value, bytes));
        while self.kept.iter().map(|(_, bytes)| bytes).sum::<u64>() > self.most {
            self.kept.remove(0);
        }
    }
}

struct Layouts {
    scene: rune_gpu::BindGroupLayout,
    surface: rune_gpu::BindGroupLayout,
    cast: rune_gpu::BindGroupLayout,
    picture: rune_gpu::BindGroupLayout,
}

struct Pipelines {
    cast: rune_gpu::RenderPipeline,
    model: rune_gpu::RenderPipeline,
    floor: rune_gpu::RenderPipeline,
    add: rune_gpu::RenderPipeline,
    finish: rune_gpu::RenderPipeline,
}

/// A model in video memory, with the light that reaches it from all around.
struct Loaded {
    of: Weak<Model>,
    vertices: rune_gpu::Buffer,
    indices: rune_gpu::Buffer,
    surfaces: Vec<rune_gpu::BindGroup>,
    /// By image in the file and whether it holds colors.
    maps: Maps,
    /// What was used last is at the end.
    stances: Vec<Stance>,
}

/// Where clips have the parts of a model, and the light that reaches them there.
struct Stance {
    number: u64,
    at: Vec<Mat4>,
    bounds: Bounds,
    places: rune_gpu::Buffer,
    sky: rune_gpu::Buffer,
    casts: rune_gpu::Buffer,
    sky_map: rune_gpu::Texture,
    scene: rune_gpu::BindGroup,
}

type Maps = HashMap<(Option<usize>, bool), rune_gpu::TextureView>;

/// A loaded model with the artwork of one picture on its surfaces.
struct Dressed<'a> {
    model: &'a Model,
    loaded: &'a Loaded,
    stance: &'a Stance,
    surfaces: Vec<rune_gpu::BindGroup>,
}

struct Target {
    size: [u32; 2],
    many: rune_gpu::TextureView,
    depth: rune_gpu::TextureView,
    one: rune_gpu::TextureView,
    sum: rune_gpu::TextureView,
    finished: rune_gpu::Texture,
    adding: rune_gpu::BindGroup,
    finishing: rune_gpu::BindGroup,
    out: rune_gpu::Buffer,
}

impl Renderer {
    /// Blocking. Fails on a computer without a GPU that can do this.
    pub fn new() -> Result<Self, String> {
        Self::on(false)
    }

    /// Blocking. Draws the same pictures without the GPU, many times slower.
    pub fn software() -> Result<Self, String> {
        Self::on(true)
    }

    fn on(force_fallback_adapter: bool) -> Result<Self, String> {
        rune_wgsl_gpu::install();
        let instance =
            rune_gpu::Instance::new(rune_gpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&rune_gpu::RequestAdapterOptions {
            power_preference: rune_gpu::PowerPreference::HighPerformance,
            force_fallback_adapter,
            ..Default::default()
        }));
        let adapter = adapter.map_err(|error| format!("No GPU can draw 3D models: {error}"))?;
        let device = adapter.request_device(&rune_gpu::DeviceDescriptor {
            label: Some("ink-mesh"),
            ..Default::default()
        });
        let (device, queue) =
            block_on(device).map_err(|error| format!("The GPU can’t draw 3D models: {error}"))?;
        let fault = Arc::new(Mutex::new(None));
        let note = |fault: &Arc<Mutex<Option<String>>>| {
            let fault = fault.clone();
            move |text: String| {
                let mut fault = fault.lock().unwrap_or_else(PoisonError::into_inner);
                fault.get_or_insert(text);
            }
        };
        let failed = note(&fault);
        device.on_uncaptured_error(Arc::new(move |error: rune_gpu::Error| {
            failed(error.to_string());
        }));
        let lost = note(&fault);
        device.set_device_lost_callback(move |_, text| lost(format!("The GPU stopped: {text}")));

        let layouts = Layouts::new(&device);
        let pipelines = Pipelines::new(&device, &layouts);
        let smoothly = device.create_sampler(&rune_gpu::SamplerDescriptor {
            address_mode_u: rune_gpu::AddressMode::Repeat,
            address_mode_v: rune_gpu::AddressMode::Repeat,
            mag_filter: rune_gpu::FilterMode::Linear,
            min_filter: rune_gpu::FilterMode::Linear,
            mipmap_filter: rune_gpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let closer = device.create_sampler(&rune_gpu::SamplerDescriptor {
            mag_filter: rune_gpu::FilterMode::Linear,
            min_filter: rune_gpu::FilterMode::Linear,
            compare: Some(rune_gpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let key_map = shadow_map(&device, KEY_SIDE, 1).create_view(&Default::default());
        let scenes = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("scenes"),
            size: STEP * SOFT_PASSES as u64,
            usage: rune_gpu::BufferUsages::UNIFORM | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let key_casting = casting(&device, &layouts, &scenes);
        let renderer = Self {
            device,
            queue,
            fault,
            layouts,
            pipelines,
            smoothly,
            closer,
            key_map,
            scenes,
            key_casting,
            key_of: None,
            stances: 0,
            is_software: force_fallback_adapter,
            models: Cache::new(MODEL_BYTES),
            artwork: Cache::new(ARTWORK_BYTES),
            targets: Cache::new(TARGET_BYTES),
        };
        renderer.check()?;
        Ok(renderer)
    }

    fn check(&self) -> Result<(), String> {
        let mut fault = self.fault.lock().unwrap_or_else(PoisonError::into_inner);
        fault.take().map_or(Ok(()), Err)
    }

    /// Blocking. The model is always whole, so a picture of another size only has other pixels.
    pub fn draw(
        &mut self,
        model: &Arc<Model>,
        view: &View,
        size: [u32; 2],
        quality: Quality,
        look: Look,
    ) -> Result<Picture, String> {
        check_size(size)?;
        self.models.keep_only(|loaded| loaded.of.strong_count() > 0);
        let is_it = |loaded: &Loaded| std::ptr::eq(loaded.of.as_ptr(), Arc::as_ptr(model));
        let known = self.models.take(is_it);
        let mut loaded = known.map_or_else(|| self.load(model), Ok)?;
        let stance = self.stance(&mut loaded, model, look.poses);
        let known = self.targets.take(|target| target.size == size);
        let target = known.unwrap_or_else(|| self.target(size));
        let dressed = self.dress(&loaded, &stance, model, look.prints)?;
        self.paint(&dressed, &target, view, quality);
        // One that failed may be broken, so only what worked is used again.
        let picture = self.read(&target)?;
        loaded.stances.push(stance);
        self.models.keep(loaded, video_bytes(model));
        self.targets.keep(target, area(size) * PIXEL_BYTES);
        Ok(picture)
    }

    fn passes(&self, view: &View, size: [u32; 2], quality: Quality) -> usize {
        // Pixels between the points that the far side of the model spreads into.
        let spread = view.camera.blur * SOFTEST * size[0].max(size[1]) as f32;
        let most = if self.is_software {
            SLOW_PASSES
        } else {
            SOFT_PASSES
        };
        match quality {
            Quality::Draft if self.is_software || spread <= 0. => 1,
            Quality::Draft => PASSES,
            Quality::Final => ((spread * 2.).ceil() as usize).clamp(PASSES, most),
        }
    }

    /// Every pass is handed over by itself. The GPU also draws the window, and one long piece of
    /// work would hold that up.
    fn paint(&mut self, dressed: &Dressed, target: &Target, view: &View, quality: Quality) {
        let passes = self.passes(view, target.size, quality);
        let model = dressed.model;
        let bounds = dressed.stance.bounds;
        let key = cast_from(view.light.towards(), bounds.middle(), bounds.radius());
        self.set(dressed, view, key, target.size, passes);
        let key_of = Some((model.digest, key, dressed.stance.number));
        if self.key_of != key_of {
            self.submit(|encoder| {
                let mut pass = depth_pass(encoder, &self.key_map);
                pass.set_pipeline(&self.pipelines.cast);
                pass.set_bind_group(0, &self.key_casting, &[0]);
                dressed.loaded.draw(&mut pass, model, dressed.stance, &[]);
            });
            self.key_of = key_of;
        }
        let has_floor = view.light.shadow > 0. && view.camera.eye().y > model.bounds().min[1];
        for index in 0..passes {
            self.submit(|encoder| {
                self.paint_model(encoder, dressed, target, index, has_floor);
                let load = match index {
                    0 => rune_gpu::LoadOp::Clear(rune_gpu::Color::TRANSPARENT),
                    _ => rune_gpu::LoadOp::Load,
                };
                let share = 1. / passes as f64;
                let mut pass = color_pass(encoder, &target.sum, load);
                pass.set_pipeline(&self.pipelines.add);
                pass.set_blend_constant(rune_gpu::Color {
                    r: share,
                    g: share,
                    b: share,
                    a: share,
                });
                pass.set_bind_group(0, &target.adding, &[]);
                pass.draw(0..3, 0..1);
            });
        }
        self.submit(|encoder| {
            {
                let view = target.finished.create_view(&Default::default());
                let clear = rune_gpu::LoadOp::Clear(rune_gpu::Color::TRANSPARENT);
                let mut pass = color_pass(encoder, &view, clear);
                pass.set_pipeline(&self.pipelines.finish);
                pass.set_bind_group(0, &target.finishing, &[]);
                pass.draw(0..3, 0..1);
            }
            encoder.copy_texture_to_buffer(
                target.finished.as_image_copy(),
                rune_gpu::TexelCopyBufferInfo {
                    buffer: &target.out,
                    layout: rune_gpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(pitch(target.size[0])),
                        rows_per_image: None,
                    },
                },
                target.finished.size(),
            );
        });
    }

    fn paint_model(
        &self,
        encoder: &mut rune_gpu::CommandEncoder,
        dressed: &Dressed,
        target: &Target,
        index: usize,
        has_floor: bool,
    ) {
        let mut pass = encoder.begin_render_pass(&rune_gpu::RenderPassDescriptor {
            label: Some("model"),
            color_attachments: &[Some(rune_gpu::RenderPassColorAttachment {
                view: &target.many,
                depth_slice: None,
                resolve_target: Some(&target.one),
                ops: rune_gpu::Operations {
                    load: rune_gpu::LoadOp::Clear(rune_gpu::Color::TRANSPARENT),
                    store: rune_gpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(rune_gpu::RenderPassDepthStencilAttachment {
                view: &target.depth,
                depth_ops: Some(rune_gpu::Operations {
                    load: rune_gpu::LoadOp::Clear(1.),
                    store: rune_gpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        let Dressed {
            model,
            loaded,
            stance,
            surfaces,
        } = dressed;
        pass.set_bind_group(0, &stance.scene, &[index as u32 * STEP as u32]);
        if has_floor {
            pass.set_pipeline(&self.pipelines.floor);
            pass.draw(0..4, 0..1);
        }
        pass.set_pipeline(&self.pipelines.model);
        loaded.draw(&mut pass, model, stance, surfaces);
    }

    fn submit(&self, record: impl FnOnce(&mut rune_gpu::CommandEncoder)) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        record(&mut encoder);
        self.queue.submit([encoder.finish()]);
    }

    fn read(&self, target: &Target) -> Result<Picture, String> {
        let [width, height] = target.size;
        let (tell, told) = mpsc::channel();
        target
            .out
            .map_async(rune_gpu::MapMode::Read, .., move |result| {
                // Nobody listens any more when waiting for the GPU failed first.
                let _ = tell.send(result);
            });
        let failed = |error: &dyn std::fmt::Display| format!("Can’t read the picture: {error}");
        let waited = rune_gpu::health::poll(&self.device, rune_gpu::PollType::wait_indefinitely());
        self.check()?;
        waited.map_err(|error| failed(&error))?;
        let mapped = told.recv().map_err(|error| failed(&error))?;
        mapped.map_err(|error| failed(&error))?;
        let rgba = {
            let data = target.out.get_mapped_range(..);
            let data = data.map_err(|error| failed(&error))?;
            let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
            for row in data.chunks_exact(pitch(width) as usize) {
                rgba.extend_from_slice(&row[..width as usize * 4]);
            }
            rgba
        };
        target.out.unmap();
        Ok(Picture {
            width,
            height,
            rgba,
        })
    }

    fn set(&self, dressed: &Dressed, view: &View, key: Mat4, [w, h]: [u32; 2], passes: usize) {
        let bounds = dressed.stance.bounds;
        let aspect = w as f32 / h as f32;
        let radius = bounds.radius();
        let (sharp, open) = view.camera.opening(dressed.model.bounds(), aspect);
        let eye = view.camera.eye();
        // The ground stays where the model stands at rest.
        let ground = bounds.middle().with_y(dressed.model.bounds().min[1]);
        let light = &view.light;
        let color = Vec3::from(light.color) * light.strength * 1.9;
        let mut data = vec![0; STEP as usize * passes];
        for (index, slot) in data
            .as_chunks_mut::<{ STEP as usize }>()
            .0
            .iter_mut()
            .enumerate()
        {
            let [x, y] = if passes == 1 { [0.; 2] } else { aside(index) };
            let by = Vec3::new(x * 2. / w as f32, y * 2. / h as f32, 0.);
            // Spread evenly over the lens.
            let turn = index as f32 * GOLDEN;
            let out = open * ((index as f32 + 0.5) / passes as f32).sqrt();
            let through = [turn.cos() * out, turn.sin() * out];
            let camera = view.camera.projection(bounds, aspect, through, sharp);
            let scene = Scene {
                camera: Mat4::from_translation(by) * camera,
                key,
                eye: eye.extend(index as f32 * std::f32::consts::TAU / passes as f32),
                towards: view.light.towards().extend(radius),
                color: color.extend(light.fill),
                ground: ground.extend(light.shadow.clamp(0., 1.)),
            };
            slot[..size_of::<Scene>()].copy_from_slice(bytes_of(&scene));
        }
        self.queue.write_buffer(&self.scenes, 0, &data);
    }

    fn load(&self, model: &Arc<Model>) -> Result<Loaded, String> {
        let buffer = |label, contents, usage| {
            let about = rune_gpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            };
            self.device.create_buffer_init(&about)
        };
        let vertices = cast_slice(&model.vertices);
        let vertices = buffer("points", vertices, rune_gpu::BufferUsages::VERTEX);
        let indices = cast_slice(&model.indices);
        let indices = buffer("triangles", indices, rune_gpu::BufferUsages::INDEX);
        let clear = Texture {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        let clear = self.upload(&clear, true)?;
        let maps = self.maps(model)?;
        let materials = model.materials.iter();
        let surfaces = materials
            .map(|material| self.surface(material, &maps, &clear))
            .collect();
        Ok(Loaded {
            of: Arc::downgrade(model),
            vertices,
            indices,
            surfaces,
            maps,
            stances: vec![],
        })
    }

    /// Takes the stance for some poses out of a loaded model, or makes it.
    fn stance(&mut self, loaded: &mut Loaded, model: &Model, poses: &[Pose]) -> Stance {
        let (at, bounds) = model.posed(poses);
        if let Some(index) = loaded.stances.iter().position(|known| known.at == at) {
            return loaded.stances.remove(index);
        }
        let mut stance = if loaded.stances.len() < STANCES {
            self.empty_stance(model)
        } else {
            loaded.stances.remove(0)
        };
        self.stances += 1;
        stance.number = self.stances;
        (stance.at, stance.bounds) = (at, bounds);
        self.pose(loaded, &stance, model);
        stance
    }

    fn empty_stance(&self, model: &Model) -> Stance {
        let empty = |label, size: usize, usage| {
            self.device.create_buffer(&rune_gpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | rune_gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let places = size_of::<Place>() * model.parts.len();
        let places = empty("places", places, rune_gpu::BufferUsages::VERTEX);
        let uniform = rune_gpu::BufferUsages::UNIFORM;
        let sky = empty(
            "sky",
            SKY * (size_of::<Mat4>() + size_of::<Vec4>()),
            uniform,
        );
        let casts = empty("sky casts", STEP as usize * SKY, uniform);
        let sky_map = shadow_map(&self.device, SKY_SIDE, SKY as u32);
        let scene = self
            .device
            .create_bind_group(&rune_gpu::BindGroupDescriptor {
                label: Some("scene"),
                layout: &self.layouts.scene,
                entries: &bindings([
                    part_of(&self.scenes, size_of::<Scene>()),
                    sky.as_entire_binding(),
                    rune_gpu::BindingResource::TextureView(&sky_map.create_view(
                        &rune_gpu::TextureViewDescriptor {
                            dimension: Some(rune_gpu::TextureViewDimension::D2Array),
                            ..Default::default()
                        },
                    )),
                    rune_gpu::BindingResource::TextureView(&self.key_map),
                    rune_gpu::BindingResource::Sampler(&self.closer),
                ]),
            });
        Stance {
            number: 0,
            at: vec![],
            bounds: model.bounds(),
            places,
            sky,
            casts,
            sky_map,
            scene,
        }
    }

    /// Moves the parts to where a stance has them, and finds the light that reaches them there.
    fn pose(&self, loaded: &Loaded, stance: &Stance, model: &Model) {
        let bounds = stance.bounds;
        let places = stance.at.iter().map(|place| {
            let rows = place.transpose();
            Place {
                rows: [0, 1, 2].map(|row| rows.col(row).into()),
                normal: normal_matrix(*place).to_cols_array_2d(),
            }
        });
        let places: Vec<_> = places.collect();
        let write = |buffer, data: &[u8]| self.queue.write_buffer(buffer, 0, data);
        write(&stance.places, cast_slice(&places));
        let maps: Vec<Mat4> = sky()
            .map(|to| cast_from(to, bounds.middle(), bounds.radius()))
            .collect();
        let towards: Vec<Vec4> = sky().map(|to| to.extend(0.)).collect();
        write(
            &stance.sky,
            &[cast_slice(&maps), cast_slice(&towards)].concat(),
        );
        let mut casts = vec![0; STEP as usize * SKY];
        for (slot, map) in casts
            .as_chunks_mut::<{ STEP as usize }>()
            .0
            .iter_mut()
            .zip(&maps)
        {
            slot[..size_of::<Mat4>()].copy_from_slice(bytes_of(map));
        }
        write(&stance.casts, &casts);
        let casting = casting(&self.device, &self.layouts, &stance.casts);
        for first in (0..SKY).step_by(BATCH) {
            self.submit(|encoder| {
                for index in first as u32..(first + BATCH) as u32 {
                    let layer = stance
                        .sky_map
                        .create_view(&rune_gpu::TextureViewDescriptor {
                            dimension: Some(rune_gpu::TextureViewDimension::D2),
                            base_array_layer: index,
                            array_layer_count: Some(1),
                            ..Default::default()
                        });
                    let mut pass = depth_pass(encoder, &layer);
                    pass.set_pipeline(&self.pipelines.cast);
                    pass.set_bind_group(0, &casting, &[index * STEP as u32]);
                    loaded.draw(&mut pass, model, stance, &[]);
                }
            });
        }
    }

    fn dress<'a>(
        &mut self,
        loaded: &'a Loaded,
        stance: &'a Stance,
        model: &'a Model,
        prints: &[Print],
    ) -> Result<Dressed<'a>, String> {
        self.artwork.keep_only(|(of, _)| of.strong_count() > 0);
        let mut surfaces = loaded.surfaces.clone();
        for Print { material, artwork } in prints {
            let is_it = |own: &Material| own.slot.as_ref().is_some_and(|slot| slot.id == *material);
            let Some(index) = model.materials.iter().position(is_it) else {
                continue;
            };
            let is_it =
                |(of, _): &(Weak<Artwork>, _)| std::ptr::eq(of.as_ptr(), Arc::as_ptr(artwork));
            let view = match self.artwork.take(is_it) {
                Some((_, view)) => view,
                None => self.upload(&artwork.0, true)?,
            };
            // The surface keeps its picture until it is drawn, also when there is no room for it.
            let bytes = artwork.0.rgba.len() as u64 * 4 / 3;
            let kept = (Arc::downgrade(artwork), view.clone());
            self.artwork.keep(kept, bytes);
            surfaces[index] = self.surface(&model.materials[index], &loaded.maps, &view);
        }
        Ok(Dressed {
            model,
            loaded,
            stance,
            surfaces,
        })
    }

    fn maps(&self, model: &Model) -> Result<Maps, String> {
        let white = Texture {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let mut maps = Maps::new();
        for material in &model.materials {
            let used = [
                (material.color_map, true),
                (material.surface_map, false),
                (material.emissive_map, true),
            ];
            for (index, is_color) in used {
                if let Entry::Vacant(map) = maps.entry((index, is_color)) {
                    let texture = index.and_then(|index| model.textures[index].as_ref());
                    map.insert(self.upload(texture.unwrap_or(&white), is_color)?);
                }
            }
        }
        Ok(maps)
    }

    fn surface(
        &self,
        material: &Material,
        maps: &Maps,
        artwork: &rune_gpu::TextureView,
    ) -> rune_gpu::BindGroup {
        let surface = Surface {
            color: material.color,
            emissive: material.emissive,
            metallic: material.metallic,
            roughness: material.roughness,
            cutoff: material.cutoff,
            rest: [0.; 2],
        };
        let about = rune_gpu::util::BufferInitDescriptor {
            label: Some("surface"),
            contents: bytes_of(&surface),
            usage: rune_gpu::BufferUsages::UNIFORM,
        };
        let map =
            |index, is_color| rune_gpu::BindingResource::TextureView(&maps[&(index, is_color)]);
        self.device
            .create_bind_group(&rune_gpu::BindGroupDescriptor {
                label: Some("surface"),
                layout: &self.layouts.surface,
                entries: &bindings([
                    self.device.create_buffer_init(&about).as_entire_binding(),
                    map(material.color_map, true),
                    map(material.surface_map, false),
                    map(material.emissive_map, true),
                    rune_gpu::BindingResource::Sampler(&self.smoothly),
                    rune_gpu::BindingResource::TextureView(artwork),
                ]),
            })
    }

    fn upload(&self, texture: &Texture, is_color: bool) -> Result<rune_gpu::TextureView, String> {
        let size = rune_gpu::Extent3d {
            width: texture.width,
            height: texture.height,
            depth_or_array_layers: 1,
        };
        let format = match is_color {
            true => rune_gpu::TextureFormat::Rgba8UnormSrgb,
            false => rune_gpu::TextureFormat::Rgba8Unorm,
        };
        let about = rune_gpu::TextureDescriptor {
            label: Some("texture"),
            size,
            mip_level_count: size.max_mips(rune_gpu::TextureDimension::D2),
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format,
            usage: rune_gpu::TextureUsages::TEXTURE_BINDING
                | rune_gpu::TextureUsages::COPY_DST
                | rune_gpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        let uploaded = self.device.create_texture(&about);
        let layout = rune_gpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 4),
            rows_per_image: None,
        };
        self.queue
            .write_texture(uploaded.as_image_copy(), &texture.rgba, layout, size);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        rune_gpu::generate_mipmaps(&self.device, &mut encoder, &uploaded)
            .map_err(|error| format!("Can’t prepare a texture: {error}"))?;
        self.queue.submit([encoder.finish()]);
        Ok(uploaded.create_view(&Default::default()))
    }

    fn target(&self, size: [u32; 2]) -> Target {
        let [width, height] = size;
        let extent = rune_gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = |format, sample_count, usage| {
            self.device.create_texture(&rune_gpu::TextureDescriptor {
                label: Some("target"),
                size: extent,
                mip_level_count: 1,
                sample_count,
                dimension: rune_gpu::TextureDimension::D2,
                format,
                usage: usage | rune_gpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        };
        let view = |texture: rune_gpu::Texture| texture.create_view(&Default::default());
        let none = rune_gpu::TextureUsages::empty();
        let read = rune_gpu::TextureUsages::TEXTURE_BINDING;
        let one = view(texture(LINEAR, 1, read));
        let sum = view(texture(LINEAR, 1, read));
        let group = |from: &rune_gpu::TextureView| {
            self.device
                .create_bind_group(&rune_gpu::BindGroupDescriptor {
                    label: Some("picture"),
                    layout: &self.layouts.picture,
                    entries: &bindings([rune_gpu::BindingResource::TextureView(from)]),
                })
        };
        Target {
            size,
            many: view(texture(LINEAR, SAMPLES, none)),
            depth: view(texture(DEPTH, SAMPLES, none)),
            finished: texture(FINISHED, 1, rune_gpu::TextureUsages::COPY_SRC),
            adding: group(&one),
            finishing: group(&sum),
            one,
            sum,
            out: self.device.create_buffer(&rune_gpu::BufferDescriptor {
                label: Some("picture"),
                size: u64::from(pitch(width)) * u64::from(height),
                usage: rune_gpu::BufferUsages::COPY_DST | rune_gpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
        }
    }
}

impl Loaded {
    fn draw(
        &self,
        pass: &mut rune_gpu::RenderPass,
        model: &Model,
        stance: &Stance,
        surfaces: &[rune_gpu::BindGroup],
    ) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, stance.places.slice(..));
        pass.set_index_buffer(self.indices.slice(..), rune_gpu::IndexFormat::Uint32);
        for (index, part) in (0..).zip(&model.parts) {
            if let Some(surface) = surfaces.get(part.material) {
                pass.set_bind_group(1, surface, &[]);
            }
            pass.draw_indexed(part.indices.clone(), 0, index..index + 1);
        }
    }
}

impl Layouts {
    fn new(device: &rune_gpu::Device) -> Self {
        let layout = |label, kinds: &[rune_gpu::BindingType]| {
            let entries = (0..)
                .zip(kinds)
                .map(|(binding, ty)| rune_gpu::BindGroupLayoutEntry {
                    binding,
                    visibility: rune_gpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: *ty,
                    count: None,
                });
            let entries: Vec<_> = entries.collect();
            device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries,
            })
        };
        let uniform = |size: usize, has_dynamic_offset| rune_gpu::BindingType::Buffer {
            ty: rune_gpu::BufferBindingType::Uniform,
            has_dynamic_offset,
            min_binding_size: NonZeroU64::new(size as u64),
        };
        let texture = |sample_type, view_dimension| rune_gpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        };
        let flat = rune_gpu::TextureViewDimension::D2;
        let depth = rune_gpu::TextureSampleType::Depth;
        let color = |filterable| rune_gpu::TextureSampleType::Float { filterable };
        let smooth = texture(color(true), flat);
        let sky = SKY * (size_of::<Mat4>() + size_of::<Vec4>());
        Self {
            scene: layout(
                "scene",
                &[
                    uniform(size_of::<Scene>(), true),
                    uniform(sky, false),
                    texture(depth, rune_gpu::TextureViewDimension::D2Array),
                    texture(depth, flat),
                    rune_gpu::BindingType::Sampler(rune_gpu::SamplerBindingType::Comparison),
                ],
            ),
            surface: layout(
                "surface",
                &[
                    uniform(size_of::<Surface>(), false),
                    smooth,
                    smooth,
                    smooth,
                    rune_gpu::BindingType::Sampler(rune_gpu::SamplerBindingType::Filtering),
                    smooth,
                ],
            ),
            cast: layout("cast", &[uniform(size_of::<Mat4>(), true)]),
            picture: layout("picture", &[texture(color(false), flat)]),
        }
    }
}

struct Stage<'a> {
    layouts: &'a [Option<&'a rune_gpu::BindGroupLayout>],
    vertex: &'a str,
    fragment: Option<&'a str>,
    has_points: bool,
    topology: rune_gpu::PrimitiveTopology,
    depth: Option<rune_gpu::DepthStencilState>,
    samples: u32,
    format: rune_gpu::TextureFormat,
    blend: Option<rune_gpu::BlendState>,
}

impl Pipelines {
    fn new(device: &rune_gpu::Device, layouts: &Layouts) -> Self {
        let module = device.create_shader_module(rune_gpu::include_wgsl!("shader.wgsl"));
        let build = |stage: Stage| {
            let layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
                label: Some(stage.vertex),
                bind_group_layouts: stage.layouts,
                immediate_size: 0,
            });
            let points = [
                Some(rune_gpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: rune_gpu::VertexStepMode::Vertex,
                    attributes: &rune_gpu::vertex_attr_array![
                        0 => Float32x3, 1 => Float32x3, 2 => Float32x2
                    ],
                }),
                Some(rune_gpu::VertexBufferLayout {
                    array_stride: size_of::<Place>() as u64,
                    step_mode: rune_gpu::VertexStepMode::Instance,
                    attributes: &rune_gpu::vertex_attr_array![
                        3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
                        6 => Float32x3, 7 => Float32x3, 8 => Float32x3
                    ],
                }),
            ];
            let targets = [Some(rune_gpu::ColorTargetState {
                format: stage.format,
                blend: stage.blend,
                write_mask: rune_gpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
                label: Some(stage.vertex),
                layout: Some(&layout),
                vertex: rune_gpu::VertexState {
                    module: &module,
                    entry_point: Some(stage.vertex),
                    compilation_options: Default::default(),
                    buffers: if stage.has_points { &points } else { &[] },
                },
                // Both sides of a surface show, as in Blender.
                primitive: rune_gpu::PrimitiveState {
                    topology: stage.topology,
                    ..Default::default()
                },
                depth_stencil: stage.depth,
                multisample: rune_gpu::MultisampleState {
                    count: stage.samples,
                    ..Default::default()
                },
                fragment: stage.fragment.map(|entry| rune_gpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let depth = |format, is_drawn, bias| rune_gpu::DepthStencilState {
            format,
            depth_write_enabled: Some(is_drawn),
            depth_compare: Some(match is_drawn {
                true => rune_gpu::CompareFunction::Less,
                false => rune_gpu::CompareFunction::Always,
            }),
            stencil: Default::default(),
            bias,
        };
        let list = rune_gpu::PrimitiveTopology::TriangleList;
        let weighted = rune_gpu::BlendComponent {
            src_factor: rune_gpu::BlendFactor::Constant,
            dst_factor: rune_gpu::BlendFactor::One,
            operation: rune_gpu::BlendOperation::Add,
        };
        let cast = build(Stage {
            layouts: &[Some(&layouts.cast)],
            vertex: "cast_shadow",
            fragment: None,
            has_points: true,
            topology: list,
            depth: Some(depth(
                SHADOW,
                true,
                rune_gpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.,
                },
            )),
            samples: 1,
            format: LINEAR,
            blend: None,
        });
        let model = build(Stage {
            layouts: &[Some(&layouts.scene), Some(&layouts.surface)],
            vertex: "model",
            fragment: Some("shade"),
            has_points: true,
            topology: list,
            depth: Some(depth(DEPTH, true, Default::default())),
            samples: SAMPLES,
            format: LINEAR,
            blend: None,
        });
        // The model stands on the floor, so it always covers it.
        let floor = build(Stage {
            layouts: &[Some(&layouts.scene)],
            vertex: "floor_plane",
            fragment: Some("floor_shadow"),
            has_points: false,
            topology: rune_gpu::PrimitiveTopology::TriangleStrip,
            depth: Some(depth(DEPTH, false, Default::default())),
            samples: SAMPLES,
            format: LINEAR,
            blend: None,
        });
        let over = |fragment, format, blend| {
            build(Stage {
                layouts: &[Some(&layouts.picture)],
                vertex: "cover",
                fragment: Some(fragment),
                has_points: false,
                topology: list,
                depth: None,
                samples: 1,
                format,
                blend,
            })
        };
        let sum = rune_gpu::BlendState {
            color: weighted,
            alpha: weighted,
        };
        Self {
            cast,
            model,
            floor,
            add: over("add", LINEAR, Some(sum)),
            finish: over("finish", FINISHED, None),
        }
    }
}

fn bindings<const N: usize>(
    resources: [rune_gpu::BindingResource<'_>; N],
) -> [rune_gpu::BindGroupEntry<'_>; N] {
    let mut next = 0;
    resources.map(|resource| {
        let binding = next;
        next += 1;
        rune_gpu::BindGroupEntry { binding, resource }
    })
}

/// The first of several uniforms in a buffer. An offset picks another.
fn part_of(buffer: &rune_gpu::Buffer, size: usize) -> rune_gpu::BindingResource<'_> {
    rune_gpu::BindingResource::Buffer(rune_gpu::BufferBinding {
        buffer,
        offset: 0,
        size: NonZeroU64::new(size as u64),
    })
}

fn casting(
    device: &rune_gpu::Device,
    layouts: &Layouts,
    casts: &rune_gpu::Buffer,
) -> rune_gpu::BindGroup {
    device.create_bind_group(&rune_gpu::BindGroupDescriptor {
        label: Some("cast"),
        layout: &layouts.cast,
        entries: &bindings([part_of(casts, size_of::<Mat4>())]),
    })
}

fn shadow_map(device: &rune_gpu::Device, side: u32, layers: u32) -> rune_gpu::Texture {
    device.create_texture(&rune_gpu::TextureDescriptor {
        label: Some("shadow"),
        size: rune_gpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: rune_gpu::TextureDimension::D2,
        format: SHADOW,
        usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT
            | rune_gpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn depth_pass<'a>(
    encoder: &'a mut rune_gpu::CommandEncoder,
    view: &rune_gpu::TextureView,
) -> rune_gpu::RenderPass<'a> {
    encoder.begin_render_pass(&rune_gpu::RenderPassDescriptor {
        label: Some("shadow"),
        depth_stencil_attachment: Some(rune_gpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(rune_gpu::Operations {
                load: rune_gpu::LoadOp::Clear(1.),
                store: rune_gpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

fn color_pass<'a>(
    encoder: &'a mut rune_gpu::CommandEncoder,
    view: &rune_gpu::TextureView,
    load: rune_gpu::LoadOp<rune_gpu::Color>,
) -> rune_gpu::RenderPass<'a> {
    encoder.begin_render_pass(&rune_gpu::RenderPassDescriptor {
        label: Some("picture"),
        color_attachments: &[Some(rune_gpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: rune_gpu::Operations {
                load,
                store: rune_gpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

pub(crate) fn check_size(size: [u32; 2]) -> Result<(), String> {
    let fits = size.iter().all(|side| (1..=MOST_SIDE).contains(side)) && area(size) <= MOST_PIXELS;
    if !fits {
        let [width, height] = size;
        return Err(format!(
            "Ink can’t draw a model at {width} × {height} pixels"
        ));
    }
    Ok(())
}

fn area([width, height]: [u32; 2]) -> u64 {
    u64::from(width) * u64::from(height)
}

/// About what a model takes in video memory, with its smaller textures and sky maps.
fn video_bytes(model: &Model) -> u64 {
    let points = size_of_val(&*model.vertices) + size_of_val(&*model.indices);
    let textures = model
        .textures
        .iter()
        .flatten()
        .map(|texture| texture.rgba.len());
    let maps = STANCES * SKY * (SKY_SIDE * SKY_SIDE) as usize * 2;
    (points + textures.sum::<usize>() * 4 / 3 + maps) as u64
}

/// Bytes in a row of a picture that is read back.
fn pitch(width: u32) -> u32 {
    (width * 4).next_multiple_of(rune_gpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// Looks at the whole model along a light.
fn cast_from(towards: Vec3, middle: Vec3, radius: f32) -> Mat4 {
    let up = if towards.y > 0.99 { Vec3::Z } else { Vec3::Y };
    // A little more than the model, so its edge never touches the edge of the map.
    let reach = radius * 1.03;
    let lens = directx::orthographic(-reach, reach, -reach, reach, 0., reach * 2.);
    lens * look_to_mat4(middle + towards * reach, -towards, up)
}

/// Directions spread evenly over everything above the ground.
fn sky() -> impl Iterator<Item = Vec3> {
    (0..SKY).map(|index| {
        let y = 0.03 + 0.96 * (index as f32 + 0.5) / SKY as f32;
        let turn = index as f32 * GOLDEN;
        let flat = (1. - y * y).sqrt();
        Vec3::new(turn.cos() * flat, y, turn.sin() * flat)
    })
}

/// Where in a pixel one of the averaged pictures looks, from its middle. A Halton sequence.
fn aside(index: usize) -> [f32; 2] {
    let halton = |base: usize| {
        let (mut left, mut part, mut sum) = (index + 1, 1., 0.);
        while left > 0 {
            part /= base as f32;
            sum += part * (left % base) as f32;
            left /= base;
        }
        sum - 0.5
    };
    [halton(2), halton(3)]
}
