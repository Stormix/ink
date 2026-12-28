use super::{Thread, caption, heading, note};
use crate::icons::icon;
use crate::{chat::panel::COMPOSER, icons, settings::t, state::Ink, theme::kit};
use ink_provider::Usage;
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Placement, Popover, Progress, ProgressCircle};

fn measured(thread: &Thread) -> Option<Usage> {
    thread
        .turns
        .iter()
        .rev()
        .find_map(|turn| turn.activity.usage)
}

pub(super) fn context(thread: &Thread) -> Option<u64> {
    percent_used(measured(thread)?)
}

fn percent_used(u: Usage) -> Option<u64> {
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

pub(in crate::chat) fn usage(thread: &Thread, layer: &mut Vec<El>) -> Option<El> {
    let mut u = measured(thread)?;
    u.context_size = u.context_size.filter(|&n| n > 0);
    if u == Usage::default() {
        return None;
    }
    let k = &*kit();
    let percent = percent_used(u);
    let id = thread.id;
    let open = thread.expanded.contains("usage");
    let mut trigger = row()
        .gap(6.)
        .h(26.)
        .px(6.)
        .items_center()
        .radius(k.radius.sm);
    if open {
        trigger = trigger.fill(k.c.hover);
    }
    trigger = if let Some(p) = percent {
        let color = if p >= 90 {
            k.c.danger.fg
        } else {
            k.c.text_muted
        };
        trigger
            .label(format!("{} · {p}% used", t("Context window")))
            .child(
                ProgressCircle::new(p as f32 / 100.)
                    .size(15.)
                    .color(color)
                    .build(k)
                    .a11y_hidden(),
            )
            .child(text(format!("{p}%")).font(k.ty.small_medium).color(color))
    } else {
        trigger
            .label(t("Provider usage"))
            .child(icon(&icons::GAUGE, 16.).color(k.c.icon_muted))
    };
    let trigger = k
        .interactive(trigger)
        .key("chat/usage")
        .role("button")
        .keyboard_focus_only()
        .help(t("Context window and provider usage"))
        .on_press(move |s: &mut Ink| {
            let thread = s.chat.active();
            if thread.id == id && !thread.expanded.remove("usage") {
                thread.expanded.insert("usage".into());
            }
        });
    let mut popup = Popover::new("chat/context")
        .label(t("Context and usage"))
        .open(open)
        .placement(Placement::TopEnd)
        .gutter(20.)
        .width(248.)
        .padding(12.)
        .trigger(trigger)
        .close_on_escape(true)
        .on_close_tx(move |s: &mut Ink, tx: &mut Tx| {
            if let Some(thread) = s.chat.threads.first_mut().filter(|thread| thread.id == id) {
                thread.expanded.remove("usage");
                tx.focus(COMPOSER, false);
            }
        });
    if open {
        popup = popup.child(details(&thread.name, u, percent))
    }
    Some(row().pt(4.).child(popup.build(k, layer)))
}

fn meter(label: &str, percent: u64, alert: bool) -> El {
    let k = &*kit();
    Progress::new(Some(percent as f32 / 100.))
        .height(5.)
        .color(if alert {
            k.c.danger.fg
        } else {
            k.c.text_accent
        })
        .track_color(k.c.border_strong)
        .build(k)
        .label(label)
}

fn line(label: El, value: String) -> El {
    row()
        .w_full()
        .items_center()
        .gap(6.)
        .child(label)
        .child(el().grow(1.))
        .child(
            text(value)
                .font(kit().ty.small_medium)
                .wrap_anywhere()
                .shrink()
                .min_w(0.),
        )
}

fn details(provider: &str, u: Usage, percent: Option<u64>) -> El {
    let k = &*kit();
    let mut view = col().w_full().gap(8.);
    if let Some(p) = percent {
        let title = t("Context window");
        view = view
            .child(line(heading(title), format!("{p}% used")))
            .child(meter(title, p, p >= 90));
    } else if u.context_used.is_some()
        || u.context_size.is_some()
        || u.input.is_some()
        || u.output.is_some()
        || u.compacted_from.is_some()
    {
        view = view.child(heading(t("Usage")));
    }
    match (u.context_used, u.context_size) {
        (Some(n), Some(max)) => {
            view = view.child(note(format!("{} of {} tokens", tokens(n), tokens(max))))
        }
        (Some(n), _) => view = view.child(line(caption(t("Context tokens")), tokens(n))),
        (_, Some(max)) => {
            view = view.child(line(
                caption(t("Context window")),
                format!("{} tokens", tokens(max)),
            ))
        }
        _ => {}
    }
    for (label, count) in [
        ("Tokens before compaction", u.compacted_from),
        ("Input tokens", u.input),
        ("Output tokens", u.output),
    ] {
        if let Some(n) = count {
            view = view.child(line(caption(t(label)), tokens(n)));
        }
    }
    if let Some(n) = u.quota_used_percent {
        let left = 100u8.saturating_sub(n);
        let title = t("Provider limit");
        view = view
            .child(line(heading(title), format!("{left}% left")).pt(4.))
            .child(meter(title, left.into(), left <= 10));
    }
    let mut footer = row()
        .w_full()
        .items_center()
        .gap(6.)
        .pt(8.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(
            caption(provider)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate()
                .help_when_truncated(provider),
        );
    if let Some(epoch) = u.quota_reset_at {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        footer = footer.child(note(format!(
            "Quota resets in {} min",
            epoch.saturating_sub(now).div_ceil(60)
        )));
    }
    view.child(footer)
}
