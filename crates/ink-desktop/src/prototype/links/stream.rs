use super::{Wire, ends};
use crate::{
    settings::{reduced_motion, tf},
    state::Ink,
    theme::{Wet, ink, kit},
};
use ink_model::Rect;
use rune::{El, LineCap, Path, Shape, StrokeStyle, Tx, row, text};

pub(super) struct Route {
    line: Path,
    tip: [f32; 2],
    middle: [f32; 2],
    rightward: f32,
}

impl Route {
    pub fn direct(a: [f32; 2], b: [f32; 2]) -> Self {
        let span = b[0] - a[0];
        let rightward = if span < 0. { -1. } else { 1. };
        let pull = (span.abs() * 0.5).clamp(24., 160.) * rightward;
        Self {
            line: Path::new()
                .move_to(a)
                .cubic_to([a[0] + pull, a[1]], [b[0] - pull, b[1]], b),
            tip: b,
            middle: [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.],
            rightward,
        }
    }

    pub fn between(s: &Ink, from: Rect, to: Rect) -> Self {
        let (a, b) = ends(s, from, to);
        let mut bottom = None::<f32>;
        let left = a[0].min(b[0]);
        let right = a[0].max(b[0]);
        for id in &s.shown().document.roots {
            let Some(item) = s.shown().item(id).filter(|item| item.visible) else {
                continue;
            };
            let [x, y, w, h] = s.view.rect(item.bounds);
            if x > left && x + w < right && y < a[1].max(b[1]) && y + h > a[1].min(b[1]) {
                bottom = Some(bottom.unwrap_or(y + h).max(y + h));
            }
        }
        let Some(bottom) = bottom else {
            return Self::direct(a, b);
        };
        let y = bottom.max(a[1]).max(b[1]) + 56.;
        let rightward = if b[0] < a[0] { -1. } else { 1. };
        let pull = rightward * 32.;
        let middle = [(a[0] + b[0]) / 2., y];
        let line = Path::new()
            .move_to(a)
            .cubic_to([a[0] + pull, a[1]], [a[0], y], [a[0] + pull * 2., y])
            .line_to([b[0] - pull * 2., y])
            .cubic_to([b[0], y], [b[0] - pull, b[1]], b);
        Self {
            line,
            tip: b,
            middle,
            rightward,
        }
    }

    pub fn draw(self, s: &Ink, shape: Shape, wet: Wet, active: bool) -> Shape {
        let k = kit();
        let wide = active || s.ext.prototype.wire.is_some();
        let (width, color, head) = if wide {
            (4., wet.blue, 9.)
        } else {
            (1.5, k.c.text_muted.alpha(0.85), 7.)
        };
        let [x, y] = self.tip;
        let x = x - head * self.rightward;
        let arrow = Path::new()
            .move_to([x, y - head * 0.6])
            .line_to(self.tip)
            .line_to([x, y + head * 0.6]);
        let mut shape = shape
            .stroke_path(
                &self.line,
                width + 3.,
                LineCap::Round,
                ink().canvas.alpha(0.7),
            )
            .stroke_path(&self.line, width, LineCap::Round, color);
        if wide && !reduced_motion() {
            let style = StrokeStyle::new()
                .with_dash_array([9., 21.])
                .with_dash_offset(-s.ext.prototype.links.phase);
            shape = shape.stroke_path_styled(&self.line, 2., &style, wet.pale);
        }
        shape.stroke_path(&arrow, width.max(2.), LineCap::Round, color)
    }

    pub fn tag(self, s: &Ink, index: usize, source: &str, label: &str) -> El {
        let k = kit();
        let [x, mut y] = self.middle;
        // A short link's label must not steal pointer presses from its handle.
        if let Some((_, [hx, hy])) = super::handle(s)
            && (hx - x).abs() < 62.
            && (hy - y).abs() < 29.
        {
            y = hy - 32.;
        }
        let chosen = s.single() == Some(source);
        let key = format!("prototype-link/{index}");
        let (target, hover) = (source.to_owned(), source.to_owned());
        let color = if chosen { ink().canvas } else { k.c.text_base };
        row()
            .key(key)
            .absolute(x - 44., y - 11.)
            .size(88., 22.)
            .px(6.)
            .items_center()
            .justify_center()
            .fill(if chosen { k.c.text_base } else { ink().row })
            .child(text(label).font(k.ty.small_medium).color(color).truncate())
            .label(tf(
                "Edit link from {0}",
                &[s.shown().node(source).map_or(source, |n| n.name.as_str())],
            ))
            .on_hover_change(move |s: &mut Ink, inside, _| {
                let active = &mut s.ext.prototype.links.hover;
                if inside {
                    *active = Some(hover.clone());
                } else if active.as_ref() == Some(&hover) {
                    *active = None;
                }
            })
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                if s.finish_drafts() && s.shown().node(&target).is_some() {
                    s.select(vec![target.clone()]);
                    crate::chrome::show_design(s);
                    tx.scroll_into_view("prototype-click");
                }
            })
    }
}

pub(super) fn target(
    s: &Ink,
    shape: Shape,
    wire: &Wire,
    corners: [[f32; 2]; 4],
    wet: Wet,
) -> Shape {
    let new = wire.sheet.is_some();
    let style = if new {
        StrokeStyle::new().with_dash_array([7., 6.])
    } else {
        StrokeStyle::new()
    };
    let [x, y] = corners[0];
    let [right, bottom] = corners[2];
    let height = bottom - y;
    let elapsed = (s.ext.prototype.links.now - wire.since).max(0.) as f32;
    let rise = if reduced_motion() {
        1.
    } else {
        let (stiffness, damping) = if new { (190., 22.) } else { (170., 20.) };
        ink_model::Ease::Spring(ink_model::Springy {
            spring: ink_model::Spring { stiffness, damping },
        })
        .ease(elapsed, 1000.)
        .clamp(0., 1.)
    };
    let alpha = if new { 0.3 } else { 0.45 };
    shape
        .rect(
            [x, bottom - height * rise, right - x, height * rise],
            wet.blue.alpha(alpha),
        )
        .stroke_styled(corners, true, 2., style, wet.line)
}
