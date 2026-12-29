//! Finds room on a page for something new.

use std::collections::BTreeMap;

use ink_model::{Point, Rect};
use ink_owner::Snapshot;
use ink_review::clip::Clips;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::read::{node_page, resolve_page};
use crate::wire::Fault;

const LIMIT: f32 = 10_000_000.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    #[default]
    Any,
    Right,
    Below,
    Left,
    Above,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Space {
    page_id: Option<String>,
    node_id: Option<String>,
    width: f32,
    height: f32,
    #[serde(default = "margin")]
    margin: f32,
    #[serde(default)]
    side: Side,
}

fn margin() -> f32 {
    40.
}

pub fn find(snapshot: &Snapshot, params: Space) -> Result<Value, Fault> {
    let Space {
        width,
        height,
        margin,
        side,
        ..
    } = params;
    let fits = |v: f32| v.is_finite() && (0. ..=100_000.).contains(&v);
    if !fits(width) || !fits(height) || !fits(margin) || width == 0. || height == 0. {
        return Err(Fault::invalid(
            "width and height must be above 0, margin 0 or more, and none above 100000",
        ));
    }
    let document = &snapshot.document;
    let page = match &params.node_id {
        Some(id) => node_page(snapshot, id, params.page_id.as_deref())?,
        None => resolve_page(document, params.page_id.as_deref())?,
    };
    let taken: Vec<_> = occupied(snapshot, &page).into_values().collect();
    let anchor = match &params.node_id {
        Some(id) => snapshot.scene.get(id).map(|item| item.bounds),
        None => taken.iter().copied().reduce(union),
    };
    let (found, side) = match anchor {
        None => (
            Rect {
                x: 0.,
                y: 0.,
                width,
                height,
            },
            side,
        ),
        Some(anchor) => {
            let sides = match side {
                Side::Any => vec![Side::Right, Side::Below, Side::Left, Side::Above],
                side => vec![side],
            };
            sides
                .into_iter()
                .map(|side| slide(anchor, (width, height), margin, side, &taken))
                .filter(|(found, _, _)| {
                    [found.x, found.y, found.x + width, found.y + height]
                        .iter()
                        .all(|v| v.abs() <= LIMIT)
                })
                // The first side wins a tie, so the order above is the preference.
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(found, side, _)| (found, side))
                .ok_or_else(|| Fault::new("rejected", "there is no free space on that side"))?
        }
    };
    Ok(json!({
        "document_id": document.id,
        "revision": document.revision,
        "page_id": page,
        "node_id": params.node_id,
        "side": match side {
            Side::Any => "any",
            Side::Right => "right",
            Side::Below => "below",
            Side::Left => "left",
            Side::Above => "above",
        },
        "margin": margin,
        "bounds": found,
    }))
}

/// Pushes a box away from the anchor until nothing is within the margin.
fn slide(
    anchor: Rect,
    (width, height): (f32, f32),
    margin: f32,
    side: Side,
    taken: &[Rect],
) -> (Rect, Side, f32) {
    let mut found = Rect {
        x: anchor.x,
        y: anchor.y,
        width,
        height,
    };
    let clear = |found: &mut Rect, block: Rect| match side {
        Side::Left => found.x = block.x - margin - width,
        Side::Above => found.y = block.y - margin - height,
        Side::Below => found.y = block.y + block.height + margin,
        Side::Right | Side::Any => found.x = block.x + block.width + margin,
    };
    clear(&mut found, anchor);
    let start = found;
    // Each step passes at least one box for good, which bounds the search.
    for _ in 0..=taken.len() {
        let Some(block) = taken.iter().find(|block| near(found, **block, margin)) else {
            break;
        };
        clear(&mut found, *block);
    }
    let moved = (found.x - start.x).abs() + (found.y - start.y).abs();
    (found, side, moved)
}

pub(crate) fn near(a: Rect, b: Rect, margin: f32) -> bool {
    // Tolerates rounding, so a box placed exactly at the margin counts as clear.
    let gap = margin - 0.01 - margin * 1e-4 - a.x.abs().max(a.y.abs()) * 1e-6;
    a.x < b.x + b.width + gap
        && b.x < a.x + a.width + gap
        && a.y < b.y + b.height + gap
        && b.y < a.y + a.height + gap
}

/// The visible extent of each top-level layer, including children that stick out of it.
pub(crate) fn occupied<'a>(snapshot: &'a Snapshot, page: &str) -> BTreeMap<&'a str, Rect> {
    let clips = Clips::new(&snapshot.scene);
    let mut root_of: BTreeMap<&str, &str> = BTreeMap::new();
    let mut extents: BTreeMap<&str, Rect> = BTreeMap::new();
    for item in &snapshot.scene.items {
        let id = item.node.id.as_str();
        let root = match item.parent.as_deref() {
            Some(parent) => match root_of.get(parent) {
                Some(root) => *root,
                None => continue,
            },
            None if item.node.page_id == page => id,
            None => continue,
        };
        root_of.insert(id, root);
        if !item.visible {
            continue;
        }
        if let Some(visible) = clips.visible_box(id) {
            extents
                .entry(root)
                .and_modify(|extent| *extent = union(*extent, visible))
                .or_insert(visible);
        }
    }
    extents
}

/// Place the entire set together, including visible overflow from the source.
pub fn variation_offsets(snapshot: &Snapshot, source: &str, count: usize) -> Option<Vec<Point>> {
    let page = snapshot.document.page_of(source)?;
    let extents = occupied(snapshot, page);
    let anchor = *extents.get(source)?;
    let taken: Vec<_> = extents.into_values().collect();
    let gap = margin();
    let stride = anchor.width + gap;
    let size = (stride * count as f32 - gap, anchor.height);
    let (area, _, _) = [Side::Right, Side::Below]
        .into_iter()
        .map(|side| slide(anchor, size, gap, side, &taken))
        .filter(|(r, _, _)| {
            [r.x, r.y, r.x + r.width, r.y + r.height]
                .iter()
                .all(|v| v.abs() <= LIMIT)
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))?;
    Some(
        (0..count)
            .map(|i| Point {
                x: area.x - anchor.x + stride * i as f32,
                y: area.y - anchor.y,
            })
            .collect(),
    )
}

pub(crate) fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}
