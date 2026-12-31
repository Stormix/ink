use crate::wet::Pours;
use crate::widgets::Button;
use ink_model::{Document, Rect};
use ink_review::{
    lint::tokens::PaintUse,
    responsive::vision::{Pair, Vision},
};
use rune::{Color, El, Pixels, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize, Menu, MenuItem, SegmentedControl};

use super::{View, pixels};
use crate::{
    settings::{self, t, tf},
    state::Ink,
    theme::{
        ink, kit, menu_kit,
        space::{EDGE, LARGE, ROW, TIGHT},
    },
    widgets::select_trigger,
};

const MODES: [(Vision, &str); 4] = [
    (Vision::Original, "Original"),
    (Vision::Protanopia, "Protanopia"),
    (Vision::Deuteranopia, "Deuteranopia"),
    (Vision::Tritanopia, "Tritanopia"),
];

#[derive(Default)]
pub(super) struct Controls {
    mode: Vision,
    inventory: Vec<PaintUse>,
    picks: [Option<PaintUse>; 2],
    menu: Option<usize>,
    backdrop: [f32; 3],
}

pub(super) struct Preview {
    mode: Vision,
    picks: [Option<PaintUse>; 2],
    backdrop: [f32; 3],
}

pub(super) struct Image {
    pub pixels: Pixels,
    pub pair: Option<Pair>,
}

impl Controls {
    pub fn matches_canvas(&self) -> bool {
        self.backdrop == backdrop()
    }

    pub fn preview(&mut self) -> Preview {
        self.backdrop = backdrop();
        Preview {
            mode: self.mode,
            picks: self.picks.clone(),
            backdrop: self.backdrop,
        }
    }

    pub fn refresh(&mut self, paints: Vec<PaintUse>) {
        self.menu = None;
        for pick in &mut self.picks {
            if let Some(old) = pick {
                *pick = paints
                    .iter()
                    .find(|p| p.id == old.id && p.property == old.property)
                    .cloned();
            }
        }
        self.inventory = paints;
    }
}

fn backdrop() -> [f32; 3] {
    let [r, g, b, _] = ink().canvas.premul_srgb(1.);
    [r, g, b]
}

impl Preview {
    pub fn render(
        &self,
        copy: &Document,
        scene: &ink_scene::Scene,
        area: Rect,
        scale: f32,
    ) -> Result<Image, String> {
        let rgba = self.mode.raster(copy, scene, area, scale)?;
        let pair = match &self.picks {
            [Some(a), Some(b)] => self.mode.pair(copy, [a, b], self.backdrop),
            _ => None,
        };
        Ok(Image {
            pixels: pixels(area, scale, rgba),
            pair,
        })
    }
}

pub(super) fn controls(s: &Ink, view: &View, width: f32, menus: &mut Vec<El>) -> El {
    let k = &*kit();
    let narrow = width < 960.;
    let line = |title: &str| {
        let line = if narrow {
            col().gap(TIGHT)
        } else {
            row().items_center()
        };
        line.w_full().child(
            text(t(title).to_owned())
                .w(88.)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap(),
        )
    };
    let labels = MODES.map(|(_, name)| t(name));
    let active = MODES.iter().position(|(mode, _)| *mode == view.vision.mode);
    let modes = SegmentedControl::new(&labels, active)
        .key(ink_agent::operations::Operation::CompareVision.id())
        .segment_key(0, "compare/vision/original")
        .segment_key(1, "compare/vision/protanopia")
        .segment_key(2, "compare/vision/deuteranopia")
        .segment_key(3, "compare/vision/tritanopia")
        .label(t("Color vision"))
        .segment_size(112., LARGE)
        .width(Some(448.))
        .on_pick(|s: &mut Ink, index, _| {
            if let Some(view) = &mut s.ext.compare.view
                && view.vision.mode != MODES[index].0
            {
                view.vision.mode = MODES[index].0;
                view.invalidate();
            }
        });
    let modes = if width < 448. || !modes.labels_fit(k) {
        modes.fit().scrolls(true)
    } else {
        modes
    };
    let note = text(tf(
        "Preview backdrop, {0}    WCAG contrast uses the original colors.",
        &[&ink().canvas.hex()[..7].to_ascii_uppercase()],
    ))
    .font(k.ty.small_medium.lh(16.))
    .color(k.c.text_muted)
    .wrap();
    let mut body = col().w_full().gap(ROW).child(
        line("Color vision")
            .child(row().w(width.min(448.)).child(modes.build(k)))
            .child(if narrow {
                note
            } else {
                note.ml(EDGE).min_w(0.)
            }),
    );
    if view.vision.inventory.len() >= 2 {
        let fields = if narrow {
            col().gap(TIGHT)
        } else {
            row().gap(EDGE)
        };
        body = body
            .child(line("Color pair").child(
                fields.children([0, 1].map(|i| picker(s, view, i, width.min(372.), menus))),
            ));
    }
    body
}

