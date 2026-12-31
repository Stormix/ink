//! The current page and the design resources it shares with the other pages.

use crate::{
    icons::{self, icon},
    settings::{t, tn},
    state::Ink,
    theme::{ink, kit, space},
    widgets::soft_button,
};
use rune::{El, LineCap, Shape, col, el, row, text};

pub(super) fn properties(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let page = s.full().pages.iter().find(|p| p.id == s.page_id);
    let name = page.map_or(t("Page"), |p| p.name.as_str());
    let count = s.shown().document.roots.len();
    let caption = if count == 0 {
        t("Empty page").to_owned()
    } else {
        tn(
            count,
            "Page with {0} top-level layer",
            "Page with {0} top-level layers",
        )
    };
    let head = col()
        .key("page-overview")
        .px(space::EDGE)
        .pb(space::EDGE)
        .child(
            row()
                .gap(space::LABEL)
                .h(space::REGULAR)
                .items_center()
                .child(icon(&icons::LAYERS, 16.).color(k.c.icon_muted))
                .child(
                    text(name)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate()
                        .help_when_truncated(name),
                ),
        )
        .child(
            text(caption)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .ml(22.)
                .truncate(),
        )
        .child(map(s, count).mt(space::GROUP))
        .children((count == 0).then(|| {
            let hint = if ink().wet.is_some() {
                "Press F and drag to draw a sheet."
            } else {
                "Press F and drag to draw a frame."
            };
            super::note(hint).mt(space::EDGE)
        }));
    col()
        .key("page-properties")
        .w_full()
        .pb(space::EDGE)
        .child(head)
        .children(crate::design::page_sections(s, layer))
        .child(crate::appearance::light_section(s))
        .child(
            row().px(space::EDGE).child(
                soft_button(t("Checks and requests"))
                    .on_press(crate::chrome::show_requests)
                    .build(k)
                    .key("page-checks")
                    .w_full(),
            ),
        )
}

fn map(s: &Ink, count: usize) -> El {
    let k = &*kit();
    let width = crate::extensions::right_width(s) - 2. * space::EDGE;
    let mut shape = Shape::new();
    for x in [width * 0.14, width * 0.5, width * 0.86] {
        for y in [20., 112.] {
            shape = shape
                .line([x - 3., y], [x + 3., y], 1., LineCap::Butt, k.c.text_faint)
                .line([x, y - 3.], [x, y + 3.], 1., LineCap::Butt, k.c.text_faint);
        }
    }
    let map = s.page_map(&s.page_id);
    if let Some(area) = map.area {
        let scale = ((width - 48.) / area.width.max(1.)).min(84. / area.height.max(1.));
        for mark in &map.marks {
            let w = (mark.width * scale).max(1.);
            let h = (mark.height * scale).max(1.);
            let x = width / 2. + (mark.x - area.x - area.width / 2.) * scale;
            let y = 66. + (mark.y - area.y - area.height / 2.) * scale + h / 2.;
            shape = shape.line([x, y], [x + w, y], h, LineCap::Butt, k.c.text_muted);
        }
    }
    el().key("property-map")
        .w_full()
        .h(132.)
        .fill(ink().context.cell)
        .shape(shape)
        .center()
        .children((count == 0).then(|| {
            col()
                .items_center()
                .gap(space::ROW)
                .child(icon(&icons::FRAME, 20.).color(k.c.icon_muted))
                .child(text(t("No layers")).font(k.ty.ui).color(k.c.text_muted))
        }))
}
