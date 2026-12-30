//! 3D models, which a paint draws from one side.

use super::{is_color, normalize, unit};
use serde::{Deserialize, Serialize};

/// The largest file of a model, in bytes.
pub const MODEL_BYTES: u64 = 64 * 1024 * 1024;
/// The asset type of a model.
pub const MODEL_MIME: &str = "model/gltf-binary";
/// Focal lengths in millimeters, for the longer side of the picture.
pub const MODEL_LENSES: std::ops::RangeInclusive<f32> = 8.0..=400.;
/// Straight up or down would leave no way to tell which side of the picture is up.
pub const MODEL_PITCH: f32 = 89.;
/// A light from below or along the ground would only show the side nobody sees.
pub const MODEL_LIGHT_PITCH: std::ops::RangeInclusive<f32> = 5.0..=89.;
/// How far away a camera and what it looks at can be, in the units of a model.
pub const MODEL_LENGTH: f32 = 1e7;
const MOST_BRIGHTNESS: f32 = 10.;
const MOST_ARTWORK: usize = 64;
/// Clips a view can hold at once.
pub const MODEL_POSES: usize = 16;

/// A model seen by a camera of its own. Views of one asset share its geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelView {
    pub asset: String,
    #[serde(default)]
    pub camera: ModelCamera,
    #[serde(default)]
    pub light: ModelLight,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artwork: Vec<ModelArtwork>,
    /// Where two clips move the same part, the later one does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub poses: Vec<ModelPose>,
}

/// A clip of the file, held at a moment. Motion can change the moment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelPose {
    pub clip: String,
    /// A share of its length, from 0 to 1.
    #[serde(default)]
    pub at: f32,
}

/// A layer that covers a material. It shows the way it is, wherever else it is in the document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelArtwork {
    /// The `ink_id` of the material, or its name when it has none.
    pub material: String,
    pub layer: String,
}

/// Circles a point. Angles are in degrees and lengths in the units of the model, with y up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModelCamera {
    /// Around the model, from its front to its right.
    pub yaw: f32,
    /// Above the horizon.
    pub pitch: f32,
    pub lens: f32,
    /// What it looks at. Without one it looks at the middle of the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<[f32; 3]>,
    /// Without one it is as close as fits the whole model in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<f32>,
    /// How soft things get in front of and behind what is in focus, from 0 to 1.
    #[serde(skip_serializing_if = "is_sharp")]
    pub blur: f32,
    /// What is sharp, from the nearest point of the model at 0 to the farthest at 1.
    #[serde(skip_serializing_if = "is_middle")]
    pub focus: f32,
}

fn is_sharp(blur: &f32) -> bool {
    *blur == 0.
}

fn is_middle(focus: &f32) -> bool {
    *focus == 0.5
}

impl Default for ModelCamera {
    fn default() -> Self {
        Self {
            yaw: 30.,
            pitch: 35.,
            lens: 70.,
            target: None,
            distance: None,
            blur: 0.,
            focus: 0.5,
        }
    }
}

/// The key light. A studio around the model fills in the rest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModelLight {
    pub yaw: f32,
    pub pitch: f32,
    pub color: String,
    pub strength: f32,
    /// How bright the studio is.
    pub fill: f32,
    /// How dark the shadow on the ground gets, from 0 to 1.
    pub shadow: f32,
}

impl Default for ModelLight {
    fn default() -> Self {
        Self {
            yaw: -38.,
            pitch: 52.,
            color: "#FFFFFF".into(),
            strength: 1.,
            fill: 1.,
            shadow: 0.75,
        }
    }
}

impl ModelView {
    pub fn new(asset: String) -> Self {
        Self {
            asset,
            camera: ModelCamera::default(),
            light: ModelLight::default(),
            artwork: vec![],
            poses: vec![],
        }
    }

    /// Covers a material with a layer.
    pub fn cover(&mut self, material: &str, layer: &str) {
        let mut artwork = self.artwork.iter_mut();
        match artwork.find(|art| art.material == material) {
            Some(art) => art.layer = layer.into(),
            None => self.artwork.push(ModelArtwork {
                material: material.into(),
                layer: layer.into(),
            }),
        }
    }

    pub(super) fn normalize_colors(&mut self) {
        normalize(&mut self.light.color);
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let Self {
            camera,
            light,
            artwork,
            poses,
            ..
        } = self;
        let is_angle = |angle: f32| angle.abs() <= 360.;
        let is_bright = |value: f32| (0.0..=MOST_BRIGHTNESS).contains(&value);
        if !is_angle(camera.yaw) || !is_angle(light.yaw) {
            return Err("the yaw of a model’s camera or light must be from -360 to 360".into());
        }
        if camera.pitch.abs() > MODEL_PITCH || camera.pitch.is_nan() {
            return Err("the pitch of a model’s camera must be from -89 to 89".into());
        }
        if !MODEL_LIGHT_PITCH.contains(&light.pitch) {
            return Err("the pitch of a model’s light must be from 5 to 89".into());
        }
        if !MODEL_LENSES.contains(&camera.lens) {
            return Err("the lens of a model’s camera must be from 8 to 400".into());
        }
        if !unit(camera.blur) || !unit(camera.focus) {
            return Err("the blur and focus of a model’s camera must be from 0 to 1".into());
        }
        let is_placed = camera
            .target
            .iter()
            .flatten()
            .all(|at| at.abs() <= MODEL_LENGTH)
            && camera
                .distance
                .is_none_or(|distance| distance > 0. && distance <= MODEL_LENGTH);
        if !is_placed {
            return Err("a model’s camera is too far away or has no distance".into());
        }
        let is_name = |name: &str| !name.trim().is_empty() && name.len() <= 8192;
        let is_once = |index: usize, material: &str| {
            artwork[..index].iter().all(|art| art.material != material)
        };
        let is_fine = artwork.len() <= MOST_ARTWORK
            && artwork.iter().enumerate().all(|(index, art)| {
                is_name(&art.material) && is_name(&art.layer) && is_once(index, &art.material)
            });
        if !is_fine {
            return Err("artwork on a model needs a material and the ID of a layer, once for each of up to 64 materials".into());
        }
        let is_once = |index: usize, clip: &str| poses[..index].iter().all(|own| own.clip != clip);
        let is_held = poses.len() <= MODEL_POSES
            && poses.iter().enumerate().all(|(index, pose)| {
                is_name(&pose.clip) && unit(pose.at) && is_once(index, &pose.clip)
            });
        if !is_held {
            return Err("poses of a model need a clip, once for each of up to 16 clips, and a moment from 0 to 1".into());
        }
        if !is_color(&light.color)
            || !is_bright(light.strength)
            || !is_bright(light.fill)
            || !unit(light.shadow)
        {
            return Err("a model’s light needs a color, a strength and fill from 0 to 10 and a shadow from 0 to 1".into());
        }
        Ok(())
    }
}
