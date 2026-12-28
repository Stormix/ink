//! Math shared by both ways of running a program, so they agree to the last bit.
//!
//! The functions avoid branches and library calls, which lets the compiler run several
//! pixels per instruction. They work in `f64` and round once, so a result is within one
//! step of the exact `f32` except near the zeros of `sin`, `cos` and `tan` far from zero.

use super::{Color, Math};
use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, FRAC_PI_4, LN_2, LOG2_E, PI, SQRT_2};

/// From here on every `f32` is whole.
const WHOLE: f32 = 8_388_608.;
/// Adding this to a small `f64` leaves the nearest whole number in its low bits.
const SHIFT: f64 = 6_755_399_441_055_744.;
/// Beyond this, reducing an angle in `f64` loses too much.
const MAX_ANGLE: f32 = 16_777_216.;
/// The bits of `sqrt(0.5)`.
const HALF_ROOT: u32 = 0x3f35_04f3;

macro_rules! horner {
    ($x:expr; $last:expr) => { $last };
    ($x:expr; $first:expr, $($rest:expr),+) => { $first + $x * horner!($x; $($rest),+) };
}

impl Math {
    /// Slow functions run only for the lanes in use. The rest always fill four.
    pub(super) fn per_lane(self) -> bool {
        matches!(
            self,
            Math::Sin
                | Math::Cos
                | Math::Tan
                | Math::Asin
                | Math::Acos
                | Math::Atan
                | Math::Atan2
                | Math::Exp
                | Math::Log
                | Math::Log2
                | Math::Pow
        )
    }

    /// The lane whose arguments give this lane's result. Lanes past the width of a slow
    /// function repeat the first, which keeps a scalar equal in all four.
    pub(super) fn lane(self, lane: u8, width: u8) -> u8 {
        if self.per_lane() && lane >= width {
            0
        } else {
            lane
        }
    }

    pub(super) fn run(self, args: [Color; 3], width: u8) -> Color {
        if self.per_lane() && width < 2 {
            let [a, b, c] = args.map(|arg| [arg[0]]);
            let mut out = [0.];
            self.apply([&a, &b, &c], &mut out);
            return [out[0]; 4];
        }
        let [a, b, c] = &args;
        let mut out = [0.; 4];
        self.apply([a, b, c], &mut out);
        std::array::from_fn(|lane| out[usize::from(self.lane(lane as u8, width))])
    }

