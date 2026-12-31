use super::{Access, COMPOSER, Ink, Thread, images, mentions};
use crate::{
    icons::{self, icon},
    settings::{t, tf},
    theme::menu_kit,
    wet::{self, Pours},
    widgets::keyboard_button,
};
use rune::{El, Key, Tx, col, row, text};
use rune_kit::{Placement, Popover, TextInput};

const ADDRESS: &str = "chat/website/address";

fn close(s: &mut Ink, tx: &mut Tx) {
    s.chat.plus = false;
    s.chat.website = None;
    tx.focus(COMPOSER, false);
}

fn insert(s: &mut Ink, label: &str, tx: &mut Tx) {
    let draft = &mut s.chat.active().draft;
    if draft.is_composing() {
        return;
    }
    draft.undo_group(|edit| {
        let (at, _) = edit.range();
        if at > 0 && !edit.text[..at].ends_with(char::is_whitespace) {
            edit.insert(" ");
        }
        edit.insert(label);
    });
    crate::chat::light::typed(s, tx);
    tx.focus(COMPOSER, false);
}

fn address(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() || input.contains(char::is_whitespace) {
        return None;
    }
    let url = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let host = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = host.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@')).then_some(url)
}

fn attach(s: &mut Ink, tx: &mut Tx) {
    let Some(url) = s.chat.website.as_ref().and_then(|edit| address(&edit.text)) else {
        return;
    };
    close(s, tx);
    insert(s, &format!("{url} "), tx);
}

fn website(edit: &rune::TextEdit) -> El {
    let k = &*menu_kit();
    let input = TextInput::new(edit)
        .label(t("Website address"))
        .placeholder("https://")
        .width(None)
        .height(30.)
        .on_edit(|s: &mut Ink| s.chat.website.as_mut().unwrap())
        .on_submit(attach)
        .build(k)
        .key(ADDRESS);
    let add = keyboard_button(k.interactive(row().h(28.).px(10.).center().fill(k.c.layer_02)))
        .key("chat/website/add")
        .role("button")
        .label(t("Add website"))
        .child(text(t("Add")).font(k.ty.ui_medium))
        .on_press(attach)
        .disabled(address(&edit.text).is_none());
    col()
        .w_full()
        .h(78.)
        .padding(8.)
        .gap(4.)
        .child(input)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .child(text(t("Website address")).font(k.ty.small).grow(1.))
                .child(add),
        )
}

pub(super) fn tiles(s: &Ink, thread: &Thread, trigger: El, layer: &mut Vec<El>) -> El {
    let k = &*menu_kit();
    let blocked = s.server.is_none() || (thread.parent.is_some() && thread.access == Access::Off);
    let mut list = row().w_full().h(78.).px(8.).gap(2.).items_center();
    for (key, title, glyph, disabled) in [
        ("chat/files", "Picture", Some(&icons::IMAGE), false),
        ("chat/mention", "Layer", None, blocked),
        ("chat/page", "Page", Some(&icons::LAYERS), blocked),
        ("chat/website", "Website", Some(&icons::WEB), false),
    ] {
        let mark = match glyph {
            Some(glyph) => icon(glyph, 18.),
            None => text("@").font(rune::TextStyle {
                size: 16.,
                line_height: 18.,
                ..k.ty.ui_medium
            }),
        };
        let tile = keyboard_button(k.interactive(col().size(58., 62.).center().gap(7.)))
            .role("button")
            .key(key)
            .label(t(title))
            .child(mark)
            .child(text(t(title)).font(k.ty.small).truncate())
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                if key == "chat/website" {
                    s.chat.website = Some(Default::default());
                    tx.focus_when_shown(ADDRESS, true);
                    return;
                }
                close(s, tx);
                match key {
                    "chat/files" => images::choose(s, tx),
                    "chat/mention" => mentions::begin(s, tx, false),
                    "chat/page" => {
                        if let Some(page) = s.full().pages.iter().find(|p| p.id == s.page_id) {
                            let context = tf("Page {0} ", &[&page.name]);
                            insert(s, &context, tx);
                        }
                    }
                    _ => unreachable!(),
                }
            })
            .disabled(disabled);
        list = list.child(wet::row(key, k.c.layer_01, k.c.text_base, tile));
    }
    let trigger = trigger.role("button").on_press(|s: &mut Ink, tx: &mut Tx| {
        let open = !s.chat.plus;
        s.chat.dismiss_menus();
        s.chat.plus = open;
        if open && tx.by_keys() {
            tx.focus_when_shown("chat/files", true);
        }
    });
    Popover::new("chat/plus")
        .content_key("chat/plus-menu")
        .label(t("Add to the draft"))
        .trigger(trigger)
        .open(s.chat.plus)
        .anchor_key("chat/composer")
        .placement(Placement::TopStart)
        .width(254.)
        .padding(0.)
        .gutter(10.)
        .surface_fill(k.c.layer_01)
        .exclude_anchor_press(false)
        .exclude_dismiss_keys(["chat/plus-trigger"])
        .focus_return(false)
        .close_on_escape(true)
        .on_close_tx(close)
        .on_key(|s: &mut Ink, e, tx| {
            if s.chat.website.is_some() {
                return false;
            }
            match e.key {
                Key::Right => tx.focus_next_in("chat/plus-menu", true),
                Key::Left => tx.focus_previous_in("chat/plus-menu", true),
                _ => return false,
            }
            true
        })
        .child(s.chat.website.as_ref().map(website).unwrap_or(list))
        .pour_up(k, layer)
}
