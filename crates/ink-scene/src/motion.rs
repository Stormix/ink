//! Puts layers where their animations have them at one moment, without laying anything out again.

use crate::{Image, Item, Scene, boolean, geometry, measure_reach, tilt::Tilted};
use ink_model::{Document, Kind, Node, Point, Rect, Source, is_video_mime};
use std::sync::Arc;

/// Adds the videos a layer paints with that are not in the list yet.
pub(crate) fn find_videos(document: &Document, node: &Node, videos: &mut Vec<String>) {
    // Most documents have none, and looking at every paint would copy it.
    if node.images().all(|id| !is_video(document, id)) {
        return;
    }
    let strokes = node.stroke_style().into_iter().flat_map(|s| s.paints);
    for paint in node.fills(1., 1.).into_iter().chain(strokes) {
        if paint.pattern.is_none()
            && let Source::Image { asset, .. } = paint.source
            && is_video(document, &asset)
            && !videos.contains(&asset)
        {
            videos.push(asset);
        }
    }
}

fn is_video(document: &Document, asset: &str) -> bool {
    let asset = document.assets.get(asset);
    asset.is_some_and(|asset| is_video_mime(&asset.mime))
}

/// The milliseconds since an animation began, by the ids of layers and the names of their
/// animations. `None` leaves that animation out.
pub type Clock<'a> = dyn Fn(&str, &str) -> Option<f64> + 'a;

impl Item {
    /// `Node::animate`, with the outline the layer then has. What is in it stays where it is.
    fn animate(&mut self, clock: &Clock) -> Option<f32> {
        if self.node.design.motion.is_empty() {
            return None;
        }
        let id = self.node.id.clone();
        let before = (self.local, self.node.radius);
        let shown = self
            .node
            .animate(&mut self.local, &|name| clock(&id, name))?;
        // The outline of a boolean group is flat, whatever is in it.
        let tilt = shown.tilt.filter(|_| !self.absorbed);
        self.tilted = tilt.map(Tilted::new);
        self.drawn = shown.drawn;
        let (rest, radius) = before;
        let is_resized = [rest.width, rest.height] != [self.local.width, self.local.height];
        if is_resized && self.node.kind == Kind::Path && self.node.view_box.is_none() {
            // The curves are in the space of the box at rest, and stretch with it.
            self.node.view_box = Some(Rect {
                x: 0.,
                y: 0.,
                ..rest
            });
        }
        if (is_resized || shown.reshaped || radius != self.node.radius) && !self.node.is_boolean() {
            self.outline = geometry::curves(&self.node, self.local).map(Arc::new);
        }
        Some(shown.scale)
    }
}

impl Scene {
    /// Video assets that visible layers paint with, from back to front.
    pub fn videos(&self) -> &[String] {
        &self.videos
    }

    /// Shows a frame of a video instead of its poster.
    pub fn set_frame(&mut self, video: &str, frame: Arc<Image>) {
        self.images.insert(video.into(), frame);
    }

    pub fn has_motion(&self) -> bool {
        self.shaders.animated
            || !self.videos.is_empty()
            || self
                .items
                .iter()
                .any(|item| !item.node.design.motion.is_empty())
    }

    /// Whether a layer still moves this many milliseconds after everything began.
    pub fn is_moving(&self, ms: f64) -> bool {
        self.shaders.animated
            || !self.videos.is_empty()
            || self.items.iter().any(|item| item.node.design.is_moving(ms))
    }

    /// The scene this many milliseconds after every animation in it began. It is for drawing: the
    /// scene it comes from still has the places people can click and edit.
    pub fn at(&self, ms: f64) -> Self {
        self.at_pointer(ms, None)
    }

    /// Preview shader inputs at a page position, without changing the editable scene.
    pub fn at_pointer(&self, ms: f64, pointer: Option<Point>) -> Self {
        self.at_clock(ms, pointer, &|_, _| Some(ms))
    }

    /// `is_moving` for `at_clock`.
    pub fn is_moving_by(&self, clock: &Clock) -> bool {
        self.shaders.animated
            || !self.videos.is_empty()
            || self.items.iter().any(|item| {
                let own = |name: &str| clock(&item.node.id, name);
                item.node.design.is_moving_by(&own)
            })
    }

    /// `at_pointer` where each animation has a moment of its own, for triggers and scrubbing.
    /// Shaders and videos follow `ms`.
    pub fn at_clock(&self, ms: f64, pointer: Option<Point>, clock: &Clock) -> Self {
        let mut scene = self.clone();
        scene.layouts = Arc::default();
        scene.seconds = (ms / 1000.) as f32;
        scene.pointer = pointer;
        let mut stale = vec![false; scene.items.len()];
        // Layers whose own animation changes the outline of the boolean group around them.
        let mut reshapes = vec![false; scene.items.len()];
        let mut moved = Vec::new();
        for index in 0..scene.items.len() {
            let item = &mut scene.items[index];
            let parent = item.parent_index;
            let factor = item.animate(clock);
            if factor.is_none() && !parent.is_some_and(|parent| stale[parent]) {
                continue;
            }
            stale[index] = true;
            reshapes[index] = factor.is_some() && item.absorbed;
            if factor.is_some() {
                moved.push(index);
            }
            let mut scale = factor.unwrap_or(1.);
            if scale < 1e-4 {
                // Nothing shows, and a transform that flattens everything can't be undone.
                (scale, item.node.opacity) = (1., 0.);
            }
            let base = parent.map(|parent| scene.items[parent].world);
            let item = &mut scene.items[index];
            let (x, y) = (item.local.width / 2., item.local.height / 2.);
            let mut placed = item.placement();
            if scale != 1. {
                placed = placed
                    .pre_translate(x, y)
                    .pre_scale(scale, scale)
                    .pre_translate(-x, -y);
            }
            item.world = base.unwrap_or_default().pre_concat(placed);
            item.bounds = geometry::cover(item.world, item.frame());
        }
        if let Some(shaders) = self.shaders.follow(&scene.items, &self.items, &moved) {
            scene.shaders = Arc::new(shaders);
        }
        // Children come after their parent, so walking backwards sees them first.
        for index in (0..scene.items.len()).rev() {
            if stale[index] {
                if reshapes[index] {
                    boolean::draw(&mut scene.items, index);
                    let around = scene.items[index].parent_index;
                    if let Some(parent) = around.filter(|_| scene.items[index].absorbed) {
                        reshapes[parent] = true;
                    }
                }
                measure_reach(&mut scene.items, index);
                if let Some(parent) = scene.items[index].parent_index {
                    stale[parent] = true;
                }
            }
        }
        scene
    }
}
