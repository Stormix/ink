use std::{sync::atomic::Ordering::Relaxed, time::Duration};

use crate::widgets::Button;
use rune::{El, Tx, col, el, privacy, row, text};
use rune_kit::{ButtonVariant, ControlSize, Placement, Progress, Spinner, popover};

use super::{
    Setup, Stage, Trouble, cancel, dismiss_setup, download, finish, mic::METER, prepare, retry,
    shown, skip, store, toggle,
};
use crate::{
    chat, icons,
    icons::icon,
    onboarding,
    settings::{self, Action, prefs, shortcut_label, t, tf},
    state::Ink,
    tabs,
    theme::kit,
    widgets::{dot, keyboard_button, mini, soft_button, surface},
};

fn small(label: impl Into<String>) -> El {
    let k = &*kit();
    text(label.into()).font(k.ty.small).color(k.c.text_muted)
}

fn time(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn meter(s: &Ink, width: f32) -> El {
    // The newest sound is on the right.
    row()
        .w(width)
        .min_w(0.)
        .shrink()
        .h(METER[1])
        .clip_x()
        .child(
            el().key("voice/meter")
                .size(METER[0], METER[1])
                .pin(None, Some(0.), Some(0.), None)
                .live_shape(&s.ext.voice.meter),
        )
}

fn stop(key: &'static str, press: fn(&mut Ink, &mut Tx)) -> El {
    let k = &*kit();
    k.interactive(
        row()
            .key(key)
            .size(30., 30.)
            .shrink_by(0.)
            .center()
            .fill(k.c.danger.fg)
            .role("button")
            .label(t("Stop recording"))
            .help(t("Stop recording"))
            .help_keys(Action::find("dictate").into_iter().flat_map(Action::caps)),
    )
    .keyboard_focus_only()
    .on_press(press)
    .child(dot(k.c.bg_base, 9.))
}

pub fn button(s: &Ink) -> Option<El> {
    if !prefs().voice {
        return None;
    }
    let k = &*kit();
    let button = row()
        .key("chat/dictate")
        .role("button")
        .size(26., 28.)
        .center()
        .label(t("Dictate"))
        .help_anchor("chat/composer")
        .help_above()
        .child(icon(&icons::MICROPHONE, 14.).color(k.c.icon_muted));
    if matches!(s.ext.voice.setup, Setup::Loading(_)) {
        return Some(
            button
                .aria_disabled(true)
                .help(t("Downloading voice input")),
        );
    }
    let button = keyboard_button(k.interactive(button))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            toggle(s, tx);
            // Without the keyboard a message box in a short panel leaves room for the offer.
            if !super::is_offering(s) {
                chat::focus(s, tx);
            }
        })
        .help(t("Dictate"))
        .help_keys(Action::find("dictate").into_iter().flat_map(Action::caps))
        // Passing over the button on the way to Send shouldn't load the model.
        .hover_delays(Duration::from_millis(150), Duration::ZERO)
        .on_hover_change(|s: &mut Ink, over, tx: &mut Tx| {
            if over {
                prepare(s);
            }
            tx.live_only();
        });
    Some(button)
}

