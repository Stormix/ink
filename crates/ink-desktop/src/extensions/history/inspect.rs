use ink_model::Camera;
use rune::{El, Tx, row, text};

use crate::{
    chrome,
    design::manager,
    icons,
    icons::icon,
    settings::t,
    state::Ink,
    theme::{ink, kit},
    widgets::surface,
};

pub(in crate::extensions) struct PreviousView {
    pub(in crate::extensions) tab: u64,
    canvas: CanvasView,
    usage: Option<Box<Usage>>,
}

struct Usage {
    origin: manager::Origin,
    drawer: Option<crate::extensions::Drawer>,
    history: Option<CanvasView>,
}

struct CanvasView {
    page: String,
    camera: Camera,
    selection: Vec<String>,
}

impl CanvasView {
    fn capture(s: &Ink) -> Self {
        Self {
            page: s.page_id.clone(),
            camera: s.view.camera,
            selection: s.selection.clone(),
        }
    }
}

/// Keep the designer's original place through any number of visits to edits or requests.
pub fn inspect(s: &mut Ink, id: &str) -> bool {
    if !s.finish_drafts() {
        return false;
    }
    let before = s.ext.previous_view.is_none().then(|| PreviousView {
        tab: s.tab_id,
        canvas: CanvasView::capture(s),
        usage: None,
    });
    if !s.reveal_layer(id) {
        return false;
    }
    if before.is_some() {
        s.ext.previous_view = before;
    }
    true
}

pub fn inspect_usage(s: &mut Ink, id: &str, origin: manager::Origin, tx: &mut Tx) {
    let canvas = CanvasView::capture(s);
    let drawer = s.ext.drawer.take();
    if !s.reveal_layer(id) {
        s.ext.drawer = drawer;
        origin.restore(s, tx);
        return;
    }
    // Visiting a use from History must leave the original return trip available.
    let history = s
        .ext
        .previous_view
        .take()
        .and_then(|view| match view.usage {
            Some(usage) => usage.history,
            None => Some(view.canvas),
        });
    s.ext.previous_view = Some(PreviousView {
        tab: s.tab_id,
        canvas,
        usage: Some(Box::new(Usage {
            origin,
            drawer,
            history,
        })),
    });
    tx.blur();
}

fn available(s: &Ink) -> Option<&PreviousView> {
    s.ext.previous_view.as_ref().filter(|view| {
        view.tab == s.tab_id
            && !s.at_home
            && manager::dialogs_closed(s)
            && (s.ext.drawer.is_none() || crate::extensions::history_open(s))
    })
}

pub fn return_to_view(s: &mut Ink, tx: &mut Tx) -> bool {
    if available(s).is_none() {
        return false;
    }
    tx.blur();
    if !s.finish_drafts() {
        return true;
    }
    let Some(previous) = s.ext.previous_view.take() else {
        return false;
    };
    let mut view = previous.canvas;
    let usage = previous.usage.map(|usage| {
        s.ext.previous_view = usage.history.map(|canvas| PreviousView {
            tab: s.tab_id,
            canvas,
            usage: None,
        });
        (usage.origin, usage.drawer)
    });
    if s.show_page(&view.page) {
        view.selection.retain(|id| s.committed().node(id).is_some());
        s.select(view.selection);
        crate::requests::dismiss_pin(s);
        s.restore_camera(view.camera);
    } else {
        s.say(t("The previous page was removed"), "");
    }
    if let Some((origin, drawer)) = usage {
        s.ext.drawer = drawer;
        origin.restore(s, tx);
    }
    true
}

pub(in crate::extensions) fn back_button(s: &Ink) -> Option<El> {
    let view = available(s)?;
    let k = &*kit();
    let [left, _, right, _] = s.insets();
    let space = (s.view.size[0] - left - right).max(38.);
    let label = match &view.usage {
        Some(usage) => usage.origin.return_label(),
        None => t("Return to previous view"),
    };
    let mut button = row()
        .key("return-to-view")
        .h(36.)
        .max_w(space)
        .px(8.)
        .gap(8.)
        .items_center()
        .radius(k.radius.md)
        .role("button")
        .label(label)
        .help(label)
        .shortcut_hint("Esc")
        .focusable(true)
        .focus_ring(2., 1., k.c.border_focus)
        .child(icon(&icons::UNDO, 16.).color(k.c.icon_accent));
    let review = view
        .usage
        .as_ref()
        .is_some_and(|usage| matches!(usage.origin, manager::Origin::Review(_)));
    if space > 160. || (review && space >= 118.) {
        let label = if review && space < 222. {
            t("Review")
        } else {
            label
        };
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
            return_to_view(s, tx);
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
