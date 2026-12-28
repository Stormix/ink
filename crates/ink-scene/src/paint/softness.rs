//! Blurs with a direction. A progressive blur mixes copies of the layer that are blurred evenly by
//! the same code as any other blur.

use super::effect::soften;
use crate::Item;
use ink_model::{BlurEffect, EffectKind, MotionBlur, Node, ProgressiveBlur, Rect};
use std::collections::BTreeMap;
use tiny_skia::{Pixmap, Transform};

/// Most evenly blurred copies that one progressive blur goes through.
const MOST_STEPS: f32 = 8.;

fn motion(node: &Node) -> Option<MotionBlur> {
    node.appearance.motion_blur.filter(MotionBlur::shows)
}

pub(crate) fn has_motion(node: &Node) -> bool {
    motion(node).is_some()
}

/// Whether the finished layer has a blur that SVG and CSS filters can't express.
pub(crate) fn is_directional(node: &Node, effects: &[EffectKind]) -> bool {
    has_motion(node)
        || effects
            .iter()
            .any(|effect| matches!(effect, EffectKind::LayerBlur(blur) if blur.ramp().is_some()))
}

/// How far motion blur smears a layer, from one end to the other, in the world.
fn travel(node: &Node, world: Transform) -> [f32; 2] {
    let Some(blur) = motion(node) else {
        return [0.; 2];
    };
    let (sin, cos) = blur.angle.to_radians().sin_cos();
    [
        (world.sx * cos + world.kx * sin) * blur.length,
        (world.ky * cos + world.sy * sin) * blur.length,
    ]
}

/// Grows what a layer covers by its motion blur.
pub(super) fn spread(node: &Node, world: Transform, reach: Rect) -> Rect {
    let [x, y] = travel(node, world).map(|length| length.abs() / 2.);
    Rect {
        x: reach.x - x,
        y: reach.y - y,
        width: reach.width + x * 2.,
        height: reach.height + y * 2.,
    }
}

/// Pixels around a view that motion blur brings into it.
pub(super) fn margin(item: &Item, scale: f32) -> f32 {
    let [x, y] = travel(&item.node, item.world).map(|length| length.abs() / 2. * scale);
    match x.max(y) {
        0. => 0.,
        // It averages twice, and each time reads between pixels, which takes in the next one.
        far => far + 2.,
    }
}

/// Applies the layer's own blurs to its finished pixels. `map` goes from the world to them.
pub(super) fn finish(pixmap: &mut Pixmap, item: &Item, effects: &[EffectKind], map: Transform) {
    let blurs = effects.iter().filter_map(|effect| match effect {
        EffectKind::LayerBlur(blur) => Some(blur),
        _ => None,
    });
    let (changing, even): (Vec<&BlurEffect>, Vec<&BlurEffect>) =
        blurs.partition(|blur| blur.ramp().is_some());
    let squares = even.iter().map(|blur| blur.radius * blur.radius / 4.);
    soften(pixmap, squares.sum::<f32>().sqrt() * map.sx, false);
    for blur in changing {
        apply(pixmap, blur, item, map, false);
    }
    streak(
        pixmap,
        travel(&item.node, item.world).map(|side| side * map.sx),
    );
}

/// Blurs pixels evenly, or by an amount that depends on where they are in the layer.
pub(super) fn apply(
    pixmap: &mut Pixmap,
    blur: &BlurEffect,
    item: &Item,
    map: Transform,
    extend: bool,
) {
    let end = blur.radius / 2. * map.sx;
    let Some(ramp) = blur.ramp() else {
        return soften(pixmap, end, extend);
    };
    let Some(slope) = Slope::new(&ramp, item, map.pre_concat(item.world)) else {
        return;
    };
    let start = ramp.start / 2. * map.sx;
    let sigma = |x: u32, y: u32| start + (end - start) * slope.at(x, y);
    let (width, height) = (pixmap.width(), pixmap.height());
    // The slope is straight, so its extremes are in corners.
    let corners = [
        (0, 0),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ]
    .map(|(x, y)| sigma(x, y));
    let least = corners.into_iter().fold(f32::INFINITY, f32::min);
    let most = corners.into_iter().fold(0., f32::max);
    let steps = Steps::between(start, end);
    let first = steps.of(least);
    let last = steps.of(most).max(first);
    let sharp = pixmap.clone();
    let blurred = |step: usize| {
        let mut copy = sharp.clone();
        soften(&mut copy, steps.sigma(step), extend);
        copy
    };
    let mut below = blurred(first);
    for step in first..=last {
        let above = blurred(step + 1);
        let [low, high] = [step, step + 1].map(|step| steps.sigma(step).powi(2));
        let pixels = pixmap.data_mut().chunks_exact_mut(4);
        let pairs = below
            .data()
            .chunks_exact(4)
            .zip(above.data().chunks_exact(4));
        for (index, (out, (below, above))) in pixels.zip(pairs).enumerate() {
            let sigma = sigma(index as u32 % width, index as u32 / width);
            if steps.of(sigma) != step {
                continue;
            }
            // Variances add up, so this has the deviation that was asked for.
            let share = ((sigma * sigma - low) / (high - low).max(1e-6)).clamp(0., 1.);
            for (out, (below, above)) in out.iter_mut().zip(below.iter().zip(above)) {
                let mixed = f32::from(*below) * (1. - share) + f32::from(*above) * share;
                *out = mixed.round() as u8;
            }
        }
        below = above;
    }
}

