use ink_model::{Kind, Rect};
use ink_scene::play::{Morph, View};
use rune::{El, Shape, ShapeGradient, el};

use super::{ink, settings};

pub(super) struct Sweep {
    from: Rect,
    to: Rect,
    opacity: f32,
}

pub(super) fn prepare(morph: &Morph, from: &View, to: &View) -> Vec<Sweep> {
    morph
        .pairs
        .iter()
        .filter_map(|pair| {
            let a = from.item(&pair.from)?;
            let b = to.item(&pair.to)?;
            if a.bounds == b.bounds
                || a.angle() != 0.
                || b.angle() != 0.
                || [a, b]
                    .iter()
                    .any(|item| item.node.kind == Kind::Text || !item.node.children.is_empty())
            {
                return None;
            }
            Some(Sweep {
                from: a.bounds,
                to: b.bounds,
                opacity: a.node.opacity.min(b.node.opacity),
            })
        })
        .collect()
}

pub(super) fn draw(
    sweeps: &[Sweep],
    origin: [f32; 2],
    scale: f32,
    at: f32,
    behind: f32,
) -> Option<El> {
    let wet = ink().wet?;
    if settings::reduced_motion() || scale <= 0. || sweeps.is_empty() {
        return None;
    }
    let mut shape = Shape::new();
    let mut drawn = false;
    for &Sweep { from, to, opacity } in sweeps {
        let rect = |t: f32| {
            let mix = |a: f32, b: f32| (a + (b - a) * t) * scale;
            let x = origin[0] + mix(from.x, to.x);
            let y = origin[1] + mix(from.y, to.y);
            let w = mix(from.width, to.width);
            let h = mix(from.height, to.height);
            (
                [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
                [x + w / 2., y + h / 2.],
                w.min(h),
            )
        };
        let (head, end, size) = rect(at);
        let (tail, start, _) = rect(behind);
        let distance = (end[0] - start[0]).hypot(end[1] - start[1]);
        if distance <= 1.5 || size <= 6. * scale {
            continue;
        }
        let strength = (distance / 70.).min(1.) * ((size / scale - 6.) / 24.).min(1.) * opacity;
        let gradient = ShapeGradient::linear(
            start,
            end,
            [
                (0., wet.deep.alpha(strength * 0.16)),
                (0.62, wet.blue.alpha(strength * 0.7)),
                (1., wet.edge.alpha(strength)),
            ],
        );
        // Sweep only outward-facing edges. The moving layer stays clear of its own trail.
        for i in 0..4 {
            let axis = 1 - i % 2;
            let extends = if i == 0 || i == 3 {
                tail[i][axis] < head[i][axis]
            } else {
                tail[i][axis] > head[i][axis]
            };
            if extends {
                let j = (i + 1) % 4;
                shape = shape.fill_gradient([head[i], head[j], tail[j], tail[i]], gradient.clone());
                drawn = true;
            }
        }
    }
    drawn.then(|| {
        el().key("player-glide-trail")
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .shape(shape)
    })
}
