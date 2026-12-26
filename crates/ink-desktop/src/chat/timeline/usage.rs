use super::{Thread, caption, heading, note};
use crate::{settings::t, state::Ink, theme::kit};
use ink_provider::Usage;
use rune::{El, col, el, row, text};
use rune_kit::{Placement, Popover};

fn measured(thread: &Thread) -> Usage {
    thread
        .turns
        .iter()
        .rev()
        .find_map(|turn| turn.activity.usage)
        .unwrap_or_default()
}

pub(super) fn context(thread: &Thread) -> Option<u64> {
    let u = measured(thread);
    Some(
        u.context_used?
            .saturating_mul(100)
            .checked_div(u.context_size?)?
            .min(100),
    )
}

fn tokens(value: u64) -> String {
    let mut formatted = value.to_string();
    for i in (1..=formatted.len()).rev().step_by(3).skip(1) {
        formatted.insert(i, ',');
    }
    formatted
}

fn meter(percent: Option<u64>, width: f32, alert: bool) -> El {
    let k = &*kit();
    row()
        .w(width)
        .h(4.)
        .radius(2.)
        .fill(k.c.border_base)
        .children(percent.filter(|&p| p > 0).map(|p| {
            el().w((width * p as f32 / 100.).max(2.))
                .h(4.)
                .radius(2.)
                .fill(if alert {
                    k.c.danger.fg
                } else {
                    k.c.text_accent
                })
        }))
}

pub(in crate::chat) fn usage(thread: &Thread, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let percent = context(thread);
    let label = percent.map_or_else(|| "—".to_owned(), |p| format!("{p}%"));
    let id = thread.id;
    let open = thread.expanded.contains("usage");
    let trigger = k
        .interactive(
            row()
                .gap(7.)
                .h(24.)
                .px(4.)
                .radius(k.radius.sm)
                .items_center(),
        )
        .key("chat/usage")
        .role("button")
        .label(format!("{} · {label}", t("Context and usage")))
        .keyboard_focus_only()
        .help(t("Context window and provider usage"))
        .on_press(move |s: &mut Ink| {
            let thread = s.chat.active();
            if thread.id == id && !thread.expanded.remove("usage") {
                thread.expanded.insert("usage".into());
            }
        })
        .child(caption(t("Context")))
        .child(meter(percent, 50., percent >= Some(90)))
        .child(text(label).font(k.ty.small_medium).color(k.c.text_muted));
    let mut popup = Popover::new("chat/context")
        .label(t("Context and usage"))
        .open(open)
        .placement(Placement::TopEnd)
        .gutter(8.)
        .width(266.)
        .padding(14.)
        .trigger(trigger)
        .on_close(move |s: &mut Ink| {
            if let Some(thread) = s.chat.threads.first_mut().filter(|thread| thread.id == id) {
                thread.expanded.remove("usage");
            }
        });
    if open {
        popup = popup.child(details(thread, percent))
    }
    popup.build(k, layer)
}

fn details(thread: &Thread, percent: Option<u64>) -> El {
    let k = &*kit();
    let u = measured(thread);
    let mut view = col()
        .w_full()
        .gap(8.)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(
                    text(&thread.name)
                        .font(k.ty.ui_medium)
                        .truncate()
                        .shrink()
                        .min_w(0.),
                )
                .child(el().grow(1.))
                .child(caption(t("Usage"))),
        )
        .child(
            row()
                .w_full()
                .items_center()
                .pt(5.)
                .child(heading(t("Context window")))
                .child(el().grow(1.))
                .children(percent.map(|p| caption(format!("{p}% used")))),
        )
        .child(meter(percent, 234., percent >= Some(90)))
        .child(note(match (u.context_used, u.context_size) {
            (Some(n), Some(max)) if max > 0 => format!("{} / {} tokens", tokens(n), tokens(max)),
            (Some(n), _) => format!("{} context tokens", tokens(n)),
            _ => t("The provider hasn’t reported context use.").to_owned(),
        }));
    if let Some(n) = u.compacted_from {
        view = view.child(note(format!("Compacted from {} tokens", tokens(n))));
    }
    let mut counts = Vec::new();
    if let Some(n) = u.input {
        counts.push(format!("{} input", tokens(n)))
    }
    if let Some(n) = u.output {
        counts.push(format!("{} output", tokens(n)))
    }
    if !counts.is_empty() {
        view = view.child(note(counts.join(" · ")))
    }
    if let Some(n) = u.quota_used_percent {
        let left = 100u8.saturating_sub(n);
        view = view
            .child(
                row()
                    .w_full()
                    .items_center()
                    .pt(10.)
                    .border_sides([1., 0., 0., 0.], k.c.border_base)
                    .child(heading(t("Provider limit")))
                    .child(el().grow(1.))
                    .child(caption(format!("{left}% left"))),
            )
            .child(meter(Some(left as u64), 234., left <= 10));
    }
    if let Some(epoch) = u.quota_reset_at {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        view = view.child(note(format!(
            "Quota resets in {} min",
            epoch.saturating_sub(now).div_ceil(60)
        )));
    }
    view
}
