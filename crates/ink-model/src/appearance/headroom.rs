//! Light above white. `Appearance::headroom` says how many stops brighter than its SDR look a
//! finished layer gets, with its children, where a screen or file can hold that.
//!
//! A second picture beside the ordinary one, the gain map, holds the stops of every pixel.

use super::{Appearance, Blend, EffectKind, Mix, Source, color_space::channels};
use crate::{Fill, Node};

/// Three stops is eight times white. Few screens reach further, and eight bits get coarse there.
pub const MAX_HEADROOM: f32 = 3.;

/// The value in a gain map for a number of stops.
pub fn headroom_level(stops: f32) -> u8 {
    (stops.clamp(0., MAX_HEADROOM) / MAX_HEADROOM * 255.).round() as u8
}

/// The gray that stands for a level, as clear as `color` is.
pub fn level_code(color: &str, level: u8) -> String {
    let alpha = channels(color).map_or(255, |[.., alpha]| alpha);
    if alpha == 255 {
        format!("#{level:02X}{level:02X}{level:02X}")
    } else {
        format!("#{level:02X}{level:02X}{level:02X}{alpha:02X}")
    }
}

/// Something that blends with what is behind it keeps the light there, unless it has more.
fn keep_light(blend: &mut Blend) {
    if *blend != Blend::Normal {
        *blend = Blend::Lighten;
    }
}

impl Appearance {
    pub(super) fn validate_headroom(&self) -> Result<(), String> {
        match self.headroom {
            Some(stops) if !(0. ..=MAX_HEADROOM).contains(&stops) => {
                Err(format!("headroom is 0 to {MAX_HEADROOM} stops above white"))
            }
            _ => Ok(()),
        }
    }

    fn paint_level(&mut self, level: u8) {
        let set = |color: &mut String| *color = level_code(color, level);
        let mix = |mix: &mut Mix| keep_light(&mut mix.blend);
        mix(&mut self.fill);
        mix(&mut self.shadow);
        mix(&mut self.stroke.base);
        keep_light(&mut self.blend);
        for paint in self.fills.iter_mut().chain(&mut self.stroke.paints) {
            keep_light(&mut paint.blend);
            match &mut paint.source {
                Source::Solid { color } => set(color),
                Source::Gradient { stops, .. } => {
                    stops.iter_mut().for_each(|stop| set(&mut stop.color));
                }
                Source::Mesh { mesh } => {
                    let points = mesh.points.iter_mut();
                    points.for_each(|point| set(&mut point.color));
                }
                // The painter flattens their pixels.
                Source::Image { .. } | Source::Shader { .. } | Source::Model { .. } => {}
            }
        }
        for glow in self.outer_glow.iter_mut().chain(&mut self.inner_glow) {
            set(&mut glow.color);
            keep_light(&mut glow.blend);
        }
        if let Some(bevel) = &mut self.bevel {
            set(&mut bevel.highlight);
            set(&mut bevel.shade);
        }
        if let Some(noise) = &mut self.noise {
            noise.colors.iter_mut().for_each(set);
        }
        for effect in &mut self.effects {
            match &mut effect.kind {
                EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => {
                    set(&mut shadow.color);
                    keep_light(&mut shadow.blend);
                }
                EffectKind::Glass(glass) => {
                    set(&mut glass.tint);
                    glass.light = 0.;
                }
                EffectKind::Shader(shader) => keep_light(&mut shader.blend),
                _ => {}
            }
        }
        // These change colors and not how much of the layer shows.
        self.adjust = None;
    }
}

impl Node {
    /// Paints the same shapes in the gray for one level of a gain map.
    pub fn paint_level(&mut self, level: u8) {
        match &mut self.fill {
            Some(Fill::Solid { color }) => *color = level_code(color, level),
            Some(Fill::Linear { stops, .. } | Fill::Radial { stops, .. }) => {
                for stop in stops {
                    stop.color = level_code(&stop.color, level);
                }
            }
            Some(Fill::Image { .. }) | None => {}
        }
        let stroke = self.stroke.iter_mut().map(|stroke| &mut stroke.color);
        let shadow = self.shadow.iter_mut().map(|shadow| &mut shadow.color);
        for color in stroke.chain(shadow) {
            *color = level_code(color, level);
        }
        self.appearance.paint_level(level);
    }
}
