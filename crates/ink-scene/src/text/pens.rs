use super::{Tint, outline::Outline, styled::Brush};
use tiny_skia::{Path, Transform};

/// Draws the whole text, and also each color apart if it has several.
pub struct Pens<'a> {
    whole: Outline,
    /// `None` is the text that takes the layer's fills.
    colors: Option<Vec<(Option<&'a str>, Outline)>>,
}

/// What `Pens` drew.
pub struct Drawn {
    pub outline: Option<Path>,
    pub plain: Option<Path>,
    pub tints: Vec<Tint>,
    pub unpainted: usize,
    pub missing: usize,
}

impl<'a> Pens<'a> {
    pub fn new(tinted: bool) -> Self {
        Self {
            whole: Outline::new(),
            colors: tinted.then(Vec::new),
        }
    }

    pub fn begin_line(&mut self) {
        let colors = self.colors.iter_mut().flatten().map(|(_, pen)| pen);
        for pen in colors.chain([&mut self.whole]) {
            pen.begin_line();
        }
    }

    /// `at` is added to every position in the run.
    pub fn run(
        &mut self,
        run: &parley::GlyphRun<'_, Brush>,
        at: (f32, f32),
        color: Option<&'a str>,
    ) {
        self.whole.run(run, at);
        if let Some(pen) = self.pen(color) {
            pen.run(run, at);
        }
    }

    pub fn rule(&mut self, at: (f32, f32), width: f32, thickness: f32, color: Option<&'a str>) {
        self.whole.rule(at, width, thickness);
        if let Some(pen) = self.pen(color) {
            pen.rule(at, width, thickness);
        }
    }

    /// Draws glyphs of a run, each with the way from its own origin to where it goes.
    pub fn glyphs(
        &mut self,
        run: &parley::Run<'_, Brush>,
        placed: &[(u32, Transform)],
        color: Option<&'a str>,
    ) {
        self.whole.glyphs(run, placed.iter().copied());
        if let Some(pen) = self.pen(color) {
            pen.glyphs(run, placed.iter().copied());
        }
    }

    /// Adds a shape with clockwise corners, such as a line that follows a curve.
    pub fn polygon(&mut self, corners: Vec<(f32, f32)>, color: Option<&'a str>) {
        if let Some(pen) = self.pen(color) {
            pen.polygon(corners.clone());
        }
        self.whole.polygon(corners);
    }

    fn pen(&mut self, color: Option<&'a str>) -> Option<&mut Outline> {
        let colors = self.colors.as_mut()?;
        let known = colors.iter().position(|(other, _)| *other == color);
        let index = known.unwrap_or_else(|| {
            colors.push((color, Outline::new()));
            colors.len() - 1
        });
        Some(&mut colors[index].1)
    }

    pub fn finish(self) -> Drawn {
        let missing = self.whole.missing;
        let (outline, unpainted) = self.whole.finish();
        let mut drawn = Drawn {
            outline,
            plain: None,
            tints: vec![],
            unpainted,
            missing,
        };
        for (color, pen) in self.colors.into_iter().flatten() {
            let (path, _) = pen.finish();
            match (color, path) {
                (None, path) => drawn.plain = path,
                (Some(color), Some(outline)) => drawn.tints.push(Tint {
                    color: color.into(),
                    outline,
                }),
                (Some(_), None) => {}
            }
        }
        drawn
    }
}
