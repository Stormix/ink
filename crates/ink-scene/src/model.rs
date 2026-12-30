//! 3D models, drawn as pictures at the size they show at.

use crate::{Image, Item, Scene};
use ink_mesh::{Artwork, Bounds, Camera, Light, Look, Model, Pose, Print, Quality, View};
use ink_model::{
    Asset, MODEL_MIME, ModelCamera, ModelLight, ModelPose, ModelView, Source, color_channels, decode_channel,
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// The longest side of a picture. Zooming in further enlarges it.
const MOST_SIDE: f32 = 4096.;
const DRAFT_SIDE: f32 = 1600.;
/// Drafts to keep, since layers that share a model can change together. Small ones are kept until
/// they take this many bytes.
const DRAFTS: usize = 6;
const DRAFT_BYTES: usize = 64 << 20;
/// Bytes of pictures to keep for each model, to draw tiles of the same view from.
const KEPT_BYTES: usize = 192 << 20;
/// How long the canvas waits before it tries again after a failure.
const PAUSE: Duration = Duration::from_secs(5);

pub type OpenModel = Result<Arc<Model>, String>;

/// What a picture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    /// The canvas, for a moment.
    Draft,
    /// The canvas.
    Final,
    /// A file or an agent, which always gets a new try.
    Export,
}

impl Need {
    pub fn quality(self) -> Quality {
        match self {
            Self::Draft => Quality::Draft,
            Self::Final | Self::Export => Quality::Final,
        }
    }
}

/// A model and the pictures of it that were drawn last.
#[derive(Debug)]
pub(crate) struct Pictures {
    glb: Arc<[u8]>,
    read: OnceLock<OpenModel>,
    is_wanted: AtomicBool,
    /// What was used last is at the end. Tiles beside each other wait here for the same one.
    drawn: Mutex<Drawn>,
}

#[derive(Debug, Default)]
struct Drawn {
    kept: Vec<(Shot, Arc<Image>)>,
    failed: Option<(Shot, String, Instant)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Shot {
    view: View,
    size: [u32; 2],
    quality: Quality,
    worn: Vec<Worn>,
    poses: Vec<Pose>,
}

/// Artwork on a material. Artwork that changed never comes back, so a picture doesn't hold it.
#[derive(Clone, Debug)]
struct Worn {
    material: String,
    artwork: Weak<Artwork>,
}

impl PartialEq for Worn {
    fn eq(&self, other: &Self) -> bool {
        self.material == other.material && self.artwork.ptr_eq(&other.artwork)
    }
}

impl Shot {
    fn bytes(&self) -> usize {
        // With its smaller copies.
        self.size[0] as usize * self.size[1] as usize * 4 * 4 / 3
    }

    fn shows(&self, wanted: &Self) -> bool {
        let is_good = self.quality == Quality::Final || wanted.quality == Quality::Draft;
        is_good && (self.view, self.size) == (wanted.view, wanted.size)
            && (&self.worn, &self.poses) == (&wanted.worn, &wanted.poses)
    }
}

impl Pictures {
    pub fn of(glb: Arc<[u8]>) -> Self {
        Self {
            glb,
            read: OnceLock::new(),
            is_wanted: AtomicBool::new(false),
            drawn: Mutex::default(),
        }
    }

    fn model(&self) -> &OpenModel {
        self.read.get_or_init(|| read(&self.glb))
    }

