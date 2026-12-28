//! Fades out one side of a finished layer, and of what it does to its background.

use crate::{Item, geometry};
use ink_model::{Point, SoftEdge, SoftSide};
use tiny_skia::{IntRect, Mask, Pixmap, Transform};

pub(super) fn of(item: &Item) -> Option<SoftEdge> {
    item.node.appearance.soft_edge.filter(SoftEdge::shows)
}

/// How much shows at each pixel of `region`, by row. `map` goes from the world to pixels.
fn shares(
    item: &Item,
    edge: SoftEdge,
    map: Transform,
    region: IntRect,
) -> Option<impl Iterator<Item = f32>> {
    let to_local = map.pre_concat(item.world).invert()?;
    let own = item.frame();
    let (left, top) = (region.x() as f32 + 0.5, region.y() as f32 + 0.5);
    let columns = region.width();
    let share = move |x: u32, y: u32| {
        let pixel = Point {
            x: left + x as f32,
            y: top + y as f32,
        };
        let at = geometry::map(to_local, pixel);
        let inside = match edge.side {
            SoftSide::Top => at.y - own.y,
            SoftSide::Right => own.x + own.width - at.x,
            SoftSide::Bottom => own.y + own.height - at.y,
            SoftSide::Left => at.x - own.x,
        };
        let t = (inside / edge.depth).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    Some((0..region.height()).flat_map(move |y| (0..columns).map(move |x| share(x, y))))
}

pub(super) fn fade(
    pixmap: &mut Pixmap,
    item: &Item,
    edge: SoftEdge,
    map: Transform,
    region: IntRect,
) {
    let Some(shares) = shares(item, edge, map, region) else {
        return;
    };
    for (pixel, share) in pixmap.data_mut().chunks_exact_mut(4).zip(shares) {
        for value in pixel {
            *value = (f32::from(*value) * share).round() as u8;
        }
    }
}

pub(super) fn fade_mask(
    mask: &mut Mask,
    item: &Item,
    edge: SoftEdge,
    map: Transform,
    region: IntRect,
) {
    let Some(shares) = shares(item, edge, map, region) else {
        return;
    };
    for (cover, share) in mask.data_mut().iter_mut().zip(shares) {
        *cover = (f32::from(*cover) * share).round() as u8;
    }
}
