//! A single line of the selected layer, measured in document units.

use std::sync::{Arc, Weak};

use ink_model::{Kind, Node};
use ink_scene::text::{Block, Fonts};
use rune::{Area, El, FillRule, Path, Shape, StrokeStyle, el, text};

use crate::{
    extensions::right_width,
    overlay::number,
    settings::tf,
    state::Ink,
    theme::{ink, kit, space},
};

const HEIGHT: f32 = 112.;
const MAX_CHARS: usize = 12;
const MAX_SEGMENTS: usize = 4096;

pub(super) struct Sample {
    source: Weak<Block>,
    width: f32,
    glyphs: Area,
    top: f32,
    baseline: f32,
    bracket: [f32; 3],
    label: String,
}

pub(super) fn view(s: &Ink, fonts: &Fonts) -> Option<El> {
    let item = s.shown().item(s.single()?)?;
    let source = item.text.as_ref()?;
    let width = right_width(s) - 2. * space::EDGE;
    let mut cached = s.ext.typography.specimen.borrow_mut();
    if !cached.as_ref().is_some_and(|sample| {
        sample.width == width && sample.source.as_ptr() == Arc::as_ptr(source)
    }) {
        *cached = Sample::new(source, &item.node, fonts, width);
    }
    cached.as_ref().map(Sample::draw)
}

impl Sample {
    fn new(source: &Arc<Block>, node: &Node, fonts: &Fonts, width: f32) -> Option<Self> {
        let line = source.lines.first()?;
        let height = line.bottom - line.top;
        // Never convert a paragraph's full outline to a Rune path.
        let excerpt;
        let block = if source.lines.len() == 1 && line.text.chars().nth(MAX_CHARS).is_none() {
            source
        } else {
            let sample = Node {
                kind: Kind::Text,
                text: line.text.chars().take(MAX_CHARS).collect(),
                font_family: node.font_family.clone(),
                font_weight: node.font_weight,
                font_size: node.font_size,
                typography: node.typography.clone(),
                ..Node::default()
            };
            excerpt = fonts.shape(&sample, None, None);
            &excerpt
        };
        let path = block.outline.as_ref()?;
        if path.len() > MAX_SEGMENTS || height <= 0. {
            return None;
        }
        let bounds = path.bounds();
        let label = number(height);
        let x = width - (16. + 7. * label.len() as f32).max(44.);
        let baseline = block.lines.first()?.baseline;
        let above = line.baseline - line.top;
        let below = line.bottom - line.baseline;
        let ascent = above.max(baseline - bounds.top());
        let extent = ascent + below.max(bounds.bottom() - baseline);
        let scale = (74. / height)
            .min((HEIGHT - 8.) / extent)
            .min((x - 26.) / bounds.width());
        let y = (HEIGHT - extent * scale) / 2. + ascent * scale;
        let dx = 14. - bounds.left() * scale;
        let dy = y - baseline * scale;
        let glyphs = Area::new(&Path::from_svg(&block.outline_svg()?), FillRule::NonZero)
            .transformed([scale, 0., 0., scale, dx, dy]);
        Some(Self {
            source: Arc::downgrade(source),
            width,
            glyphs,
            top: dy + bounds.top() * scale,
            baseline: y,
            bracket: [x, y - above * scale, y + below * scale],
            label,
        })
    }

    fn draw(&self) -> El {
        let k = &*kit();
        let [x, start, end] = self.bracket;
        let line = |y: f32| [[0., y.round() + 0.5], [self.width, y.round() + 0.5]];
        let shape = Shape::new()
            .stroke_styled(
                line(self.top),
                false,
                1.,
                StrokeStyle::new().with_dash_array([2., 3.]),
                k.c.text_faint,
            )
            .stroke(line(self.baseline), 1., k.c.text_base)
            .rect([x, start, 1., end - start], k.c.text_muted)
            .rect([x - 3., start, 7., 1.], k.c.text_muted)
            .rect([x - 3., end, 7., 1.], k.c.text_muted)
            .fill_area(&self.glyphs, k.c.text_base);
        el().key("type/specimen")
            .w_full()
            .h(HEIGHT)
            .fill(ink().context.cell)
            .shape(shape)
            .label(tf("Line height {0} px", &[&self.label]))
            .child(
                text(self.label.clone())
                    .absolute(x + 10., (start + end) / 2. - 7.)
                    .fill(ink().context.cell)
                    .font(k.ty.mono)
                    .color(k.c.text_base),
            )
    }
}
