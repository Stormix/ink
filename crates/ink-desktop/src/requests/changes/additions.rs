use super::panel::caption;
use crate::{
    icons,
    settings::{t, tn},
    theme::kit,
};
use ink_agent::{Addition, AdditionKind};
use rune::{El, col, el, row, text};

/// What the edit adds for the whole design, which its picture does not show.
pub(super) fn additions(adds: &[Addition]) -> El {
    let k = &*kit();
    let mut list = col().w_full().key("chat/review/adds");
    let images = adds
        .iter()
        .filter(|add| add.kind == AdditionKind::Image)
        .count();
    let line = |mark: Option<El>, name: &str, kind: &str| {
        let mark = row().size(12., 16.).shrink_by(0.).center().children(mark);
        row()
            .w_full()
            .h(22.)
            .items_center()
            .gap(8.)
            .child(mark)
            .child(
                text(name)
                    .font(k.ty.ui)
                    .grow(1.)
                    .min_w(0.)
                    .truncate()
                    .help_when_truncated(name),
            )
            .child(caption(kind))
    };
    let glyph = |icon| Some(icons::icon(icon, 12.).color(k.c.icon_muted));
    for add in adds {
        let (mark, kind) = match &add.kind {
            AdditionKind::Image => continue,
            AdditionKind::Color(color) => (
                color.as_deref().and_then(rune::color::hex).map(|color| {
                    el().size(11., 11.)
                        .radius(k.radius.xs)
                        .fill(color)
                        .border(1., k.c.border_strong)
                }),
                "Colour",
            ),
            AdditionKind::Number => (None, "Number"),
            AdditionKind::Text => (None, "Text"),
            AdditionKind::Switch => (None, "On or off"),
            AdditionKind::TextStyle => (glyph(&icons::TEXT), "Text style"),
            AdditionKind::EffectStyle => (None, "Effect style"),
            AdditionKind::Recipe => (None, "Recipe"),
            AdditionKind::MotionStyle => (None, "Motion style"),
            AdditionKind::Theme => (None, "Theme"),
            AdditionKind::Component => (glyph(&icons::COMPONENT), "Component"),
            AdditionKind::Font => (glyph(&icons::FONTS), "Font"),
            AdditionKind::Model => (None, "3D model"),
        };
        list = list.child(line(mark, &add.name, t(kind)));
    }
    if images > 0 {
        let name = tn(images, "{0} image", "{0} images");
        list = list.child(line(glyph(&icons::IMAGE), &name, ""));
    }
    col()
        .w_full()
        .gap(4.)
        .child(caption(t("Also adds to this design")))
        .child(list)
}
