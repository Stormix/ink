//! The short document menu and the commands behind its cover.

use super::*;
use rune::SurfaceFit;

pub(super) const MORE: &str = "document-actions";

pub(super) fn primary(s: &Ink, menu: Menu) -> Menu {
    let menu = menu.min_width(232.).max_width(232.);
    if s.open != Some(Open::Main) {
        return menu;
    }
    menu.custom(cover(s))
        .item(item("Home", "home", tabs::home).icon(&icons::HOME))
        .item(item("New design", "new", tabs::new).icon(&icons::PLUS))
        .item(item("Open", "open", files::open).icon(&icons::LAYERS))
        .item(item("Save a copy", "", files::save_copy).icon(&icons::SAVE))
        .item(item("History", "history", extensions::open_history).icon(&icons::HISTORY))
        .item(
            item("Search everything", "palette", |s, tx| {
                settings::open(s, Panel::Palette, tx)
            })
            .icon(&icons::SEARCH),
        )
        .item(item("Settings", "settings", settings::open_settings).icon(&icons::SETTINGS))
}

fn cover(s: &Ink) -> El {
    let k = kit();
    let title = tabs::title(s, s.tab_id);
    let detail = t(if s.saving {
        "Saving…"
    } else if s.unsaved() {
        "Unsaved changes"
    } else if s.owner.path().is_none() {
        "Draft"
    } else {
        "Saved"
    });
    let picture = el().size(36., 54.).shrink_by(0.).fill(ink().canvas);
    let picture = match tabs::home_tabs(s)
        .find(|(id, _, _)| *id == s.tab_id)
        .and_then(|(_, _, pixels)| pixels)
    {
        Some(pixels) => picture.pixels_fit(pixels, SurfaceFit::Fill),
        None => layers::cover_image(s).map_or_else(
            || {
                el().size(36., 54.)
                    .center()
                    .fill(ink().canvas)
                    .child(brand::document_mark(s, 22.))
            },
            |image| picture.pixels_fit(image.pixels(), SurfaceFit::Fill),
        ),
    };
    keyboard_button(
        k.interactive(row())
            .key("document-more")
            .w_full()
            .h(70.)
            .pt(5.)
            .pb(11.)
            .px(8.)
            .gap(11.)
            .items_center()
            .role("button")
            .label(tf("More actions for {0}", &[title]))
            .help(t("More actions"))
            .child(picture)
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .gap(3.)
                    .child(
                        text(title)
                            .font(k.ty.ui_medium)
                            .truncate()
                            .color(k.c.text_base),
                    )
                    .child(text(detail).font(k.ty.ui).truncate().color(k.c.text_muted)),
            )
            .child(icon(&icons::MORE, 14.).color(k.c.icon_muted)),
    )
    .on_press(|s: &mut Ink| {
        s.ext.settings.listed.submenu = None;
        s.open = Some(Open::Select(MORE));
    })
}

pub(super) fn additional(s: &Ink, menu: Menu) -> Menu {
    let inspector = if s.inspector_open && !crate::browser::panel::is_open(s) {
        "Hide inspector"
    } else {
        "Show inspector"
    };
    let chat = if crate::chat::conversation_shown(s) {
        "Hide chat"
    } else {
        "Show chat"
    };
    let mut menu = menu
        .item(
            MenuItem::new(t("Back"))
                .icon(&icons::CHEVRON_LEFT)
                .on_select(|s: &mut Ink| s.open = Some(Open::Main)),
        )
        .item(item("Agents", "", |s, _| open_agents(s)).icon(&icons::AGENT))
        .item(item(chat, "show-chat", crate::chat::toggle).icon(&icons::MESSAGE))
        .item(
            item(inspector, "toggle-inspector", |s, _| {
                settings::toggle_inspector(s)
            })
            .icon(&icons::PANEL_RIGHT),
        );
    if requests::has_assignments(s) {
        menu = menu.item(item("Review", "", show_requests).icon(&icons::PLAN));
    }
    for (label, glyph, ids) in [
        (
            "Canvas",
            &icons::LAYERS,
            &[
                "select-all",
                "find-layer",
                "show-directions",
                "rulers",
                "collapse-layers",
                "toggle-panels",
            ][..],
        ),
        (
            "Export",
            &icons::EXPORT,
            &[
                "export",
                "export-code-css",
                "export-code-tailwind",
                "export-clickable",
            ][..],
        ),
    ] {
        if let Some(item) = layers::submenu(s, (label, ids)) {
            menu = menu.item(item.icon(glyph));
        }
    }
    menu.separator()
}
