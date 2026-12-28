//! Changes to a layer's finished picture: colour, a directional fade and a dissolve.

use super::{offset, unit};
use serde::{Deserialize, Serialize};

/// The smallest and largest grain of a dissolve.
pub const GRAIN: [f32; 2] = [0.25, 512.];

/// Colour controls from -1 to 1, where 0 changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Adjust {
    pub visible: bool,
    /// Two stops of light either way.
    pub exposure: f32,
    pub contrast: f32,
    /// Lifts or lowers the light tones. Black and white stay.
    pub highlights: f32,
    /// Lifts or lowers the dark tones. Black and white stay.
    pub shadows: f32,
    /// Towards orange, or towards blue below 0.
    pub warmth: f32,
    /// -1 is grayscale.
    pub saturation: f32,
}

impl Default for Adjust {
    fn default() -> Self {
        Self {
            visible: true,
            exposure: 0.,
            contrast: 0.,
            highlights: 0.,
            shadows: 0.,
            warmth: 0.,
            saturation: 0.,
        }
    }
}

impl Adjust {
    fn values(&self) -> [f32; 6] {
        [
            self.exposure,
            self.contrast,
            self.highlights,
            self.shadows,
            self.warmth,
            self.saturation,
        ]
    }
}

/// Makes a layer clearer along a line through its box. The line touches opposite corners, like a
/// linear gradient's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fade {
    pub visible: bool,
    /// Where it fades to, in degrees clockwise from the right.
    pub angle: f32,
    /// Fractions of the line. The layer is whole before `start` and at `opacity` after `end`.
    pub start: f32,
    pub end: f32,
    pub opacity: f32,
}

impl Default for Fade {
    fn default() -> Self {
        Self {
            visible: true,
            angle: 90.,
            start: 0.5,
            end: 1.,
            opacity: 0.,
        }
    }
}

/// Takes out grains of a layer. The same grains go first whenever `amount` grows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dissolve {
    pub visible: bool,
    /// The share that is gone.
    pub amount: f32,
    /// The side of a grain, in the layer's own units.
    pub size: f32,
    /// Another number takes out other grains.
    pub seed: u32,
}

impl Default for Dissolve {
    fn default() -> Self {
        Self {
            visible: true,
            amount: 0.5,
            size: 2.,
            seed: 0,
        }
    }
}

/// What is left to do to a layer's picture, without anything hidden or neutral.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Finish {
    pub adjust: Option<Adjust>,
    pub fade: Option<Fade>,
    pub dissolve: Option<Dissolve>,
}

impl Finish {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Between two finishes. A missing part starts or ends where it changes nothing.
    pub fn toward(&self, to: &Self, at: f32) -> Self {
        let mix = |from: f32, to: f32| from + (to - from) * at;
        let adjust = ends(self.adjust, to.adjust, |_| Adjust::default());
        let fade = ends(self.fade, to.fade, |fade| Fade {
            opacity: 1.,
            ..fade
        });
        let dissolve = ends(self.dissolve, to.dissolve, |dissolve| Dissolve {
            amount: 0.,
            ..dissolve
        });
        Self {
            adjust: adjust.map(|[from, to]| Adjust {
                visible: true,
                exposure: mix(from.exposure, to.exposure),
                contrast: mix(from.contrast, to.contrast),
                highlights: mix(from.highlights, to.highlights),
                shadows: mix(from.shadows, to.shadows),
                warmth: mix(from.warmth, to.warmth),
                saturation: mix(from.saturation, to.saturation),
            }),
            fade: fade.map(|[from, to]| {
                // The short way round.
                let turn = (to.angle - from.angle + 180.).rem_euclid(360.) - 180.;
                Fade {
                    visible: true,
                    angle: from.angle + turn * at,
                    start: mix(from.start, to.start),
                    end: mix(from.end, to.end),
                    opacity: mix(from.opacity, to.opacity),
                }
            }),
            dissolve: dissolve.map(|[from, to]| Dissolve {
                visible: true,
                amount: mix(from.amount, to.amount),
                size: mix(from.size, to.size).max(GRAIN[0]),
                seed: to.seed,
            }),
        }
    }
}

fn ends<T: Copy>(from: Option<T>, to: Option<T>, idle: impl Fn(T) -> T) -> Option<[T; 2]> {
    match (from, to) {
        (None, None) => None,
        (Some(from), None) => Some([from, idle(from)]),
        (None, Some(to)) => Some([idle(to), to]),
        (Some(from), Some(to)) => Some([from, to]),
    }
}

impl super::Appearance {
    pub fn finish(&self) -> Finish {
        let adjusts = |adjust: &Adjust| adjust.visible && adjust.values() != [0.; 6];
        Finish {
            adjust: self.adjust.filter(adjusts),
            fade: self.fade.filter(|fade| fade.visible && fade.opacity < 1.),
            dissolve: self.dissolve.filter(|own| own.visible && own.amount > 0.),
        }
    }

    pub fn set_finish(&mut self, finish: Finish) {
        self.adjust = finish.adjust;
        self.fade = finish.fade;
        self.dissolve = finish.dissolve;
    }

    pub(super) fn validate_finish(&self) -> Result<(), String> {
        let signed = |value: f32| (-1.0..=1.0).contains(&value);
        if self
            .adjust
            .is_some_and(|adjust| !adjust.values().into_iter().all(signed))
        {
            return Err("colour adjustments must be from -1 to 1".into());
        }
        if self.fade.is_some_and(|fade| {
            !(offset(fade.angle)
                && unit(fade.start)
                && unit(fade.end)
                && unit(fade.opacity)
                && fade.start <= fade.end)
        }) {
            return Err("a fade's start, end and opacity must be from 0 to 1, in order".into());
        }
        if self.dissolve.is_some_and(|dissolve| {
            !(unit(dissolve.amount) && (GRAIN[0]..=GRAIN[1]).contains(&dissolve.size))
        }) {
            return Err(format!(
                "a dissolve needs an amount from 0 to 1 and a size from {} to {}",
                GRAIN[0], GRAIN[1]
            ));
        }
        Ok(())
    }

    pub(super) fn scale_finish(&mut self, by: f32) {
        if let Some(dissolve) = &mut self.dissolve {
            dissolve.size = (dissolve.size * by).clamp(GRAIN[0], GRAIN[1]);
        }
    }
}