/// How far along a progressive blur's range a pixel is.
struct Slope {
    across: f32,
    down: f32,
    offset: f32,
}

impl Slope {
    /// `place` maps the layer's own space to pixels.
    fn new(ramp: &ProgressiveBlur, item: &Item, place: Transform) -> Option<Self> {
        let back = place.invert()?;
        let (width, height) = (item.local.width, item.local.height);
        let (sin, cos) = ramp.angle.to_radians().sin_cos();
        let length = ((width * cos).abs() + (height * sin).abs()).max(1e-3);
        // An empty range is a hard edge.
        let range = (ramp.to - ramp.from).max(1e-4);
        let along = |x: f32, y: f32| (x * cos + y * sin) / length / range;
        let middle = along(back.tx - width / 2., back.ty - height / 2.);
        Some(Self {
            across: along(back.sx, back.ky),
            down: along(back.kx, back.sy),
            offset: middle + (0.5 - ramp.from) / range,
        })
    }

    fn at(&self, x: u32, y: u32) -> f32 {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        (self.across * x + self.down * y + self.offset).clamp(0., 1.)
    }
}

/// Deviations to blur by, closer together where the picture is sharp and a difference shows.
struct Steps {
    least: f32,
    range: f32,
    count: f32,
}

impl Steps {
    fn between(start: f32, end: f32) -> Self {
        let range = (end - start).abs();
        Self {
            least: start.min(end),
            range,
            count: (range * 2.).sqrt().ceil().clamp(1., MOST_STEPS),
        }
    }

    fn sigma(&self, step: usize) -> f32 {
        self.least + self.range * (step as f32 / self.count).powi(2)
    }

    /// The step a deviation is in, which reaches to the next one.
    fn of(&self, sigma: f32) -> usize {
        let share = ((sigma - self.least) / self.range).clamp(0., 1.);
        (share.sqrt() * self.count).min(self.count - 1.) as usize
    }
}

/// Averages pixels along a line around each one. Outside is empty.
fn streak(pixmap: &mut Pixmap, [x, y]: [f32; 2]) {
    let length = x.hypot(y);
    if length < 0.1 {
        return;
    }
    // A short line repeated along the long one gives the same average for far fewer reads.
    let parts = (length / 2.).sqrt().ceil().max(1.);
    let part = [x / parts, y / parts];
    average(pixmap, &line((length / parts).ceil() + 1., part));
    if parts > 1. {
        average(pixmap, &line(parts, [x, y]));
    }
}

/// Shares of 65,536 for the pixels that evenly spaced points on a line around the origin read.
fn line(count: f32, [x, y]: [f32; 2]) -> Vec<([i32; 2], u32)> {
    let mut shares = BTreeMap::<[i32; 2], f32>::new();
    for index in 0..count as usize {
        let at = (index as f32 + 0.5) / count - 0.5;
        let (x, y) = (x * at, y * at);
        let (left, top) = (x.floor(), y.floor());
        let (s, t) = (x - left, y - top);
        for (right, below, share) in [
            (0, 0, (1. - s) * (1. - t)),
            (1, 0, s * (1. - t)),
            (0, 1, (1. - s) * t),
            (1, 1, s * t),
        ] {
            *shares
                .entry([top as i32 + below, left as i32 + right])
                .or_default() += share / count;
        }
    }
    let mut taps: Vec<_> = shares
        .into_iter()
        .map(|([y, x], share)| ([x, y], (share * 65_536.) as u32))
        .filter(|(_, share)| *share > 0)
        .collect();
    // Rounding down lost a little, which would darken flat areas.
    let lost = 65_536_u32.saturating_sub(taps.iter().map(|(_, share)| share).sum());
    if let Some((_, share)) = taps.iter_mut().max_by_key(|(_, share)| *share) {
        *share += lost;
    }
    taps
}

fn average(pixmap: &mut Pixmap, taps: &[([i32; 2], u32)]) {
    let from = pixmap.clone();
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    let stride = width as usize * 4;
    let mut sums = vec![0_u32; stride];
    for (y, out) in pixmap.data_mut().chunks_exact_mut(stride).enumerate() {
        sums.fill(32_768);
        for ([right, below], share) in taps {
            let row = y as i32 + below;
            let (left, end) = ((-right).max(0), (width - right).min(width));
            if row < 0 || row >= height || left >= end {
                continue;
            }
            let start = row as usize * stride;
            let read = |x: i32| start + (x + right) as usize * 4;
            let pixels = &from.data()[read(left)..read(end)];
            for (sum, value) in sums[left as usize * 4..end as usize * 4]
                .iter_mut()
                .zip(pixels)
            {
                *sum += u32::from(*value) * share;
            }
        }
        for (out, sum) in out.iter_mut().zip(&sums) {
            *out = (sum >> 16) as u8;
        }
    }
}
