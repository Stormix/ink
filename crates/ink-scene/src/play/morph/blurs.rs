//! Blurs between two views.

use super::mix::number;
use ink_model::{BlurEffect, MotionBlur, ProgressiveBlur};

/// No blur, which can turn into this one along the same line.
pub fn idle(blur: &BlurEffect) -> BlurEffect {
    BlurEffect {
        radius: 0.,
        progressive: blur
            .progressive
            .map(|ramp| ProgressiveBlur { start: 0., ..ramp }),
    }
}

pub fn blur(from: &BlurEffect, to: &BlurEffect, at: f32) -> BlurEffect {
    // An even blur has the same radius at both ends of any line.
    let even = |blur: &BlurEffect, ramp: ProgressiveBlur| ProgressiveBlur {
        start: blur.radius,
        ..ramp
    };
    let ramps = match (from.progressive, to.progressive) {
        (None, None) => None,
        (Some(first), None) => Some((first, even(to, first))),
        (None, Some(last)) => Some((even(from, last), last)),
        (Some(first), Some(last)) => Some((first, last)),
    };
    BlurEffect {
        radius: number(from.radius, to.radius, at),
        progressive: ramps.map(|(from, to)| ProgressiveBlur {
            start: number(from.start, to.start, at),
            angle: number(from.angle, to.angle, at),
            from: number(from.from, to.from, at),
            to: number(from.to, to.to, at),
        }),
    }
}

pub fn motion(from: Option<MotionBlur>, to: Option<MotionBlur>, at: f32) -> Option<MotionBlur> {
    let still = |blur: MotionBlur| MotionBlur { length: 0., ..blur };
    let [from, to] = [from, to].map(|blur| blur.filter(MotionBlur::shows));
    let (from, to) = match (from, to) {
        (None, None) => return None,
        (Some(from), None) => (from, still(from)),
        (None, Some(to)) => (still(to), to),
        (Some(from), Some(to)) => (from, to),
    };
    Some(MotionBlur {
        visible: true,
        length: number(from.length, to.length, at),
        angle: number(from.angle, to.angle, at),
    })
}
