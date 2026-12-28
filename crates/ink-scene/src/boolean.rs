//! Outlines of boolean groups. Layers in one are part of its outline and are not drawn themselves.

use crate::{Item, geometry};
use ink_model::{BooleanOp, Kind, PathData, Point};
use ink_paths::Operand;
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};
use tiny_skia::{Path, Transform};

/// How many outlines are kept for the next time a document is laid out.
const MOST_KNOWN: usize = 512;

#[derive(Clone, Debug, Default)]
pub(crate) struct Combined {
    pub data: Arc<PathData>,
    /// `None` when nothing is left to draw.
    pub path: Option<Arc<Path>>,
}

struct Known {
    operation: BooleanOp,
    operands: Vec<Operand>,
    combined: Combined,
}

impl Item {
    /// Whether this is a boolean group with nothing left to draw.
    pub fn leaves_nothing(&self) -> bool {
        self.combined.is_some() && self.outline.is_none()
    }

    /// What the layer adds to a boolean group around it, in its own space.
    pub fn operand(&self) -> Option<PathData> {
        match &self.combined {
            Some(path) => Some(PathData::clone(path)),
            None => ink_paths::sized(&self.node, self.local.width, self.local.height),
        }
    }
}

static KNOWN: LazyLock<Mutex<HashMap<u64, Known>>> = LazyLock::new(Mutex::default);

/// The layers directly in a group, which `Item::children` leaves out for a boolean group.
pub(crate) fn members(items: &[Item], index: usize) -> impl Iterator<Item = usize> + '_ {
    let inside = items[index + 1..].iter().enumerate();
    inside
        .take_while(move |(_, item)| item.parent_index.is_some_and(|parent| parent >= index))
        .filter(move |(_, item)| item.parent_index == Some(index))
        .map(move |(offset, _)| index + 1 + offset)
}

/// Gives a boolean group its outline. Those inside it need theirs first.
pub(crate) fn draw(items: &mut [Item], index: usize) {
    let Some(operation) = items[index].node.boolean() else {
        return;
    };
    let operands = members(items, index)
        .filter_map(|child| operand(&items[index], &items[child]))
        .collect();
    let combined = combine(operation, operands);
    let item = &mut items[index];
    item.outline = combined.path;
    item.combined = Some(combined.data);
}

fn operand(group: &Item, item: &Item) -> Option<Operand> {
    let node = &item.node;
    if !node.visible {
        return None;
    }
    let path = item.operand()?;
    // Going through the world loses precision far from its origin, so only a layer that an
    // animation scales does.
    let mut place = item.placement();
    if group.world.pre_concat(place) != item.world {
        place = group.world.invert()?.pre_concat(item.world);
    }
    let Transform {
        sx,
        kx,
        ky,
        sy,
        tx,
        ty,
    } = place;
    Some(Operand {
        path,
        even_odd: node.kind == Kind::Path && node.even_odd,
        place: [sx, ky, kx, sy, tx, ty].map(f64::from),
    })
}

/// Combining takes far longer than comparing, and most edits leave most groups as they were.
fn combine(operation: BooleanOp, operands: Vec<Operand>) -> Combined {
    let key = digest(operation, &operands);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = known()
        .get(&key)
        .filter(|found| found.operation == operation && found.operands == operands)
    {
        return found.combined.clone();
    }
    // Shapes that cannot be combined draw nothing, and `Flatten` says why.
    let data = ink_paths::combine(operands.clone(), operation).unwrap_or_default();
    let combined = Combined {
        path: geometry::path(&data).map(Arc::new),
        data: Arc::new(data),
    };
    let mut known = known();
    if known.len() >= MOST_KNOWN {
        known.clear();
    }
    let entry = Known {
        operation,
        operands,
        combined: combined.clone(),
    };
    known.insert(key, entry);
    combined
}

fn digest(operation: BooleanOp, operands: &[Operand]) -> u64 {
    let mut hasher = DefaultHasher::new();
    std::mem::discriminant(&operation).hash(&mut hasher);
    let point = |point: Point, hasher: &mut DefaultHasher| {
        (point.x.to_bits(), point.y.to_bits()).hash(hasher);
    };
    for operand in operands {
        operand.even_odd.hash(&mut hasher);
        operand.place.map(f64::to_bits).hash(&mut hasher);
        for contour in &operand.path.contours {
            contour.anchors.len().hash(&mut hasher);
            for anchor in &contour.anchors {
                point(anchor.position, &mut hasher);
                for handle in [anchor.incoming, anchor.outgoing] {
                    handle.is_some().hash(&mut hasher);
                    point(handle.unwrap_or_default(), &mut hasher);
                }
            }
        }
    }
    hasher.finish()
}
