//! Which layers a mask covers, and where it lets them show.

use crate::{Item, Scene, geometry, hit, paint, style, style::Shape};
use ink_model::{MaskMode, Point, Rect};

/// Layers next to each other in a frame or group, from the back, and the mask they share.
pub(crate) struct Run<'a> {
    pub mask: Option<(usize, MaskMode)>,
    pub layers: &'a [usize],
}

/// How a layer masks the ones over it, if it does.
pub(crate) fn mode(item: &Item) -> Option<MaskMode> {
    let masks = item.node.visible && item.parent_index.is_some() && !item.absorbed;
    item.node.appearance.mask.filter(|_| masks)
}

/// Splits the layers in a frame or group at its masks, which are in no run themselves.
pub(crate) fn runs<'a>(
    items: &'a [Item],
    children: &'a [usize],
) -> impl Iterator<Item = Run<'a>> + 'a {
    let mut left = Some((None, children));
    std::iter::from_fn(move || {
        let (mask, rest) = left.take()?;
        let mut masks = rest.iter().enumerate();
        let next = masks.find_map(|(at, child)| Some((at, (*child, mode(&items[*child])?))));
        let layers = match next {
            Some((at, next)) => {
                left = Some((Some(next), &rest[at + 1..]));
                &rest[..at]
            }
            None => rest,
        };
        Some(Run { mask, layers })
    })
}

pub(crate) fn any(items: &[Item], children: &[usize]) -> bool {
    children.iter().any(|child| mode(&items[*child]).is_some())
}

/// The area that layers in a frame or group cover once they are masked.
pub(crate) fn inside(items: &[Item], children: &[usize]) -> Option<Rect> {
    cover(items, children, |child| Some(items[child].reach))
}

/// The area outside of which a mask hides everything.
pub(crate) fn extent(items: &[Item], (mask, mode): (usize, MaskMode)) -> Option<Rect> {
    match mode {
        MaskMode::Shape => outline(items, mask),
        MaskMode::Transparency | MaskMode::Brightness => Some(items[mask].reach),
    }
}

fn outline(items: &[Item], index: usize) -> Option<Rect> {
    let item = &items[index];
    match Shape::of(item) {
        Some(shape) => {
            let (path, _) = style::outline(item, shape)?;
            Some(geometry::cover(item.world, geometry::from_path(&path)))
        }
        None => cover(items, &item.children, |child| outline(items, child)),
    }
}

fn cover(items: &[Item], children: &[usize], area: impl Fn(usize) -> Option<Rect>) -> Option<Rect> {
    let run = |run: Run| {
        let shown = run
            .layers
            .iter()
            .filter(|child| items[**child].node.visible);
        let all = shown.filter_map(|child| area(*child));
        let all = all.reduce(geometry::union)?;
        match run.mask {
            Some(mask) => geometry::intersect(all, extent(items, mask)?),
            None => Some(all),
        }
    };
    runs(items, children)
        .filter_map(run)
        .reduce(geometry::union)
}

/// Whether the masks directly in `parent` let one of its layers show at a world point. They never
/// show themselves.
pub(crate) fn lets_through(scene: &Scene, parent: &Item, child: usize, point: Point) -> bool {
    for run in runs(&scene.items, &parent.children) {
        if run.mask.is_some_and(|(mask, _)| mask == child) {
            return false;
        }
        if run.layers.contains(&child) {
            return run.mask.is_none_or(|mask| shows(scene, mask, point));
        }
    }
    true
}

fn shows(scene: &Scene, mask: (usize, MaskMode), point: Point) -> bool {
    match mask.1 {
        MaskMode::Shape => is_within(scene, mask.0, point),
        MaskMode::Transparency | MaskMode::Brightness => paint::mask_shows(scene, mask, point),
    }
}

fn is_within(scene: &Scene, index: usize, point: Point) -> bool {
    let item = &scene.items[index];
    if Shape::of(item).is_some() {
        return hit::fills(item, point);
    }
    runs(&scene.items, &item.children).any(|run| {
        let mut shown = run
            .layers
            .iter()
            .filter(|child| scene.items[**child].node.visible);
        shown.any(|child| is_within(scene, *child, point))
            && run.mask.is_none_or(|mask| shows(scene, mask, point))
    })
}
