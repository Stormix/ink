use super::{Access, Ink, Page, Thread, apply_access, name, open, panel, picker};
use crate::{
    chat::{agent_drop, handoff, signal},
    settings::{prefs, t, tf},
    theme::{ink, menu_kit},
    widgets::keyboard_button,
};
use ink_provider::Provider;
use rune::{El, ScrollSpec, Tx, col, row, text};

fn select(s: &mut Ink, provider: &Provider, tx: &mut Tx) {
    let Some(thread) = s.chat.threads.first() else {
        return;
    };
    if thread.provider.id == provider.id {
        return open(s, Page::Agent, tx);
    }
    if thread.sending() || thread.parent.is_some() {
        return;
    }
    if thread.restored || !thread.turns.is_empty() || thread.context.is_some() {
        return handoff::open(s, provider.clone(), tx);
    }
    let access = thread.access.min(Access::Review);
    s.chat.fresh(access, thread.planning, true);
    let next = s.chat.active();
    next.provider = provider.clone();
    next.name.clone_from(&provider.name);
    open(s, Page::Roster, tx);
}

pub(super) fn view(s: &Ink, thread: &Thread) -> El {
    let k = &*menu_kit();
    let wet = ink().wet.unwrap();
    let saved = prefs();
    let state = &s.ext.settings.t3;
    let mut list = col()
        .w_full()
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default());
    let mut count = 0;
    let current = &thread.provider;
    let others = state.all(&saved.providers).filter(|p| p.id != current.id);
    for provider in std::iter::once(current).chain(others) {
        count += 1;
        let selected = provider.id == current.id;
        let target = provider.clone();
        let title = if selected {
            name(s, thread).to_owned()
        } else if provider.name == "Claude Code" {
            "Claude".to_owned()
        } else {
            picker::provider_name(provider, state)
        };
        let status = s
            .chat
            .threads
            .iter()
            .filter(|t| t.provider.id == provider.id)
            .find_map(signal::status)
            .unwrap_or_else(|| t("Ready"));
        let label = if selected {
            t("Agent settings")
        } else {
            &title
        };
        let base = if selected { wet.chosen } else { k.c.layer_01 };
        let key = format!("chat/provider/{}", provider.id);
        let choice = keyboard_button(
            k.interactive(
                row()
                    .w_full()
                    .h(44.)
                    .shrink_by(0.)
                    .items_center()
                    .px(11.)
                    .gap(10.)
                    .fill(base),
            ),
        )
        .role("button")
        .key(&key)
        .label(&title)
        .help(label)
        .description(status)
        .a11y_selected(selected)
        .child(agent_drop(wet.agent(&provider.name), 22.))
        .child(
            text(&title)
                .font(k.ty.ui)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(&title),
        )
        .child(
            text(status)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .max_w(96.)
                .truncate(),
        )
        .on_press(move |s: &mut Ink, tx: &mut Tx| select(s, &target, tx))
        .disabled(!selected && (thread.sending() || thread.parent.is_some()));
        list = list.child(crate::wet::row(key, base, k.c.text_base, choice));
    }
    let effective = thread.scope(&s.access);
    let permission = tf(
        match effective {
            Access::Off => "{0} can only chat",
            Access::Review => "{0} can look and comment",
            Access::Propose => "{0} asks before each change",
            Access::Edit => "{0} can change this design",
        },
        &[name(s, thread)],
    );
    let disabled = s.server.is_none() || thread.parent.is_some();
    let line = keyboard_button(k.interactive(row().h(28.).w_full().items_center().px(10.)))
        .key("chat/access")
        .role("button")
        .label(t("Canvas access"))
        .description(&permission)
        .help(t("Canvas access"))
        .child(
            text(&permission)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .help_when_truncated(&permission),
        )
        .on_press(|s: &mut Ink, tx: &mut Tx| open(s, Page::Access, tx))
        .disabled(disabled);
    let mut levels = row().w_full().h(29.).px(2.).py(2.).fill(k.c.layer_02);
    for (level, label) in [
        (Access::Review, "Look"),
        (Access::Propose, "Ask first"),
        (Access::Edit, "Edit"),
    ] {
        let id = thread.id;
        let selected = effective == level;
        let blocked = disabled || (thread.limited(&s.access) && level >= Access::Propose);
        let bg = if selected { wet.chosen } else { k.c.layer_02 };
        let fg = if selected {
            k.c.text_base
        } else {
            k.c.text_muted
        };
        levels = levels.child(
            keyboard_button(k.interactive(row().w(0.).grow(1.).h(25.).center().fill(bg)))
                .key(level.label())
                .role("radio")
                .checked(selected)
                .label(t(label))
                .help(t(level.label()))
                .child(text(t(label)).font(k.ty.ui).color(fg).truncate())
                .on_press(move |s: &mut Ink, tx: &mut Tx| apply_access(s, tx, id, level))
                .disabled(blocked),
        );
    }
    let height = 73. + 44. * count as f32;
    col()
        .w_full()
        .h(panel::menu_height(s, height).min(height))
        .px(8.)
        .py(8.)
        .child(k.scroll_bar(list))
        .child(line.shrink_by(0.))
        .child(levels.shrink_by(0.))
}
