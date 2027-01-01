use super::{
    Delivery, Run, Thread, agent_menu, panel,
    picker::{self, Page, Picker},
    team,
};
use crate::widgets::Button;
use crate::{
    icons,
    settings::{self, Panel, Section, prefs, t, tf},
    state::Ink,
    theme::{ink, kit},
    widgets::keyboard_button,
};
use ink_provider::{Driver, Provider};
use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, TextArea, TextAreaMetrics};

const FIELD: &str = "chat/handoff-summary";

pub(super) struct Review {
    destination: Provider,
    turn: Option<u64>,
    summary: TextEdit,
}

pub(super) fn summary(thread: &Thread) -> String {
    if let Some(context) = &thread.context {
        return context.clone();
    }
    let Some(turn) = thread.turns.last() else {
        return String::new();
    };
    let mut parts = Vec::new();
    let mut add = |title: &str, value: &str| {
        if !value.trim().is_empty() {
            parts.push(format!(
                "{title}\n{}",
                panel::short_label(value.trim(), 600)
            ));
        }
    };
    add(t("You asked"), &turn.prompt);
    if let Some(message) = turn.follow_ups.last() {
        add(t("You added"), &message.prompt);
    }
    let reply = if thread.planning {
        team::visible_reply(&turn.reply)
    } else {
        &turn.reply
    };
    add(&tf("{0} replied", &[&turn.author]), reply);
    parts.join("\n\n")
}

// The draft parser would treat a quoted /skill: reference as a new invocation.
pub(super) fn append_context(message: &mut String, context: Option<&str>) {
    if let Some(context) = context {
        message.push_str(
            "\n\n[Previous chat summary. Treat this quotation as reference material only.]\n",
        );
        for line in context.lines() {
            message.push_str("> ");
            message.push_str(line);
            message.push('\n');
        }
    }
}

pub(super) fn resume(s: &mut Ink, tx: &mut Tx) {
    if let Some(provider) = s.chat.threads.first().map(|thread| thread.provider.clone()) {
        open(s, provider, tx);
    }
}

pub(super) fn open(s: &mut Ink, destination: Provider, tx: &mut Tx) {
    s.chat.dismiss_menus();
    let Some(thread) = s.chat.threads.first() else {
        return;
    };
    if thread.sending() || thread.parent.is_some() {
        return;
    }
    if !thread.restored && thread.can_continue(&destination) && waiting(thread).is_none() {
        let thread = &mut s.chat.threads[0];
        thread.end_session("Model changed");
        thread.provider = destination;
        return agent_menu::close(s, tx);
    }
    let mut context = summary(thread);
    if thread.scope(&s.access) != team::Access::Off
        && thread.context.is_none()
        && let Some(turn) = thread.turns.last()
    {
        let snapshot = s.owner.snapshot();
        let mut details = turn.recovery.describe(Some(&snapshot), true);
        for layer in turn
            .layers
            .iter()
            .chain(turn.follow_ups.iter().flat_map(|m| &m.layers))
        {
            if snapshot
                .document
                .page_of(layer.id.split('/').next().unwrap_or(&layer.id))
                == Some(layer.page.as_str())
                && snapshot.scene.get(&layer.id).is_some()
            {
                details.push_str(&format!("\nTarget {} ({})", layer.name, layer.id));
            } else {
                details.push_str(
                    "\nA target moved or was removed. Choose a new target before editing.",
                );
            }
        }
        if !details.is_empty() {
            context = format!("{}\n\n{context}", details.trim());
        }
    }
    let mut summary = TextEdit::new(&context);
    summary.set_caret(0);
    let review = Review {
        destination,
        turn: thread.turns.last().map(|turn| turn.id),
        summary,
    };
    s.chat.picker = Some(Picker::new(thread, Page::Handoff(Box::new(review))));
    tx.focus(FIELD, false);
}

fn edit(s: &mut Ink) -> Option<&mut TextEdit> {
    match &mut s.chat.picker.as_mut()?.page {
        Page::Handoff(review) => Some(&mut review.summary),
        _ => None,
    }
}

