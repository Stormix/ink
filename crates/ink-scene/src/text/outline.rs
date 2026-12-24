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
    /// Added to every vertical position.
    shift: f32,
    contours: usize,
    first: (f32, f32),
    last: (f32, f32),
    /// Twice the signed area of the glyphs on this line, which tells which way they wind.
    area: f32,
    unpainted: usize,
}

impl Outline {
    pub fn new(shift: f32) -> Self {
        Self {
            path: PathBuilder::new(),
            place: Transform::identity(),
            shift,
            contours: 0,
            first: (0., 0.),
            last: (0., 0.),
            area: 0.,
            unpainted: 0,
        }
    }

    pub fn begin_line(&mut self) {
        self.area = 0.;
    }

    pub fn finish(self) -> (Option<Path>, usize) {
        (self.path.finish(), self.unpainted)
    }

    pub fn run(&mut self, run: &parley::GlyphRun<'_, ()>) {
        let shaped = run.run();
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
        for glyph in run.positioned_glyphs() {
            let id = GlyphId::new(glyph.id);
            // Font space is y-up, so the vertical axis is flipped here.
            self.place = Transform::from_row(1., 0., skew, -1., glyph.x, glyph.y + self.shift);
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
    pub fn rule(&mut self, x: f32, y: f32, width: f32, thickness: f32) {
        if width <= 0. {
            return;
        }
        let (top, right) = (y + self.shift, x + width);
        let bottom = top + thickness;
        let mut corners = [(x, top), (right, top), (right, bottom), (x, bottom)];
        if self.area < 0. {
            corners.reverse();
        }
        self.path.move_to(corners[0].0, corners[0].1);
        for (x, y) in &corners[1..] {
            self.path.line_to(*x, *y);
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