    fn drawn(&self) -> MutexGuard<'_, Drawn> {
        self.drawn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn picture(
        &self,
        view: &ModelView,
        size: [f32; 2],
        scale: f32,
        need: Need,
        prints: &[Print],
    ) -> Drawing {
        let model = self.model().as_ref().map_err(String::clone)?;
        let [width, height] = size;
        let quality = need.quality();
        let most = match quality {
            Quality::Draft => DRAFT_SIDE,
            Quality::Final => MOST_SIDE,
        };
        let scale = scale.min(most / width.max(height));
        let worn = |print: &Print| Worn {
            material: print.material.clone(),
            artwork: Arc::downgrade(&print.artwork),
        };
        let pose = |pose: &ModelPose| Pose {
            clip: pose.clip.clone(),
            at: pose.at,
        };
        let shot = Shot {
            view: View {
                camera: model_camera(&view.camera, model.bounds(), width / height),
                light: light(&view.light),
            },
            size: size.map(|side| (side * scale).round().max(1.) as u32),
            quality,
            worn: prints.iter().map(worn).collect(),
            poses: view.poses.iter().map(pose).collect(),
        };
        let mut drawn = self.drawn();
        if let Some(index) = drawn.kept.iter().rposition(|(kept, _)| kept.shows(&shot)) {
            let kept = drawn.kept.remove(index);
            let image = kept.1.clone();
            drawn.kept.push(kept);
            return Ok(image);
        }
        if need != Need::Export
            && let Some((failed, error, at)) = &drawn.failed
            && *failed == shot
            && at.elapsed() < PAUSE
        {
            return Err(error.clone());
        }
        let look = Look {
            prints,
            poses: &shot.poses,
        };
        let picture = ink_mesh::draw(model, &shot.view, shot.size, quality, look);
        let picture = picture.and_then(|picture| {
            let image = Image::from_rgba(picture.width, picture.height, picture.rgba);
            image.ok_or("The picture is empty".into())
        });
        let image = match picture {
            Ok(image) => Arc::new(image),
            Err(error) => {
                drawn.failed = Some((shot, error.clone(), Instant::now()));
                return Err(error);
            }
        };
        let is_worn = |worn: &Worn| worn.artwork.strong_count() > 0;
        drawn.kept.retain(|(shot, _)| shot.worn.iter().all(is_worn));
        drawn.kept.push((shot, image.clone()));
        let is_draft = |(shot, _): &(Shot, _)| shot.quality == Quality::Draft;
        let is_crowded = |kept: &[(Shot, _)]| {
            let drafts = || kept.iter().filter(|kept| is_draft(kept));
            let bytes = drafts().map(|(shot, _)| shot.bytes()).sum::<usize>();
            drafts().count() > DRAFTS && bytes > DRAFT_BYTES
        };
        while is_crowded(&drawn.kept) {
            let oldest = drawn.kept.iter().position(is_draft).unwrap_or_default();
            drawn.kept.remove(oldest);
        }
        let bytes = |kept: &[(Shot, _)]| kept.iter().map(|(shot, _)| shot.bytes()).sum::<usize>();
        while drawn.kept.len() > 1 && bytes(&drawn.kept) > KEPT_BYTES {
            drawn.kept.remove(0);
        }
        Ok(image)
    }
}

type Drawing = Result<Arc<Image>, String>;

/// Reads a file once for as long as something holds the model, whichever picture asks.
fn read(glb: &Arc<[u8]>) -> OpenModel {
    type Known = Vec<(Weak<[u8]>, Weak<Model>)>;
    static READ: Mutex<Known> = Mutex::new(vec![]);
    let known = || READ.lock().unwrap_or_else(PoisonError::into_inner);
    let is_it = |of: &Weak<[u8]>| of.upgrade().is_some_and(|of| Arc::ptr_eq(&of, glb));
    let found = known()
        .iter()
        .find(|(of, _)| is_it(of))
        .and_then(|(_, model)| model.upgrade());
    if let Some(model) = found {
        return Ok(model);
    }
    let model = Arc::new(Model::read(glb)?);
    let mut known = known();
    known.retain(|(_, model)| model.strong_count() > 0);
    known.push((Arc::downgrade(glb), Arc::downgrade(&model)));
    Ok(model)
}

/// Blocking. What a model paint shows in a box, at `scale` pixels for each unit of the box. `None`
/// for other paints and for a box with no room.
pub(crate) fn picture(
    scene: &Scene,
    source: &Source,
    size: [f32; 2],
    scale: f32,
    need: Need,
    prints: &[Print],
) -> Option<Drawing> {
    let Source::Model { model: view } = source else {
        return None;
    };
    let pictures = scene.images.get(&view.asset)?.model.as_ref()?;
    if !size.iter().all(|side| *side > 0.) || scale <= 0. {
        return None;
    }
    let drawing = pictures.picture(view, size, scale, need, prints);
    Some(drawing.map_err(|error| format!("Can’t draw a 3D model: {error}")))
}

impl Scene {
    /// With the size each shows at, which motion can change from outside the layer.
    fn models(&self) -> impl Iterator<Item = (&ModelView, f32, f32)> {
        let size = |item: &Item| {
            let (x, y) = item.world.get_scale();
            let round = |side: f32| (side * 100.).round();
            (round(item.local.width * x), round(item.local.height * y))
        };
        let items = self.items.iter().filter(|item| item.visible);
        items.flat_map(move |item| {
            let (width, height) = size(item);
            let models = item.node.appearance.models();
            models.map(move |model| (model, width, height))
        })
    }

