use ink_model::PathData;
use kurbo::{Affine, BezPath};
use ttf_parser::{Face, OutlineBuilder, Tag};

pub(super) const VIEW: f32 = 960.;

pub(super) fn path(code: char, weight: u16) -> Result<PathData, String> {
    let mut font = Face::parse(include_bytes!("material-rounded.ttf"), 0)
        .map_err(|error| error.to_string())?;
    font.set_variation(Tag::from_bytes(b"wght"), weight.into())
        .ok_or("Missing Material Symbols weight axis")?;
    let mut outline = Outline(BezPath::new());
    font.glyph_index(code)
        .and_then(|glyph| font.outline_glyph(glyph, &mut outline))
        .ok_or("Missing Material Symbols outline")?;
    // The font places the bottom of its square on the baseline, with Y pointing up.
    let flip = Affine::new([1., 0., 0., -1., 0., VIEW.into()]);
    Ok(crate::from_bez(&(flip * outline.0)))
}

struct Outline(BezPath);

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, y as f64));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, y as f64));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to((x1 as f64, y1 as f64), (x as f64, y as f64));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.curve_to(
            (x1 as f64, y1 as f64),
            (x2 as f64, y2 as f64),
            (x as f64, y as f64),
        );
    }

    fn close(&mut self) {
        self.0.close_path();
    }
}