    /// Always inlined, so a caller built for wider registers gets loops that use them.
    #[inline(always)]
    pub(super) fn apply<const N: usize>(self, [a, b, c]: [&[f32; N]; 3], out: &mut [f32; N]) {
        macro_rules! each {
            (|$x:ident| $value:expr) => {
                for (to, &$x) in out.iter_mut().zip(a) {
                    *to = $value;
                }
            };
            (|$x:ident, $y:ident| $value:expr) => {
                for ((to, &$x), &$y) in out.iter_mut().zip(a).zip(b) {
                    *to = $value;
                }
            };
            (|$x:ident, $y:ident, $z:ident| $value:expr) => {
                for (((to, &$x), &$y), &$z) in out.iter_mut().zip(a).zip(b).zip(c) {
                    *to = $value;
                }
            };
        }
        // Inputs outside the fast range are rare, so they are redone one at a time.
        macro_rules! ranged {
            (|$x:ident, $y:ident| $fits:expr, $fast:expr, $slow:expr) => {{
                each!(|$x, $y| $fast);
                let mut fits = true;
                for (&$x, &$y) in a.iter().zip(b) {
                    fits &= $fits;
                }
                if !fits {
                    for ((to, &$x), &$y) in out.iter_mut().zip(a).zip(b) {
                        if !$fits {
                            *to = $slow;
                        }
                    }
                }
            }};
        }
        match self {
            Math::Add => each!(|x, y| x + y),
            Math::Sub => each!(|x, y| x - y),
            Math::Mul => each!(|x, y| x * y),
            Math::Div => each!(|x, y| x / y),
            Math::Rem => each!(|x, y| x % y),
            Math::Mod => each!(|x, y| x - y * floor(x / y)),
            Math::Min => each!(|x, y| min(x, y)),
            Math::Max | Math::Or => each!(|x, y| max(x, y)),
            Math::Step => each!(|edge, x| flag(x >= edge)),
            Math::Lt => each!(|x, y| flag(x < y)),
            Math::Le => each!(|x, y| flag(x <= y)),
            Math::Eq => each!(|x, y| flag(x == y)),
            Math::Ne => each!(|x, y| flag(x != y)),
            Math::Abs => each!(|x| x.abs()),
            Math::Sign => each!(|x| if x == 0. { 0. } else { x.signum() }),
            Math::Floor => each!(|x| floor(x)),
            Math::Ceil => each!(|x| -floor(-x)),
            Math::Round => each!(|x| round(x)),
            Math::Trunc => each!(|x| floor(x.abs()).copysign(x)),
            Math::Fract => each!(|x| x - floor(x)),
            Math::Clamp => each!(|x, low, high| min(max(x, low), high)),
            Math::Mix => each!(|x, y, t| x + (y - x) * t),
            Math::Smoothstep => each!(|low, high, x| {
                let t = (x - low) / (high - low);
                // Equal edges can divide zero by zero, which GPUs clamp to zero.
                let t = if t > 0. { min(t, 1.) } else { 0. };
                t * t * (3. - 2. * t)
            }),
            Math::Sqrt => each!(|x| x.sqrt()),
            Math::Sin => ranged!(|x, _y| x.abs() <= MAX_ANGLE, turn(x).0 as f32, x.sin()),
            Math::Cos => ranged!(|x, _y| x.abs() <= MAX_ANGLE, turn(x).1 as f32, x.cos()),
            Math::Tan => ranged!(
                |x, _y| x.abs() <= MAX_ANGLE,
                {
                    let (sin, cos) = turn(x);
                    (sin / cos) as f32
                },
                x.tan()
            ),
            Math::Asin => ranged!(
                |x, _y| x.abs() <= 1.,
                angle(f64::from(x), across(x)),
                x.asin()
            ),
            Math::Acos => ranged!(
                |x, _y| x.abs() <= 1.,
                angle(across(x), f64::from(x)),
                x.acos()
            ),
            Math::Atan => ranged!(
                |x, _y| x.abs() <= f32::MAX,
                angle(f64::from(x), 1.),
                x.atan()
            ),
            Math::Atan2 => ranged!(
                |y, x| (y.abs() <= f32::MAX) & (x.abs() <= f32::MAX),
                angle(f64::from(y), f64::from(x)),
                y.atan2(x)
            ),
            Math::Exp => each!(|x| exp2(f64::from(x) * LOG2_E)),
            Math::Log => ranged!(|x, _y| normal(x), (log2(x) * LN_2) as f32, x.ln()),
            Math::Log2 => ranged!(|x, _y| normal(x), log2(x) as f32, x.log2()),
            Math::Pow => ranged!(
                |x, y| (normal(x) | ((x == 0.) & (y > 0.))) & (y.abs() <= f32::MAX),
                {
                    let power = exp2(f64::from(y) * log2(x));
                    if x == 0. { 0. } else { power }
                },
                x.powf(y)
            ),
        }
    }
}

#[inline(always)]
fn flag(yes: bool) -> f32 {
    if yes { 1. } else { 0. }
}

/// `f32::min` may return either zero for `min(0., -0.)`, so scalar and wide code can differ.
#[inline(always)]
#[allow(clippy::eq_op)]
fn min(a: f32, b: f32) -> f32 {
    if (a < b) | (b != b) { a } else { b }
}

#[inline(always)]
#[allow(clippy::eq_op)]
fn max(a: f32, b: f32) -> f32 {
    if (a > b) | (b != b) { a } else { b }
}

/// The same as `f32::floor`, which is a library call without SSE4.1.
#[inline(always)]
fn floor(x: f32) -> f32 {
    let near = (x.abs() + WHOLE - WHOLE).copysign(x);
    let down = if near > x { near - 1. } else { near };
    if x.abs() < WHOLE { down.copysign(x) } else { x }
}

