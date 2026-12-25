use ink_model::Camera;
use rune::{El, Tx, icon, row, text};

use crate::{
    chrome, icons,
    settings::t,
    state::Ink,
    theme::{ink, kit},
    widgets::surface,
};

pub(in crate::extensions) struct PreviousView {
    pub(in crate::extensions) tab: u64,
    page: String,
    camera: Camera,
    selection: Vec<String>,
}

/// Keep the designer's original place through any number of visits to edits or requests.
pub fn inspect(s: &mut Ink, id: &str) -> bool {
    if !s.finish_drafts() {
        return false;
    }
    let before = s.ext.previous_view.is_none().then(|| PreviousView {
        tab: s.tab_id,
        page: s.page_id.clone(),
        camera: s.view.camera,
        selection: s.selection.clone(),
    });
    if !s.reveal_layer(id) {
        return false;
    }
    if before.is_some() {
        s.ext.previous_view = before;
    }
    true
}

fn available(s: &Ink) -> bool {
    !s.at_home
        && (s.ext.drawer.is_none() || crate::extensions::history_open(s))
        && s.ext
            .previous_view
            .as_ref()
            .is_some_and(|view| view.tab == s.tab_id)
}

pub fn return_to_view(s: &mut Ink) -> bool {
    if !available(s) {
        return false;
    }
    if !s.finish_drafts() {
        return true;
    }
    let Some(mut view) = s.ext.previous_view.take() else {
        return false;
    };
    if !s.show_page(&view.page) {
        s.say(t("The previous page was removed"), "");
        return true;
    }
    view.selection.retain(|id| s.committed().node(id).is_some());
    s.select(view.selection);
    crate::requests::dismiss_pin(s);
    s.restore_camera(view.camera);
    true
}

pub(in crate::extensions) fn back_button(s: &Ink) -> Option<El> {
    if !available(s) {
        return None;
    }
    let k = &*kit();
    let [left, _, right, _] = s.insets();
    let space = (s.view.size[0] - left - right).max(38.);
    let label = t("Return to previous view");
    let mut button = row()
        .key("return-to-view")
        .h(36.)
        .max_w(space)
        .px(10.)
        .gap(10.)
        .items_center()
        .radius(k.radius.md)
        .role("button")
        .label(label)
        .help(label)
        .shortcut_hint("Esc")
        .focusable(true)
        .focus_ring(2., 1., k.c.border_focus)
        .child(icon(&icons::UNDO, 16.).color(k.c.icon_accent));
    if space > 160. {
        button = button
            .child(
                text(label)
                    .font(k.ty.ui_medium)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .child(
                text(t("Esc"))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .px(6.)
                    .py(2.)
                    .radius(k.radius.sm)
                    .fill(ink().field),
            );
    }
    let button = k
        .interactive(button)
        .keyboard_focus_only()
        .press_on_return()
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            return_to_view(s);
            tx.blur();
        });
    Some(
        row()
            .pin(
                Some(left),
                Some(chrome::TITLEBAR + ink().gutter + 8.),
                Some(right),
                None,
            )
            .justify_center()
            .child(surface(row().child(button))),
    )
}
