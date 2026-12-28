//! Dragging a picked element out of its page and into the design.

use super::*;
use crate::{edit, geometry::point};
use ink_model::{Direction, Point};

/// How far the pointer moves before a press on a picked element becomes a drag.
pub const START: f32 = 4.;

pub struct Drag {
    /// Where the press began on the page, in the page's own pixels.
    pub from: [f32; 2],
    pub landing: Option<Landing>,
    /// Released before the page said what was pressed. It lands as soon as that is known.
    pub released: bool,
}

impl Drag {
    pub fn dropped(&mut self) -> Option<Landing> {
        self.landing.take().filter(|_| self.released)
    }
}

/// Where a dragged element goes.
#[derive(Clone, PartialEq)]
pub struct Landing {
    /// Its top left corner on the canvas.
    pub at: Point,
    /// The frame it goes into, and its place among that frame's layers when they are in a row,
    /// a column or a grid.
    pub parent: Option<String>,
    pub index: Option<usize>,
    /// The frame's name, and the name of the layer it goes in front of.
    pub name: String,
    pub before: Option<String>,
    /// Where the line that marks its place is drawn, on the canvas.
    pub line: Option<Rect>,
}

/// Where an element of `size` lands when the pointer holds it by `grip` at a point of the canvas.
pub fn landing(s: &Ink, pointer: Point, grip: [f32; 2], size: [f32; 2]) -> Landing {
    let shown = s.shown();
    let at = point((pointer.x - grip[0]).round(), (pointer.y - grip[1]).round());
    let free = Landing {
        at,
        parent: None,
        index: None,
        name: String::new(),
        before: None,
        line: None,
    };
    let Some(parent) = edit::frame_at(shown, pointer, &[]) else {
        return free;
    };
    let Some(node) = shown.node(&parent) else {
        return free;
    };
    let name = match node.name.trim() {
        "" => "frame".to_owned(),
        name => name.to_owned(),
    };
    let index = crate::canvas::flow_index(shown, &parent, pointer, "");
    let flowed = |child: &&String| {
        shown
            .node(child)
            .is_some_and(|n| n.visible && !n.flow.absolute)
    };
    let before = index.and_then(|index| node.children.iter().skip(index).find(flowed));
    let after = index.and_then(|index| node.children.iter().take(index).rev().find(flowed));
    let area = |id: &String| shown.item(id).map(|item| item.bounds);
    let line = index.and_then(|_| {
        let frame = area(&parent)?;
        let [top, right, bottom, left] = node.layout.padding;
        let lines = node.layout.wrap || node.layout.direction == Direction::Grid;
        let down = node.layout.direction == Direction::Column;
        let half = node.layout.gap / 2.;
        let (next, last) = (before.and_then(area), after.and_then(area));
        // In lines the mark is as long as the layer beside it. Otherwise it spans the frame.
        let beside = next.or(last).filter(|_| lines);
        let across = match (beside, down) {
            (Some(r), false) => [r.y, r.height],
            (Some(r), true) => [r.x, r.width],
            (None, false) => [frame.y + top, frame.height - top - bottom],
            (None, true) => [frame.x + left, frame.width - left - right],
        };
        let along = match (next, last, down) {
            (Some(r), _, false) => r.x - half,
            (Some(r), _, true) => r.y - half,
            (None, Some(r), false) => r.x + r.width + half,
            (None, Some(r), true) => r.y + r.height + half,
            (None, None, false) => frame.x + left,
            (None, None, true) => frame.y + top,
        };
        Some(match down {
            false => Rect {
                x: along,
                y: across[0],
                width: 0.,
                height: across[1].max(size[1].min(24.)),
            },
            true => Rect {
                x: across[0],
                y: along,
                width: across[1].max(size[0].min(24.)),
                height: 0.,
            },
        })
    });
    Landing {
        at,
        index,
        name,
        before: before
            .and_then(|id| shown.node(id))
            .map(|node| node.name.clone())
            .filter(|name| !name.trim().is_empty()),
        line,
        parent: Some(parent),
    }
}

/// Puts an import's root layer where it was dropped. Returns the frame's name when it went into
/// one. A frame that is gone by now leaves the layer on the canvas, at the same spot.
pub fn adopt(s: &Ink, edit: &mut Edit, landing: &Landing) -> Option<String> {
    let shown = s.shown();
    let parent = landing.parent.as_ref()?;
    let node = shown
        .node(parent)
        .filter(|node| edit::is_open_frame(node))?;
    let count = node.children.len();
    let at = shown.world(parent).inverse().apply(landing.at);
    let root = edit.commands.iter_mut().find_map(|command| match command {
        Command::Create {
            node,
            parent,
            index,
        } if node.id == edit.root => Some((node, parent, index)),
        _ => None,
    })?;
    (root.0.x, root.0.y) = (at.x, at.y);
    *root.1 = Some(parent.clone());
    *root.2 = landing.index.map(|index| index.min(count));
    Some(landing.name.clone())
}