/// Halves round away from zero.
#[inline(always)]
fn round(x: f32) -> f32 {
    let size = x.abs();
    let whole = floor(size);
    let whole = if size - whole >= 0.5 {
        whole + 1.
    } else {
        whole
    };
    whole.copysign(x)
}

#[inline(always)]
fn normal(x: f32) -> bool {
    (x >= f32::MIN_POSITIVE) & (x <= f32::MAX)
}

/// Sine and cosine.
#[inline(always)]
fn turn(x: f32) -> (f64, f64) {
    let x = f64::from(x);
    let shifted = x * FRAC_2_PI + SHIFT;
    let quarter = shifted.to_bits();
    let r = x - (shifted - SHIFT) * FRAC_PI_2;
    let z = r * r;
    let sin =
        r * horner!(z; 1., -1. / 6., 1. / 120., -1. / 5040., 1. / 362_880., -1. / 39_916_800.);
    let cos = horner!(
        z; 1., -1. / 2., 1. / 24., -1. / 720., 1. / 40_320., -1. / 3_628_800., 1. / 479_001_600.
    );
    let odd = quarter & 1 != 0;
    let (a, b) = if odd { (cos, sin) } else { (sin, cos) };
    // Bit 1 of the quarter turn, moved to the sign.
    let flip = |v: f64, quarter: u64| f64::from_bits(v.to_bits() ^ ((quarter & 2) << 62));
    (flip(a, quarter), flip(b, quarter.wrapping_add(1)))
}

/// Needs a positive normal number.
#[inline(always)]
fn log2(x: f32) -> f64 {
    let bits = x.to_bits().wrapping_sub(HALF_ROOT);
    let exponent = f64::from(bits as i32 >> 23);
    let rest = f64::from(f32::from_bits((bits & 0x007f_ffff) + HALF_ROOT));
    let s = (rest - 1.) / (rest + 1.);
    let z = s * s;
    let ln = 2. * s * horner!(z; 1., 1. / 3., 1. / 5., 1. / 7., 1. / 9., 1. / 11., 1. / 13.);
    exponent + ln * LOG2_E
}

#[inline(always)]
fn exp2(x: f64) -> f32 {
    // Past these the result is infinite or zero.
    let x = if x > 130. {
        130.
    } else if x < -152. {
        -152.
    } else {
        x
    };
    let shifted = x + SHIFT;
    let r = (x - (shifted - SHIFT)) * LN_2;
    let scale = f64::from_bits(shifted.to_bits().wrapping_add(1023) << 52);
    let part = horner!(
        r; 1., 1., 1. / 2., 1. / 6., 1. / 24., 1. / 120., 1. / 720., 1. / 5040., 1. / 40_320.,
        1. / 362_880.
    );
    (scale * part) as f32
}

/// The other side of a right triangle whose longest side is one.
#[inline(always)]
fn across(x: f32) -> f64 {
    let x = f64::from(x);
    ((1. - x) * (1. + x)).sqrt()
}

/// `atan2` for finite numbers.
#[inline(always)]
fn angle(y: f64, x: f64) -> f32 {
    let (a, b) = (y.abs(), x.abs());
    let steep = a > b;
    let (low, high) = if steep { (b, a) } else { (a, b) };
    let t = if high > 0. { low / high } else { 0. };
    let far = t > SQRT_2 - 1.;
    let t = if far { (t - 1.) / (t + 1.) } else { t };
    let z = t * t;
    let r = t * horner!(
        z; 1., -1. / 3., 1. / 5., -1. / 7., 1. / 9., -1. / 11., 1. / 13., -1. / 15., 1. / 17.,
        -1. / 19., 1. / 21., -1. / 23.
    );
    let r = if far { r + FRAC_PI_4 } else { r };
    let r = if steep { FRAC_PI_2 - r } else { r };
    let r = if x.is_sign_negative() { PI - r } else { r };
    (r as f32).copysign(y as f32)
}
