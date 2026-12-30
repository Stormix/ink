use crate::Bounds;
use glam::{
    Mat4, Vec3,
    camera::rh::{proj::directx, view::look_to_mat4},
};

/// The width of the film a lens projects onto, in millimetres, as in Blender.
const FILM: f32 = 36.;
/// Looking straight down would leave no way to tell which side is up.
const MOST_PITCH: f32 = 89.;
/// Room around a model that was just framed, for its shadow.
const MARGIN: f32 = 1.12;

/// Circles a point. Angles are in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: [f32; 3],
    pub distance: f32,
    /// Around the model, from its front to its right.
    pub yaw: f32,
    /// Above the horizon.
    pub pitch: f32,
    /// Focal length in millimetres, for the longer side of the picture.
    pub lens: f32,
}

impl Camera {
    /// Looks at the middle of a model from this side, as close as fits it all in.
    pub fn framing(bounds: Bounds, yaw: f32, pitch: f32, lens: f32, aspect: f32) -> Self {
        let mut camera = Self {
            target: bounds.middle().into(),
            distance: 0.,
            yaw,
            pitch,
            lens,
        };
        let [right, up, back] = camera.axes();
        let [across, down] = camera.slopes(aspect);
        let reach = |corner: Vec3| {
            let from = corner - bounds.middle();
            let side = (from.dot(right).abs() / across).max(from.dot(up).abs() / down);
            side * MARGIN + from.dot(back)
        };
        let distance = bounds.corners().map(reach).into_iter().fold(0., f32::max);
        camera.distance = distance.max(bounds.radius() * 0.01);
        camera
    }

    /// Turns by a drag, in degrees.
    pub fn orbit(&mut self, yaw: f32, pitch: f32) {
        self.yaw = (self.yaw + yaw).rem_euclid(360.);
        self.pitch = (self.pitch + pitch).clamp(-MOST_PITCH, MOST_PITCH);
    }

    /// Slides what is at the target by a share of the picture, right and down.
    pub fn pan(&mut self, right: f32, down: f32, aspect: f32) {
        let [x, y, _] = self.axes();
        let [across, along] = self.slopes(aspect);
        let by = y * (down * along) - x * (right * across);
        self.target = (Vec3::from(self.target) + by * 2. * self.distance).into();
    }

    pub(crate) fn eye(&self) -> Vec3 {
        Vec3::from(self.target) + self.axes()[2] * self.distance
    }

    /// Right, up and towards the camera.
    fn axes(&self) -> [Vec3; 3] {
        let back = direction(self.yaw, self.pitch.clamp(-MOST_PITCH, MOST_PITCH));
        let right = Vec3::Y.cross(back).normalize();
        [right, back.cross(right), back]
    }

    /// How far the picture reaches from its middle at a distance of one, across and down.
    fn slopes(&self, aspect: f32) -> [f32; 2] {
        let long = FILM / 2. / self.lens.clamp(8., 400.);
        if aspect >= 1. {
            [long, long / aspect]
        } else {
            [long * aspect, long]
        }
    }

    pub(crate) fn projection(&self, bounds: Bounds, aspect: f32) -> Mat4 {
        let eye = self.eye();
        let [_, up, back] = self.axes();
        let depth = (eye - bounds.middle()).dot(back);
        // The shadow on the ground reaches further than the model.
        let far = (depth + bounds.radius() * 8.).max(bounds.radius());
        let near = (depth - bounds.radius() * 8.).max(far / 5000.);
        let [_, down] = self.slopes(aspect);
        let lens = directx::perspective(down.atan() * 2., aspect, near, far);
        lens * look_to_mat4(eye, -back, up)
    }
}

/// The key light. The studio around the model fills in the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub yaw: f32,
    pub pitch: f32,
    /// Linear sRGB from 0 to 1. `strength` says how bright it is.
    pub color: [f32; 3],
    pub strength: f32,
    /// How bright the studio is.
    pub fill: f32,
    /// How dark the shadow under the model gets, from 0 to 1.
    pub shadow: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            yaw: -38.,
            pitch: 52.,
            color: [1.; 3],
            strength: 1.,
            fill: 1.,
            shadow: 0.75,
        }
    }
}

impl Light {
    pub(crate) fn towards(&self) -> Vec3 {
        direction(self.yaw, self.pitch.clamp(5., MOST_PITCH))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub camera: Camera,
    pub light: Light,
}

fn direction(yaw: f32, pitch: f32) -> Vec3 {
    let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
    Vec3::new(
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        yaw.cos() * pitch.cos(),
    )
}
