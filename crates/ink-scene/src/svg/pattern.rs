//! Copies of a layer as an SVG pattern.

use super::{Ink, Pieces, Writer, escape, n, transform};
use crate::{Item, paint::Grid, patterns::Tile};
use ink_model::{Paint, Rect};
use std::fmt::Write;
use tiny_skia::Transform;

/// Patterns inside the layers that patterns repeat, as in the painter.
const DEEPEST: usize = 6;

impl Writer<'_> {
    pub(super) fn paint_ink(&mut self, item: &Item, paint: &Paint) -> Option<Ink> {
        self.pattern(item, paint)
            .map(Ink::Server)
            .or_else(|| self.ink(item, &paint.source))
    }

    fn pattern(&mut self, item: &Item, paint: &Paint) -> Option<String> {
        let patterns = self.patterns;
        let (pattern, tile) = patterns.of(item, paint)?;
        if self.nested >= DEEPEST {
            return None;
        }
        let copy = self.copy(&pattern.layer, tile)?;
        let grid = Grid::new(pattern, tile);
        let [width, height] = grid.piece();
        let piece = Rect {
            width,
            height,
            ..Rect::default()
        };
        let mut uses = String::new();
        for [x, y] in grid.places(tile, piece) {
            let place = Transform::from_translate(x, y).pre_scale(grid.scale, grid.scale);
            let _ = write!(uses, "<use xlink:href=\"#{copy}\"{}/>", transform(place));
        }
        let name = self.name();
        let _ = write!(
            self.defs,
            "<pattern id=\"{name}\" patternUnits=\"userSpaceOnUse\" width=\"{}\" height=\"{}\" \
             patternTransform=\"translate({} {})\">{uses}</pattern>",
            n(width),
            n(height),
            n(pattern.offset.x),
            n(pattern.offset.y),
        );
        Some(name)
    }

    /// Defines a layer to repeat once, with the top left of its bounds at zero.
    fn copy(&mut self, layer: &str, tile: &Tile) -> Option<String> {
        if let Some(name) = self.copies.get(layer) {
            return Some(name.clone());
        }
        let name = self.name();
        let scene = tile.scene.in_srgb();
        let roots = [0];
        let mut inner = Writer {
            prefix: self.name(),
            patterns: self.patterns,
            nested: self.nested + 1,
            ..Writer::new(self.document, &scene, tile.reach(), &roots, self.options)
        };
        let body = match inner.composite_image().ok()? {
            Some(image) => image,
            None => {
                let body = crate::with_stack(scene.depth, || {
                    let mut pieces = Pieces::default();
                    inner.layer(&mut pieces, 0);
                    pieces.finish()
                });
                let base = Transform::from_translate(tile.corner.x, tile.corner.y);
                format!("<g{}>{body}</g>", transform(base))
            }
        };
        if let Some(trouble) = inner.trouble.take() {
            self.trouble = Some(trouble);
        }
        // The layer itself can be in the same file under its own id.
        let body = scene.items.iter().fold(body, |body, item| {
            body.replace(&format!("<g id=\"{}\"", escape(&item.node.id)), "<g")
        });
        let _ = write!(
            self.defs,
            "{}<g id=\"{name}\" style=\"isolation:isolate\">{body}</g>",
            inner.defs
        );
        for warning in inner.warnings {
            if !self.warnings.contains(&warning) {
                self.warnings.push(warning);
            }
        }
        self.copies.insert(layer.to_owned(), name.clone());
        Some(name)
    }
}
