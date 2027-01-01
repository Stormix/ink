use super::{Thread, caption, heading, note};
use crate::{
    settings::{t, tf},
    theme::kit,
};
use ink_provider::Usage;
use rune::{El, col, el, row, text};
use rune_kit::Progress;

pub(in crate::chat) fn measured(thread: &Thread) -> Option<Usage> {
    let mut usage = thread
        .turns
        .iter()
        .rev()
        .take_while(|turn| turn.ended.is_none())
        .find_map(|turn| turn.activity.usage)?;
    usage.context_size = usage.context_size.filter(|&n| n > 0);
    (usage != Usage::default()).then_some(usage)
}

pub(in crate::chat) fn context(thread: &Thread) -> Option<u64> {
    percent_used(measured(thread)?)
}

pub(in crate::chat) fn percent_used(u: Usage) -> Option<u64> {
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

pub(in crate::chat) fn token_summary(u: Usage) -> (&'static str, String) {
    if let Some(n) = u.context_used {
        return (t("Context tokens"), tokens(n));
    }
    match (u.input, u.output, u.context_size, u.compacted_from) {
        (Some(input), Some(output), ..) => (
            t("Tokens"),
            tf("{0} in · {1} out", &[&tokens(input), &tokens(output)]),
        ),
        (Some(n), None, ..) => (t("Input tokens"), tokens(n)),
        (None, Some(n), ..) => (t("Output tokens"), tokens(n)),
        (_, _, Some(n), _) => (t("Context window"), tf("{0} tokens", &[&tokens(n)])),
        (_, _, _, Some(n)) => (t("Before compaction"), tf("{0} tokens", &[&tokens(n)])),
        _ => (
            t("Quota resets in"),
            u.quota_reset_at.map(reset_time).unwrap_or_default(),
        ),
    }
}

fn reset_time(epoch: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    tf(
        "{0} min",
        &[&epoch.saturating_sub(now).div_ceil(60).to_string()],
    )
}

pub(in crate::chat) fn usage_details(thread: &Thread) -> Option<El> {
    let u = measured(thread)?;
    Some(details(&thread.name, u, percent_used(u)))
}

fn meter(label: &str, percent: u64, alert: bool) -> El {
    let k = &*kit();
    Progress::new(Some(percent as f32 / 100.))
        .height(5.)
        .color(if alert { k.c.text_base } else { k.c.text_muted })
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
                .font(kit().ty.mono)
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
        footer = footer.child(note(tf("Quota resets in {0}", &[&reset_time(epoch)])));
    }
    view.child(footer)
}
