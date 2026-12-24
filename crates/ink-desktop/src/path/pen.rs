//! The pen: placing anchors one by one and bending them as they are placed.

use ink_model::{Anchor, Contour, PathData, PathEdit, Point};

use super::{Editing, REACH, commit, edited, to_path};
use crate::{
    edit,
    geometry::{distance, point, sub},
    state::{Ink, Tool},
};

/// A contour being drawn, in document coordinates.
#[derive(Default)]
pub struct Pen {
    pub contour: Contour,
    pub hover: Option<Point>,
}

/// Adds an anchor. Returns false when the press finished the contour instead.
pub fn down(s: &mut Ink, at: Point) -> bool {
    let reach = REACH / s.view.camera.zoom;
    let pen = s.pen.get_or_insert_default();
    let anchors = &mut pen.contour.anchors;
    if anchors.len() > 1 && distance(anchors[0].position, at) <= reach {
        pen.contour.closed = true;
        finish(s);
        return false;
    }
    if anchors
        .last()
        .is_some_and(|last| distance(last.position, at) <= reach / 2.)
    {
        finish(s);
        return false;
    }
    anchors.push(Anchor {
        position: at,
        ..Anchor::default()
    });
    true
}

/// Bends the newest anchor while the pen is held down.
pub fn pull(s: &mut Ink, to: Point) {
    let Some(anchor) = s
        .pen
        .as_mut()
        .and_then(|pen| pen.contour.anchors.last_mut())
    else {
        return;
    };
    let out = sub(to, anchor.position);
    anchor.outgoing = Some(to);
    anchor.incoming = Some(point(anchor.position.x - out.x, anchor.position.y - out.y));
    anchor.smooth = true;
}

/// Takes back the newest anchor.
pub fn back(s: &mut Ink) {
    if let Some(pen) = &mut s.pen {
        pen.contour.anchors.pop();
        if pen.contour.anchors.is_empty() {
            s.pen = None;
        }
    }
}

/// Keeps what was drawn, as a new layer or as another contour of the path being edited.
pub fn finish(s: &mut Ink) {
    let Some(pen) = s.pen.take().filter(|pen| pen.contour.anchors.len() > 1) else {
        return;
    };
    let mut contour = pen.contour;
    if let Some(node) = edited(s, s.shown()) {
        let local = |at| to_path(s.shown(), node, at);
        for anchor in &mut contour.anchors {
            anchor.position = local(anchor.position);
            anchor.incoming = anchor.incoming.map(local);
            anchor.outgoing = anchor.outgoing.map(local);
        }
        commit(s, "Add contour", vec![PathEdit::AddContour { contour }]);
    } else {
        let contours = vec![contour];
        if let Some(node) = edit::path_node(PathData { contours })
            && let Some(id) = edit::create(s, node, vec![])
        {
            s.editing = Some(Editing::new(id));
        }
    }
    s.tool = Tool::Select;
}