    /// Whether every model shows the way it does in `other`.
    pub fn shows_models_like(&self, other: &Self) -> bool {
        let mut items = self.items.iter().filter(|item| item.visible);
        self.models().eq(other.models())
            && items.all(|item| {
                let is_bare = |model: &ModelView| model.artwork.is_empty();
                item.node.appearance.models().all(is_bare)
                    || self.patterns.match_on(&other.patterns, &item.node)
            })
    }

    /// Uses what was drawn of layers that patterns and models show in `old`, where they look the same.
    pub fn keep_pictures(&mut self, old: &Self) {
        if self.patterns.is_empty() || Arc::ptr_eq(&self.patterns, &old.patterns) {
            return;
        }
        let mut patterns = (*self.patterns).clone();
        patterns.keep_pictures(&old.patterns);
        self.patterns = Arc::new(patterns);
    }

    /// Whether `layer` shows a layer that it is in.
    pub fn shows_itself(&self, layer: &str, source: &str) -> bool {
        self.patterns.is_loop(layer, source)
    }

    /// Draws models quickly instead of well, for a picture that is replaced within a moment.
    pub fn hurry(&mut self) {
        self.hurried = true;
    }

    pub fn is_hurried(&self) -> bool {
        self.hurried
    }

    /// A model that a layer shows, once something has read it.
    pub fn opened_model(&self, asset: &str) -> Option<&OpenModel> {
        self.images.get(asset)?.model.as_ref()?.read.get()
    }

    /// Reads a model for `opened_model` on another thread, unless that was asked before. `done`
    /// runs on that thread.
    pub fn want_model(&self, asset: &str, done: impl FnOnce() + Send + 'static) {
        let Some(image) = self.images.get(asset).cloned() else {
            return;
        };
        let is_new = |model: &Pictures| {
            model.read.get().is_none() && !model.is_wanted.swap(true, Ordering::Relaxed)
        };
        if image.model.as_ref().is_some_and(is_new) {
            thread::spawn(move || {
                image.model.as_ref().map(Pictures::model);
                done();
            });
        }
    }
}

/// Blocking. Reads a model. Pictures use the result while it is held.
pub fn open_model(asset: &Asset) -> OpenModel {
    if asset.mime != MODEL_MIME {
        return Err("This file isn’t a 3D model".into());
    }
    read(&asset.data)
}

/// The camera with what the document leaves open filled in, for a box this many times as wide as
/// it is high.
pub fn model_camera(camera: &ModelCamera, bounds: Bounds, aspect: f32) -> Camera {
    let framed = Camera::framing(bounds, camera.yaw, camera.pitch, camera.lens, aspect);
    Camera {
        target: camera.target.unwrap_or(framed.target),
        distance: camera.distance.unwrap_or(framed.distance),
        blur: camera.blur,
        focus: camera.focus,
        ..framed
    }
}

fn light(light: &ModelLight) -> Light {
    let [r, g, b, _] = color_channels(&light.color);
    Light {
        yaw: light.yaw,
        pitch: light.pitch,
        color: [r, g, b].map(decode_channel),
        strength: light.strength,
        fill: light.fill,
        shadow: light.shadow,
    }
}
