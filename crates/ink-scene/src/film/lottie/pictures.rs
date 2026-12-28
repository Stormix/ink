//! Pictures of the layers that Lottie has no shapes for, in the space of the layer itself, so that
//! its own movement stays a track.

use super::super::{FilmError, frames::Stage};
use crate::{Item, Scene, geometry, light, measure_reach, paint};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ExtendedColorType, ImageEncoder, codecs::jpeg::JpegEncoder, codecs::png::PngEncoder};
use ink_model::{Blend, Rect};
use serde_json::{Value, json};
use tiny_skia::Transform;

/// The most pixels one picture may have. Larger ones are drawn at a lower scale.
const MOST_PIXELS: f32 = 16_000_000.;
const JPEG_QUALITY: u8 = 88;

/// A layer alone at the origin, without its own place, opacity and blending. With `whole`,
/// everything in it comes along.
pub fn alone(scene: &Scene, index: usize, whole: bool) -> Option<Scene> {
    let back = scene.items[index].world.invert()?;
    let mut items: Vec<Item> = if whole {
        let inside = scene.items[index + 1..].iter();
        let inside = inside
            .take_while(|item| item.parent_index.is_some_and(|parent| parent >= index))
            .count();
        scene.items[index..=index + inside].to_vec()
    } else {
        vec![scene.items[index].clone()]
    };
    for item in &mut items {
        item.world = back.pre_concat(item.world);
        item.bounds = geometry::cover(item.world, item.frame());
        item.light = item.light.map(|own| light::turned(own, back));
        item.parent_index = item
            .parent_index
            .and_then(|parent| parent.checked_sub(index));
        item.children.iter_mut().for_each(|child| *child -= index);
    }
    let root = &mut items[0];
    root.world = Transform::identity();
    root.bounds = root.frame();
    root.parent = None;
    root.parent_index = None;
    root.node.opacity = 1.;
    root.node.appearance.blend = Blend::Normal;
    if !whole {
        root.children.clear();
    }
    for index in (0..items.len()).rev() {
        measure_reach(&mut items, index);
    }
    let ids = items.iter().enumerate();
    Some(Scene {
        index: ids.map(|(at, item)| (item.node.id.clone(), at)).collect(),
        images: scene.images.clone(),
        videos: scene.videos.clone(),
        shaders: scene.shaders.clone(),
        seconds: scene.seconds,
        depth: scene.depth,
        items,
        ..Scene::default()
    })
}

pub struct Picture {
    pub id: String,
    /// The layer, and whether what is in it comes along. The whole stage without one.
    pub layer: Option<(usize, bool)>,
    /// In the space of the layer.
    pub area: Rect,
    pub scale: f32,
    pub size: [u32; 2],
    pub moves: bool,
}

impl Picture {
    /// Room for an area at a scale, on whole pixels.
    pub fn new(id: String, layer: (usize, bool), area: Rect, scale: f32, moves: bool) -> Self {
        let most = (MOST_PIXELS / (area.width * area.height).max(1.)).sqrt();
        let scale = scale.min(most);
        let side = |length: f32| (length * scale).ceil().clamp(1., 32_000.);
        let (left, top) = (
            (area.x * scale).floor() / scale,
            (area.y * scale).floor() / scale,
        );
        let size = [
            side(area.x + area.width - left),
            side(area.y + area.height - top),
        ];
        Self {
            id,
            layer: Some(layer),
            area: Rect {
                x: left,
                y: top,
                width: size[0] / scale,
                height: size[1] / scale,
            },
            scale,
            size: size.map(|side| side as u32),
            moves,
        }
    }

    pub fn pixels(&self) -> u64 {
        u64::from(self.size[0]) * u64::from(self.size[1])
    }

    /// The picture at the moment of a scene, as a data address.
    pub fn draw(&self, scene: &Scene, stage: &Stage) -> Result<String, String> {
        let [width, height] = self.size;
        let rgba = match self.layer {
            None => stage.draw(scene)?,
            Some((index, whole)) => {
                let scene = alone(scene, index, whole).ok_or("A layer is too thin to draw")?;
                let pixels = paint::render(&scene, &[0], self.area, self.scale, width, height)?;
                pixels.take_demultiplied()
            }
        };
        encode(&rgba, width, height, self.moves)
    }

    pub fn asset(&self, id: &str, source: String) -> Value {
        let [width, height] = self.size;
        json!({ "id": id, "w": width, "h": height, "u": "", "p": source, "e": 1 })
    }
}

/// PNG, or JPEG for the many frames of something that covers everything behind it.
fn encode(rgba: &[u8], width: u32, height: u32, many: bool) -> Result<String, String> {
    let failed = |error: image::ImageError| format!("Could not encode a picture: {error}");
    let mut bytes = Vec::new();
    let is_solid = many && rgba.chunks_exact(4).all(|pixel| pixel[3] == 255);
    if is_solid {
        let rgb = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]);
        JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
            .encode(
                &rgb.collect::<Vec<_>>(),
                width,
                height,
                ExtendedColorType::Rgb8,
            )
            .map_err(failed)?;
    } else {
        PngEncoder::new(&mut bytes)
            .write_image(rgba, width, height, ExtendedColorType::Rgba8)
            .map_err(failed)?;
    }
    let mime = if is_solid { "image/jpeg" } else { "image/png" };
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// The frames of a picture that moves. Those that look the same share an image.
pub struct Sequence {
    images: Vec<(String, u32)>,
}

impl Sequence {
    pub fn new() -> Self {
        Self { images: Vec::new() }
    }

    /// Returns how many bytes it added.
    pub fn add(&mut self, frame: u32, source: String) -> usize {
        if self.images.last().is_some_and(|(last, _)| *last == source) {
            return 0;
        }
        let size = source.len();
        self.images.push((source, frame));
        size
    }

    /// The images, and the composition that shows them in turn.
    pub fn write(self, picture: &Picture, end: u32, assets: &mut Vec<Value>) {
        let starts: Vec<u32> = self.images.iter().map(|(_, start)| *start).collect();
        let mut layers = Vec::new();
        for (index, (source, start)) in self.images.into_iter().enumerate() {
            let id = format!("{}-{index}", picture.id);
            let until = starts.get(index + 1).copied().unwrap_or(end);
            layers.push(json!({
                "ddd": 0, "ty": 2, "ind": index + 1, "nm": id, "refId": id, "sr": 1, "ao": 0,
                "bm": 0, "st": 0, "ip": start, "op": until,
                "ks": super::still_place([0., 0.], [1., 1.]),
            }));
            assets.push(picture.asset(&id, source));
        }
        assets.push(json!({ "id": picture.id, "layers": layers }));
    }
}

pub fn too_many(pixels: u64, most: u64) -> Result<(), FilmError> {
    if pixels <= most {
        return Ok(());
    }
    Err(FilmError::TooLarge(
        "Too much of this has to become images for Lottie. Choose MP4 or WebM, a smaller scale or \
         a shorter length"
            .into(),
    ))
}