/// The two composer rows while its draft waits for dictation.
pub fn recorder(s: &Ink, send: Option<El>, agent: El) -> Option<(El, El)> {
    let take = shown(s).filter(|take| take.is_busy())?;
    let k = &*kit();
    let held = s.ext.voice.hold.as_ref().is_some_and(|hold| hold.long);
    let status = match &take.stage {
        Stage::Opening => "Starting…",
        Stage::Recording { .. } if held => "Release to stop",
        Stage::Recording { .. } => "Recording",
        Stage::Polishing(_) => "Cleaning up…",
        _ if take.send => "Sending when ready…",
        _ => "Transcribing…",
    };
    let elapsed = (!held && matches!(take.stage, Stage::Recording { .. })).then(|| {
        text(time(s.ext.voice.shown))
            .font(k.ty.mono)
            .color(k.c.text_weak)
            .mr(16.)
    });
    // Show the newest eleven bars from the shared four-point meter at five-point intervals.
    let sound = meter(s, 42.)
        .scale_xy(1.25, 0.9)
        .opacity(if take.is_live() { 1. } else { 0.65 });
    let field = row()
        .key("voice/status")
        .w_full()
        .h(26.)
        .items_center()
        .gap(9.)
        .child(row().w(55.).center().child(sound))
        .child(
            text(t(status))
                .font(k.ty.body)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help_anchor("chat/composer")
                .help_above()
                .help_when_truncated(t(status)),
        )
        .children(elapsed);
    let discard = Button::new(t("Discard"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .press_on_return(true)
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            cancel(s);
            chat::focus(s, tx);
        })
        .build(k)
        .key("voice/discard")
        .label(t("Discard recording"))
        .min_w(60.)
        .px(6.);
    let mut bar = row()
        .key("voice/recorder")
        .w_full()
        .h(28.)
        .items_center()
        .child(discard)
        .child(agent.ml(8.).min_w(0.).shrink())
        .child(el().grow(1.));
    if take.is_live() {
        let stop = soft_button(t("Stop"))
            .control_size(ControlSize::Regular)
            .press_on_return(true)
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                finish(s, false, tx);
                chat::focus(s, tx);
            })
            .build(k)
            .key("voice/stop")
            .min_w(54.)
            .label(t("Stop recording"))
            .help(t("Stop recording"))
            .help_anchor("chat/composer")
            .help_above()
            .help_keys(Action::find("dictate").into_iter().flat_map(Action::caps));
        bar = bar.child(stop).children(send.filter(|_| !held).map(|send| {
            send.ml(6.)
                .label(t("Send after transcription"))
                .help(t("Send after transcription"))
                .help_anchor("chat/composer")
                .help_above()
        }));
    } else if matches!(take.stage, Stage::Polishing(_)) {
        bar = bar.child(
            soft_button(t("Skip"))
                .control_size(ControlSize::Regular)
                .press_on_return(true)
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    skip(s);
                    chat::focus(s, tx);
                })
                .build(k)
                .key("voice/skip")
                .min_w(54.)
                .help(t("Add the text without AI cleanup"))
                .help_anchor("chat/composer")
                .help_above(),
        );
    }
    Some((field, bar))
}

fn above_draft(key: &'static str, content: El) -> El {
    let k = &*kit();
    let panel = col()
        .key(key)
        .w(240.)
        .fill(k.c.surface_raised)
        .hit()
        .on_background_press(|_: &mut Ink| {})
        .preserve_focus_on_press(true)
        .child(popover::fit_scroll(content.w_full().px(12.).pb(12.)));
    popover::anchored(
        k,
        k.elevate(panel, &k.elevation.floating),
        "chat/composer",
        Placement::Top,
        10.,
    )
}

fn close(key: &str, label: &str, press: fn(&mut Ink, &mut Tx)) -> El {
    mini(key.into(), &icons::CLOSE, label, press)
        .size(26., 28.)
        .mr(-6.)
        .help_above()
}

