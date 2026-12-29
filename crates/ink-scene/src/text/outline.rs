use super::styled::Brush;
use parley::FontData;
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, NormalizedCoord, Size},
    outline::{DrawSettings, OutlinePen},
};
use tiny_skia::{Path, PathBuilder, Transform};

/// Collects glyphs and the lines drawn through them as one path.
pub struct Outline {
    path: PathBuilder,
    place: Transform,
    contours: usize,
    first: (f32, f32),
    last: (f32, f32),
    /// Twice the signed area of the glyphs on this line, which tells which way they wind.
    area: f32,
    unpainted: usize,
    pub(super) missing: usize,
}

impl Outline {
    pub fn new() -> Self {
        Self {
            path: PathBuilder::new(),
            place: Transform::identity(),
            contours: 0,
            first: (0., 0.),
            last: (0., 0.),
            area: 0.,
            unpainted: 0,
            missing: 0,
        }
    }

    pub fn begin_line(&mut self) {
        self.area = 0.;
    }

    pub fn finish(self) -> (Option<Path>, usize) {
        (self.path.finish(), self.unpainted)
    }

    /// `at` is added to every position in the run.
    pub fn run(&mut self, run: &parley::GlyphRun<'_, Brush>, at: (f32, f32)) {
        let placed = run.positioned_glyphs().map(|glyph| {
            let to = Transform::from_translate(glyph.x + at.0, glyph.y + at.1);
            (glyph.id, to)
        });
        self.glyphs(run.run(), placed);
    }

    /// Draws glyphs of a run, each with the way from its own origin to where it goes.
    pub fn glyphs(
        &mut self,
        shaped: &parley::Run<'_, Brush>,
        placed: impl IntoIterator<Item = (u32, Transform)>,
    ) {
        let FontData { data, index } = shaped.font();
        let Ok(font) = FontRef::from_index(data.as_ref(), *index) else {
            return;
        };
        let coords: Vec<_> = shaped
            .normalized_coords()
            .iter()
            .map(|coord| NormalizedCoord::from_bits(coord.to_bits()))
            .collect();
        let synthesis = shaped.synthesis();
        let skew = synthesis
            .skew()
            .map_or(0., |degrees| degrees.to_radians().tan());
        let size = Size::new(shaped.font_size());
        let outlines = font.outline_glyphs();
        for (id, to) in placed {
            // Glyph zero is .notdef, even when the face draws a box for it.
            self.missing += usize::from(id == 0);
            let id = GlyphId::new(id);
            // Font space is y-up, so the vertical axis is flipped here.
            self.place = to.pre_concat(Transform::from_row(1., 0., skew, -1., 0., 0.));
            let before = self.contours;
            if let Some(outline) = outlines.get(id) {
                let settings = DrawSettings::unhinted(size, LocationRef::new(&coords));
                let _ = outline.draw(settings, self);
            }
            if self.contours == before
                && (font.color_glyphs().get(id).is_some()
                    || font.bitmap_strikes().glyph_for_size(size, id).is_some())
            {
                self.unpainted += 1;
            }
        }
    }

    /// Adds a horizontal bar. It winds the way the line's glyphs do, because opposite windings
    /// would cancel out where they cross.
    pub fn rule(&mut self, (x, top): (f32, f32), width: f32, thickness: f32) {
        if width <= 0. {
            return;
        }
        let (right, bottom) = (x + width, top + thickness);
        self.polygon(vec![(x, top), (right, top), (right, bottom), (x, bottom)]);
    }

    /// Adds a shape with clockwise corners. It winds the way the line's glyphs do.
    pub fn polygon(&mut self, mut corners: Vec<(f32, f32)>) {
        if self.area < 0. {
            corners.reverse();
        }
        let mut corners = corners.into_iter();
        let Some((x, y)) = corners.next() else {
            return;
        };
        self.path.move_to(x, y);
        for (x, y) in corners {
            self.path.line_to(x, y);
        }
        self.path.close();
    }

    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let t = self.place;
        (t.sx * x + t.kx * y + t.tx, t.ky * x + t.sy * y + t.ty)
    }

    /// Control points stand in for the curve, which is close enough to find its direction.
    fn sweep(&mut self, to: (f32, f32)) {
        let (a, b) = (
            (self.last.0 - self.first.0, self.last.1 - self.first.1),
            (to.0 - self.first.0, to.1 - self.first.1),
        );
        self.area += a.0 * b.1 - b.0 * a.1;
        self.last = to;
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let to = self.at(x, y);
        (self.first, self.last) = (to, to);
        self.contours += 1;
        self.path.move_to(to.0, to.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.at(x, y);
        self.sweep(to);
        self.path.line_to(to.0, to.1);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, to) = (self.at(cx, cy), self.at(x, y));
        self.sweep(c);
        self.sweep(to);
        self.path.quad_to(c.0, c.1, to.0, to.1);
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, to) = (self.at(ax, ay), self.at(bx, by), self.at(x, y));
        self.sweep(a);
        self.sweep(b);
        self.sweep(to);
        self.path.cubic_to(a.0, a.1, b.0, b.1, to.0, to.1);
    }
    fn close(&mut self) {
        self.path.close();
    }
}