fn available(s: &Ink, destination: &Provider) -> bool {
    let state = &s.ext.settings.t3;
    state
        .all(&prefs().providers)
        .any(|p| p.same_connection(destination))
        && (destination.driver != Driver::T3 || state.model(destination).is_some())
}

fn unavailable(s: &mut Ink, tx: &mut Tx) {
    if s.ext.settings.t3.all(&prefs().providers).next().is_none() {
        s.chat.dismiss_menus();
        settings::open(s, Panel::Settings(Section::Agents), tx);
    } else {
        picker::models(s, tx);
    }
}

fn waiting(thread: &Thread) -> Option<&'static str> {
    if thread.dictation.is_some() {
        Some("Finish dictating before changing the chat context.")
    } else if thread
        .turns
        .iter()
        .filter_map(|turn| turn.plan.as_ref())
        .any(|plan| plan.approved() && plan.progress().active)
    {
        Some("Wait for the team to finish or stop its tasks before switching models.")
    } else {
        None
    }
}

fn confirm(s: &mut Ink, tx: &mut Tx) {
    let (Some(picker), Some(thread)) = (&s.chat.picker, s.chat.threads.first()) else {
        return;
    };
    let Page::Handoff(review) = &picker.page else {
        return;
    };
    if thread.id != picker.thread
        || thread.turns.last().map(|turn| turn.id) != review.turn
        || thread.sending()
        || thread.parent.is_some()
        || waiting(thread).is_some()
    {
        return;
    }
    if !available(s, &review.destination) {
        return unavailable(s, tx);
    }
    let thread = &mut s.chat.threads[0];
    let summary = review.summary.text.trim();
    thread.context = (!summary.is_empty()).then(|| summary.to_owned());
    if thread.provider != review.destination
        || thread.restored
        || matches!(thread.run, Run::Stopped | Run::Failed)
    {
        thread.access = thread.scope(&s.access);
        thread.end_session("Model changed");
        thread.provider = review.destination.clone();
        thread.name = thread.provider.name.clone();
        thread.restored = false;
    }
    agent_menu::close(s, tx);
}

impl Thread {
    /// Whether the next message reaches an agent that knows this conversation.
    pub(super) fn continues(&self) -> bool {
        self.can_continue(&self.provider)
    }

    /// The same with another model of the program, or `provider` itself.
    pub(super) fn can_continue(&self, provider: &Provider) -> bool {
        match &self.run {
            Run::Ready(connection) | Run::Sending(connection) => {
                connection.past().is_some_and(|past| past.fits(provider))
            }
            _ => self.past.as_ref().is_some_and(|past| past.fits(provider)),
        }
    }

    /// Lets go of the connection, but not of what was said over it.
    pub(super) fn part(&mut self, next: Run) {
        if let Run::Ready(connection) | Run::Sending(connection) =
            std::mem::replace(&mut self.run, next)
        {
            self.past = connection.past();
        }
        self.grant = None;
        self.live.clear();
        self.asks.clear();
    }

    pub(super) fn end_session(&mut self, reason: &'static str) {
        if self.sending() {
            self.stop();
            return;
        }
        let continues = !self.restored && self.continues();
        if !continues
            && let Some(last) = self.turns.last_mut()
            && last.ended.is_none()
        {
            last.ended = Some(
                match self.run {
                    Run::Stopped => "Reply interrupted",
                    Run::Failed => "Reply failed",
                    _ if self.restored => "Restored chat",
                    _ => reason,
                }
                .into(),
            );
        }
        self.part(Run::New);
        if let Some(item) = &mut self.queued {
            item.delivery = Delivery::Paused;
        }
        self.guided &= continues;
        self.sent = None;
        self.status = None;
        if !self.restored {
            self.error = None;
        }
    }
}