fn label(s: &Ink, paint: &PaintUse) -> String {
    let name = s
        .committed()
        .node(&paint.id)
        .map_or("", |node| node.name.as_str());
    let name = if name.is_empty() { &paint.id } else { name };
    let slot = (paint.index + 1).to_string();
    let source = paint.binding.as_ref().unwrap_or(&paint.color);
    tf(
        if paint.stroke {
            "{0}, Stroke {1}, {2}"
        } else {
            "{0}, Fill {1}, {2}"
        },
        &[name, &slot, source],
    )
}

fn picker(s: &Ink, view: &View, i: usize, width: f32, menus: &mut Vec<El>) -> El {
    let state = &view.vision;
    let key = ["compare/color-a", "compare/color-b"][i];
    let title = [t("Color A"), t("Color B")][i];
    let picked = state.picks[i].as_ref();
    let shown = picked
        .map(|p| label(s, p))
        .unwrap_or_else(|| t("Choose a paint").into());
    let trigger = select_trigger(["A", "B"][i], &shown)
        .label(tf("{0}, {1}", &[title, &shown]))
        .key(format!("{key}/value"));
    let open = state.menu == Some(i);
    let mut menu = Menu::new(key)
        .label(title)
        .open(open)
        .trigger(trigger)
        .max_width(480.)
        .on_toggle(move |s: &mut Ink| {
            if let Some(view) = &mut s.ext.compare.view {
                view.vision.menu = (!open).then_some(i);
            }
        })
        .on_close(|s: &mut Ink| {
            if let Some(view) = &mut s.ext.compare.view {
                view.vision.menu = None;
            }
        });
    if open {
        for paint in &state.inventory {
            let space = if paint.color_space.is_some() {
                "Display P3"
            } else {
                "sRGB"
            };
            let info = tf(
                "{0}, {1}, {2}%, {3}",
                &[
                    &paint.color,
                    space,
                    &crate::overlay::number(paint.opacity * 100.),
                    &paint.id,
                ],
            );
            let item = MenuItem::new(label(s, paint))
                .key(format!("{key}/{}/{}", paint.id, paint.property))
                .description(info)
                .checked(picked == Some(paint))
                .aria_disabled(state.picks[1 - i].as_ref() == Some(paint));
            let paint = paint.clone();
            menu = menu.item(item.on_select(move |s: &mut Ink| {
                if let Some(view) = &mut s.ext.compare.view {
                    view.vision.menu = None;
                    if view.vision.picks[i].as_ref() != Some(&paint) {
                        view.vision.picks[i] = Some(paint.clone());
                        if view.vision.picks[1 - i].is_some() {
                            view.invalidate();
                        }
                    }
                }
            }));
        }
    }
    let id = picked.map(|p| p.id.clone());
    let jump = Button::new(t("Show layer"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .disabled(id.is_none() || view.busy || !view.current(&s.committed().document))
        .on_press(move |s: &mut Ink| {
            if let Some(id) = &id
                && s.ext
                    .compare
                    .view
                    .as_ref()
                    .is_some_and(|v| v.current(&s.committed().document))
                && s.reveal_layer(id)
            {
                settings::close(s);
            }
        })
        .build(&kit())
        .key(format!("{key}/jump"))
        .label(tf("Show layer for {0}", &[title]))
        .size(92., LARGE);
    row()
        .w(width)
        .gap(ROW)
        .child(
            col()
                .w((width - 92. - ROW).max(1.))
                .child(menu.pour(&menu_kit(), menus)),
        )
        .child(jump)
}

pub(super) fn distance(pair: &Pair) -> El {
    let k = &*kit();
    let (label, color) = if pair.close() {
        (
            "OKLab distance {0}, Close colors (advisory)",
            k.c.warning.fg,
        )
    } else {
        ("OKLab distance {0}", k.c.text_muted)
    };
    row()
        .w_full()
        .items_center()
        .gap(TIGHT)
        .children(pair.colors.map(|[r, g, b]| {
            el().size(16., 16.)
                .shrink_by(0.)
                .radius(k.radius.xs)
                .fill(Color::srgb_u8(r, g, b))
        }))
        .child(
            text(tf(label, &[&format!("{:.3}", pair.distance)]))
                .font(k.ty.small_medium.lh(16.))
                .color(color)
                .min_w(0.)
                .wrap(),
        )
}