/// Says what went wrong without shrinking the draft or covering its controls.
pub fn notice(s: &Ink) -> Option<El> {
    let k = &*kit();
    let line = |glyph: &'static rune::Icon, label: &str, detail: &str| {
        row()
            .w_full()
            .min_h(28.)
            .items_center()
            .gap(8.)
            .child(icon(glyph, 14.).color(k.c.icon_base))
            .child(
                text(label)
                    .font(k.ty.ui)
                    .grow(1.)
                    .min_w(0.)
                    .wrap()
                    .help(detail),
            )
    };
    let frame = |content| above_draft("voice/notice", col().pt(7.).child(content));
    if s.ext.voice.unpolished.is_some_and(|id| s.chat.shows(id)) {
        let header = line(&icons::INFO, t("Added without AI cleanup"), "").child(close(
            "voice/dismiss",
            "Dismiss",
            |s, tx| {
                s.ext.voice.unpolished = None;
                chat::focus(s, tx);
            },
        ));
        return Some(frame(header));
    }
    let trouble = match &shown(s)?.stage {
        Stage::Quiet { .. } => {
            return Some(frame(line(&icons::MICROPHONE, t("No speech heard"), "")));
        }
        Stage::Failed(trouble) => trouble,
        _ => return None,
    };
    let action = |label: String, press: fn(&mut Ink, &mut Tx)| {
        row().mt(9.).child(
            soft_button(&label)
                .control_size(ControlSize::Regular)
                .press_on_return(true)
                .on_press(press)
                .build(k)
                .key("voice/action")
                .px(14.),
        )
    };
    let action = match trouble {
        Trouble::Blocked => Some(action(t("Open settings").into(), |s, _| {
            let opened = privacy::open_privacy_settings(privacy::Permission::Microphone);
            if let Err(error) = opened {
                s.fail(t("Settings couldn’t be opened"), error.to_string());
            }
        })),
        Trouble::Lost(seconds) if *seconds > 0 => {
            Some(action(tf("Use {0} recorded", &[&time(*seconds)]), retry))
        }
        Trouble::Engine(ink_voice::Problem::Processor) => None,
        _ => Some(action(t("Try again").into(), retry)),
    };
    let detail = match trouble {
        Trouble::Engine(ink_voice::Problem::Failed(detail)) => detail.as_str(),
        _ => "",
    };
    let header = line(&icons::ALERT, trouble.message(), detail).child(close(
        "voice/dismiss",
        "Dismiss",
        |s, tx| {
            cancel(s);
            chat::focus(s, tx);
        },
    ));
    Some(frame(col().w_full().child(header).children(action)))
}

fn dismiss(s: &mut Ink, tx: &mut Tx) {
    dismiss_setup(s);
    chat::focus(s, tx);
}

