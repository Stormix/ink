use crate::widgets::Button;
use ink_model::{Command, Conflict};
use rune::{El, col, row, text};
use rune_kit::ButtonVariant;
use serde_json::Value;

use crate::{
    chrome,
    settings::{t, tf},
    state::{Ink, Retry},
    theme::{kit, stripe},
    widgets::{keyboard_button, soft_button, surface},
};

const WIDTH: f32 = 296.;

pub fn visible(s: &Ink) -> Option<(&Retry, &Conflict, &Value)> {
    let notice = s.notice.as_ref()?;
    let retry = notice.retry.as_ref()?;
    let [conflict] = retry.conflicts.as_slice() else {
        return None;
    };
    let [Command::Update { id, patch }] = retry.commands.as_slice() else {
        return None;
    };
    if id != &conflict.id
        || patch.len() != 1
        || retry.page != s.page_id
        || notice.offer.is_some()
        || notice.import.is_some()
        || notice.watch.is_some()
        || s.at_home
        || chrome::has_dialog(s)
        || crate::browser::panel::is_expanded(s)
        || crate::requests::is_open(s)
        || !s.shown().item(id)?.visible
    {
        return None;
    }
    let [left, top, right, bottom] = s.insets();
    if s.view.size[0] - left - right < WIDTH || s.view.size[1] - top - bottom < 200. {
        return None;
    }
    Some((retry, conflict, patch.get(&conflict.field)?))
}

fn display(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), |v| v.to_string()),
        _ => value.to_string(),
    }
}

pub fn card(s: &Ink) -> Option<El> {
    let (retry, conflict, mine) = visible(s)?;
    let k = &*kit();
    let item = s.shown().item(&conflict.id)?;
    let [x, y, w, _] = s.view.rect(item.bounds);
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let x = if x + w + 12. + WIDTH <= width - right {
        x + w + 12.
    } else {
        x - WIDTH - 12.
    };
    let x = x.clamp(left, width - right - WIDTH);
    let y = y.clamp(top, height - bottom - 200.);
    let session = conflict
        .revision
        .and_then(|rev| s.changes.iter().find(|c| c.revision == rev))
        .map(|change| change.author.as_str());
    let name = session.map_or(t("Someone else"), |who| chrome::name(s, who));
    let title = tf("{0} changed {1} too", &[name, &item.node.name]);
    let field = conflict.field.replace('_', " ");
    let current = display(&conflict.current);
    let mine = display(mine);
    let words = tf(
        "You set {0} to {1}. {2} set it to {3}.",
        &[&field, &mine, name, &current],
    );
    let mut panel = col()
        .key("conflict")
        .role("alert")
        .label(title.clone())
        .absolute(x, y)
        .w(WIDTH)
        .px(16.)
        .py(16.)
        .gap(8.)
        .child(
            row()
                .items_center()
                .gap(8.)
                .children(session.and_then(|who| s.colors.assigned(who)).map(stripe))
                .child(
                    text(title.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .help_when_truncated(title),
                ),
        );
    if retry.show_both {
        for (author, value) in [(t("You"), mine), (name, current)] {
            let line = tf("{0} set {1} to {2}", &[author, &field, &value]);
            panel = panel.child(
                text(line.clone())
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .wrap_anywhere()
                    .max_lines(3)
                    .selectable(true)
                    .help_when_truncated(line),
            );
        }
    } else {
        panel = panel.child(
            text(words.clone())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap_anywhere()
                .max_lines(2)
                .help_when_truncated(words),
        );
    }
    // Two failed edits can share a base revision, even on the same field.
    let id = retry.id;
    let displayed = move |s: &Ink| visible(s).is_some_and(|(r, ..)| r.id == id);
    let keep = Button::new(t("Keep mine"))
        .variant(ButtonVariant::Contrast)
        .on_press(move |s: &mut Ink| {
            if !displayed(s) {
                return;
            }
            s.settle_nudge();
            if displayed(s)
                && let Some(retry) = s.notice.take().and_then(|n| n.retry)
            {
                s.commit(retry.revision, &retry.label, retry.commands);
            }
        })
        .build(k)
        .key("conflict/mine");
    let accept = soft_button(t("Keep current"))
        .on_press(move |s: &mut Ink| {
            if displayed(s) {
                s.notice = None;
            }
        })
        .build(k)
        .key("conflict/current");
    let details = Button::new(t(if retry.show_both {
        "Show less"
    } else {
        "Show both"
    }))
    .variant(ButtonVariant::GhostMuted)
    .on_press(move |s: &mut Ink| {
        if displayed(s)
            && let Some(r) = s.notice.as_mut().and_then(|n| n.retry.as_mut())
        {
            r.show_both = !r.show_both;
        }
    })
    .build(k)
    .key("conflict/both");
    let actions = row()
        .w_full()
        .gap(4.)
        .flex_wrap()
        .children([keep, accept, details].map(|button| keyboard_button(button.h(26.).px(6.))));
    Some(surface(panel.child(actions)).fill(k.c.layer_01))
}