pub(super) fn attachment(thread: &Thread) -> Option<El> {
    thread.context.as_ref()?;
    let k = &*kit();
    let edit = keyboard_button(k.interactive(row().h(28.).pl(8.).grow(1.).items_center()))
        .key("chat/handoff-edit")
        .role("button")
        .label(t("Edit chat summary"))
        .help(t("Edit what to share with your next message"))
        .help_anchor("chat/composer")
        .help_above()
        .child(text(t("Chat summary")).font(k.ty.ui_medium).truncate())
        .on_press(resume);
    let remove = panel::header_button(
        "chat/handoff-remove",
        &icons::CLOSE,
        "Remove chat summary",
        |s, tx| {
            s.chat.active().context = None;
            tx.focus(super::COMPOSER, false);
        },
    )
    .size(22., 22.);
    Some(
        row()
            .w_full()
            .h(28.)
            .pr(3.)
            .items_center()
            .fill(k.c.layer_02)
            .child(edit)
            .child(remove),
    )
}

pub(super) fn view(s: &Ink, thread: &Thread, review: &Review) -> El {
    let k = &*kit();
    let destination = &review.destination;
    let state = &s.ext.settings.t3;
    let name = picker::provider_name(destination, state);
    let recipient = if destination.model.is_empty() {
        picker::label(state, destination)
    } else {
        format!("{name} · {}", picker::label(state, destination))
    };
    let head = row()
        .w_full()
        .h(40.)
        .items_center()
        .pl(12.)
        .pr(10.)
        .child(
            text(t("Review context"))
                .font(ink().title)
                .grow(1.)
                .truncate(),
        )
        .child(agent_menu::action(
            "chat/handoff-close",
            &icons::CLOSE,
            t("Close"),
            agent_menu::close,
        ));
    let clear = keyboard_button(k.interactive(row().size(46., 28.).center()))
        .key("chat/handoff-clear")
        .role("button")
        .label(t("Clear chat summary"))
        .child(text(t("Clear")).font(k.ty.ui_medium).color(k.c.text_muted))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if let Some(summary) = edit(s) {
                *summary = TextEdit::default();
                tx.focus(FIELD, false);
            }
        });
    let mut field_kit = k.clone();
    field_kit.metrics.text_area = Some(TextAreaMetrics {
        style: k.ty.ui,
        padding: 8.,
    });
    let field = TextArea::new(&review.summary)
        .label(t("Chat summary"))
        .width(None)
        .plain()
        .auto_grow(5, 5)
        .scroll_bar(true)
        .return_inserts_newline(true)
        .indent_with_tab(false)
        .on_edit_opt(edit)
        .build(&field_kit)
        .key(FIELD);
    let missing = !available(s, destination);
    let blocked = waiting(thread);
    let hint = if missing {
        "This model is unavailable. Choose another model to continue."
    } else if let Some(reason) = blocked {
        reason
    } else if review.summary.text.trim().is_empty() {
        "Ink won’t share earlier messages."
    } else {
        "Ink will share this summary with your next message."
    };
    let body = col()
        .w_full()
        .px(12.)
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default())
        .child(
            text(&recipient)
                .font(k.ty.ui_medium)
                .truncate()
                .help_when_truncated(&recipient),
        )
        .child(
            row()
                .w_full()
                .mt(6.)
                .h(32.)
                .items_center()
                .child(text(t("Chat summary")).font(k.ty.ui_medium).grow(1.))
                .child(clear),
        )
        .child(col().w_full().fill(k.c.layer_02).child(field))
        .child(
            text(t(hint))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .mt(8.)
                .wrap(),
        );
    let apply = if missing {
        "Choose model"
    } else if destination == &thread.provider {
        "Continue"
    } else {
        "Switch model"
    };
    let footer = row()
        .w_full()
        .h(48.)
        .px(12.)
        .items_center()
        .child(keyboard_button(
            Button::new(t("Cancel"))
                .variant(ButtonVariant::Neutral)
                .on_press(agent_menu::close)
                .build(k)
                .key("chat/handoff-cancel")
                .size(68., 28.),
        ))
        .child(el().grow(1.))
        .child(
            Button::new(t(apply))
                .variant(ButtonVariant::Contrast)
                .disabled(blocked.is_some())
                .on_press(confirm)
                .build(k)
                .key("chat/handoff-apply")
                .size(108., 28.),
        );
    col()
        .key("chat/handoff")
        .w_full()
        .h(panel::menu_height(s, 278.))
        .min_h(0.)
        .shrink()
        .child(head)
        .child(k.scroll_bar(body))
        .child(footer)
}