/// Getting the speech models, above the composer.
pub fn card(s: &Ink) -> Option<El> {
    let k = &*kit();
    let title = |label: &str| text(t(label)).font(k.ty.body_medium).min_w(0.).wrap();
    let header = |label: &str, close_label: &str| {
        row()
            .w_full()
            .items_center()
            .gap(8.)
            .child(title(label).grow(1.))
            .child(close("voice/setup-close", close_label, dismiss))
    };
    let size = |bytes: u64| (bytes / 1_000_000).to_string();
    let total = || store().map_or(0, |store| store.size());
    let get = |label: &str| {
        Button::new(t(label))
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Regular)
            .press_on_return(true)
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                download(s);
                chat::focus(s, tx);
            })
            .build(k)
            .key("voice/download")
            .min_w(88.)
    };
    Some(match &s.ext.voice.setup {
        Setup::Hidden => return None,
        Setup::Offer => {
            let facts = [
                t("Audio stays on this computer.").to_owned(),
                t("English only.").to_owned(),
                tf("{0} MB from Hugging Face and GitHub.", &[&size(total())]),
            ];
            let facts =
                facts.map(|fact| text(fact).font(k.ty.ui.lh(18.)).color(k.c.text_weak).wrap());
            let license = Button::new(t("Model licence"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .press_on_return(true)
                .trailing(icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.icon_base))
                .on_press(license)
                .build(k)
                .key("voice/license")
                .px(0.)
                .gap(4.);
            let later = Button::new(t("Not now"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .press_on_return(true)
                .on_press(dismiss)
                .build(k)
                .key("voice/later")
                .min_w(70.)
                .px(8.);
            above_draft(
                "voice/offer",
                col()
                    .pt(12.)
                    .child(title("Set up voice input"))
                    .child(col().w_full().mt(12.).children(facts))
                    .child(row().mt(2.).child(license))
                    .child(
                        row()
                            .w_full()
                            .justify_end()
                            .mt(8.)
                            .gap(2.)
                            .flex_wrap()
                            .child(later)
                            .child(get("Download")),
                    ),
            )
        }
        Setup::Loading(transfer) => {
            let done = transfer.done.load(Relaxed);
            let total = total();
            let share = tf("{0} of {1} MB", &[&size(done), &size(total)]);
            above_draft(
                "voice/loading",
                col()
                    .pt(6.)
                    .child(header("Downloading voice input", "Cancel download"))
                    .child(
                        Progress::new(Some(done as f32 / total.max(1) as f32))
                            .height(4.)
                            .color(k.c.bg_accent)
                            .track_color(k.c.layer_03)
                            .value_text(&share)
                            .build(k)
                            .mt(8.)
                            .label(t("Downloading voice input")),
                    )
                    .child(
                        text(share)
                            .font(k.ty.mono)
                            .color(k.c.text_weak)
                            .mt(10.)
                            .mb(2.),
                    ),
            )
        }
        Setup::Failed(error) => above_draft(
            "voice/failed",
            col()
                .pt(6.)
                .gap(8.)
                .child(header("Voice input couldn’t be set up", "Dismiss"))
                .child(text(t(error)).font(k.ty.ui).color(k.c.text_weak).wrap())
                .child(row().w_full().justify_end().child(get("Try again"))),
        ),
        Setup::Ready => above_draft(
            "voice/ready",
            col()
                .pt(6.)
                .child(header("Voice input is ready", "Dismiss"))
                .child(small(shortcut_label(Action::binding("dictate")))),
        ),
    })
}

fn license(s: &mut Ink, tx: &mut Tx) {
    const PAGE: &str =
        "https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/";
    if let Err(error) = tx.open_url(PAGE) {
        s.fail(t("The page couldn’t be opened"), error.to_string());
    }
}

/// Shows a recording whose draft is out of sight, with a way to stop it or to get back. `narrow` is
/// for the title bar.
pub fn indicator(s: &Ink, narrow: bool) -> Option<El> {
    let k = &*kit();
    let take = s.ext.voice.take.as_ref()?;
    let covered = s.at_home
        || s.confirm.is_some()
        || onboarding::is_open(s)
        || settings::is_open(s)
        || !chat::composer_shown(s);
    if (!covered && shown(s).is_some()) || matches!(take.stage, Stage::Quiet { .. }) {
        return None;
    }
    let here = take.tab == s.tab_id && !s.at_home;
    let name = tabs::title(s, take.tab);
    let label = match &take.stage {
        Stage::Failed(trouble) => trouble.message().to_owned(),
        _ if take.is_live() && here => t("Recording").to_owned(),
        _ if take.is_live() => tf("Recording in {0}", &[name]),
        Stage::Polishing(_) if here => t("Cleaning up…").to_owned(),
        Stage::Polishing(_) => tf("Cleaning up for {0}", &[name]),
        _ if here => t("Transcribing…").to_owned(),
        _ => tf("Transcribing for {0}", &[name]),
    };
    let height = if narrow { 34. } else { 44. };
    let pill = surface(
        row()
            .key("voice/indicator")
            .h(height)
            .pl(16.)
            .pr(if narrow { 3. } else { 8. })
            .gap(8.)
            .shrink_by(0.)
            .items_center(),
    );
    // A small title bar needs its room for the open designs.
    let small_bar = narrow && s.view.size[0] < 1080.;
    let pill = if small_bar {
        pill.help(&label).label(&label)
    } else {
        pill
    };
    let words = (!small_bar).then(|| {
        text(&label)
            .font(k.ty.ui_medium)
            .max_w(if narrow { 120. } else { 240. })
            .truncate()
            .help_when_truncated(&label)
    });
    let sound = || (!narrow).then(|| meter(s, 70.));
    Some(if matches!(take.stage, Stage::Failed(_)) {
        let tab = take.tab;
        pill.child(icon(&icons::MICROPHONE_OFF, 16.).color(k.c.danger.fg))
            .children(words)
            .child(
                Button::new(t("Show"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut Ink, tx: &mut Tx| {
                        settings::close(s);
                        tabs::activate(s, tab);
                        chat::open(s, tx);
                    })
                    .build(k)
                    .key("voice/show"),
            )
    } else if take.is_live() {
        pill.children(sound())
            .children(words)
            .child(small(time(s.ext.voice.shown)))
            .child(stop("voice/indicator-stop", |s, tx| finish(s, false, tx)))
    } else {
        pill.children(sound())
            .children(words)
            .child(Spinner::new().size(14.).build(k).mr(8.))
    })
}
