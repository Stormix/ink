use std::{sync::atomic::Ordering::Relaxed, time::Duration};

use rune::{El, Tx, col, el, icon, privacy, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Progress, Spinner};

use super::{
    Setup, Stage, Trouble, cancel, dismiss_setup, download, finish, mic::METER, prepare, retry,
    shown, skip, store, toggle,
};
use crate::{
    chat, icons, onboarding,
    settings::{self, Action, prefs, shortcut_label, t, tf},
    state::Ink,
    tabs,
    theme::kit,
    widgets::{dot, mini, surface},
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
            .radius(15.)
            .fill(k.c.danger.fg)
            .role("button")
            .label(t("Stop recording"))
            .help(t("Stop recording"))
            .help_keys(Action::find("dictate").into_iter().flat_map(Action::caps)),
    )
    .keyboard_focus_only()
    .on_press(press)
    .child(dot(k.c.bg_base, 9.).radius(2.))
}

fn busy(label: &str) -> El {
    let k = &*kit();
    row()
        .items_center()
        .gap(6.)
        .child(Spinner::new().size(14.).build(k))
        .child(small(t(label)))
}

pub fn button(s: &Ink) -> Option<El> {
    if !prefs().voice {
        return None;
    }
    let k = &*kit();
    if matches!(s.ext.voice.setup, Setup::Loading(_)) {
        let spinner = Spinner::new().size(14.).build(k);
        let busy = row().size(28., 28.).center();
        return Some(busy.help(t("Downloading voice input")).child(spinner));
    }
    let button = IconButton::new(&icons::MICROPHONE)
        .variant(IconButtonVariant::Ghost)
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            toggle(s, tx);
            // Without the keyboard a message box in a short panel leaves room for the offer.
            if !super::is_offering(s) {
                chat::focus(s, tx);
            }
        })
        .build(k)
        .key("chat/dictate")
        .label(t("Dictate"))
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

/// Takes the place of the composer's controls while its draft waits for dictation.
pub fn recorder(s: &Ink, send: Option<El>) -> Option<El> {
    let take = shown(s).filter(|take| take.is_busy())?;
    let mut bar = row()
        .key("voice/recorder")
        .w_full()
        .h(chat::CONTROLS)
        .items_center()
        .gap(8.)
        .child(mini(
            "voice/discard".into(),
            &icons::CLOSE,
            "Discard recording",
            |s, tx| {
                cancel(s);
                chat::focus(s, tx);
            },
        ));
    let held = s.ext.voice.hold.as_ref().is_some_and(|hold| hold.long);
    bar = match &take.stage {
        Stage::Opening => bar
            .child(meter(s, 150.))
            .child(el().grow(1.))
            .child(small(t("Starting…"))),
        Stage::Recording { .. } => {
            let state = if held {
                small(t("Release to stop"))
            } else {
                small(time(s.ext.voice.shown))
            };
            bar.child(meter(s, 150.)).child(el().grow(1.)).child(state)
        }
        stage => {
            let label = match stage {
                Stage::Polishing(_) => "Cleaning up…",
                _ if take.send => "Sending when ready…",
                _ => "Transcribing…",
            };
            bar.child(meter(s, 150.).opacity(0.4))
                .child(el().grow(1.))
                .child(busy(label))
        }
    };
    if take.is_live() {
        bar = bar
            .child(stop("voice/stop", |s, tx| {
                finish(s, false, tx);
                chat::focus(s, tx);
            }))
            .children(send.filter(|_| !held));
    }
    if matches!(take.stage, Stage::Polishing(_)) {
        bar = bar.child(
            Button::new(t("Skip"))
                .variant(ButtonVariant::Neutral)
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    skip(s);
                    chat::focus(s, tx);
                })
                .build(&kit())
                .h(28.)
                .key("voice/skip")
                .help(t("Add the text without AI cleanup")),
        );
    }
    Some(bar)
}

/// Says what went wrong, above the composer's controls.
pub fn notice(s: &Ink) -> Option<El> {
    let k = &*kit();
    let line = row()
        .key("voice/notice")
        .w_full()
        .min_h(30.)
        .items_center()
        .gap(8.);
    let words = |label: &str| {
        text(label.to_owned())
            .font(k.ty.ui)
            .grow(1.)
            .min_w(0.)
            .wrap()
    };
    if s.ext.voice.unpolished.is_some_and(|id| s.chat.shows(id)) {
        return Some(
            line.child(icon(&icons::INFO, 16.).color(k.c.icon_muted))
                .child(words(t("Added without AI cleanup")))
                .child(mini(
                    "voice/dismiss".into(),
                    &icons::CLOSE,
                    "Dismiss",
                    |s, _| s.ext.voice.unpolished = None,
                )),
        );
    }
    let trouble = match &shown(s)?.stage {
        Stage::Quiet { .. } => {
            return Some(
                line.child(icon(&icons::MICROPHONE, 16.).color(k.c.icon_muted))
                    .child(words(t("No speech heard"))),
            );
        }
        Stage::Failed(trouble) => trouble,
        _ => return None,
    };
    let action = |label: String, press: fn(&mut Ink, &mut Tx)| {
        Button::new(label)
            .variant(ButtonVariant::Neutral)
            .on_press(press)
            .build(k)
            .h(28.)
            .key("voice/action")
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
    Some(
        line.child(icon(&icons::MICROPHONE_OFF, 16.).color(k.c.danger.fg))
            .child(words(trouble.message()).help(detail))
            .children(action)
            .child(mini(
                "voice/dismiss".into(),
                &icons::CLOSE,
                "Dismiss",
                |s, _| cancel(s),
            )),
    )
}

/// Getting the speech models, above the composer.
pub fn card(s: &Ink) -> Option<El> {
    let k = &*kit();
    let frame = |key: &'static str| {
        col()
            .key(key)
            .mx(11.)
            .mb(8.)
            .px(14.)
            .py(14.)
            .gap(10.)
            .radius(k.radius.lg)
            .fill(k.c.layer_01)
            .border(1., k.c.border_base)
    };
    let title = |label: &str| text(t(label)).font(k.ty.ui_medium).min_w(0.).wrap();
    let close = |label: &str| {
        mini("voice/setup-close".into(), &icons::CLOSE, label, |s, _| {
            dismiss_setup(s)
        })
    };
    let size = |bytes: u64| (bytes / 1_000_000).to_string();
    let total = store().map_or(0, |store| store.size());
    let button = |key: &'static str, label: &str, main: bool, press: fn(&mut Ink, &mut Tx)| {
        Button::new(t(label))
            .variant(if main {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Neutral
            })
            .on_press(press)
            .build(k)
            .key(key)
    };
    Some(match &s.ext.voice.setup {
        Setup::Hidden => return None,
        Setup::Offer => {
            let facts = [
                t("Your voice stays on this computer.").to_owned(),
                t("It understands English only.").to_owned(),
                tf("{0} MB from Hugging Face and GitHub.", &[&size(total)]),
            ];
            let facts = facts.map(|fact| text(fact).font(k.ty.ui).color(k.c.text_muted).wrap());
            frame("voice/offer")
                .child(title("Set up voice input"))
                .child(col().w_full().gap(4.).children(facts))
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap(8.)
                        .child(
                            Button::new(t("Model license"))
                                .variant(ButtonVariant::GhostMuted)
                                .on_press(license)
                                .build(k)
                                .key("voice/license")
                                .px(0.),
                        )
                        .child(
                            row()
                                .grow(1.)
                                .justify_end()
                                .gap(8.)
                                .child(button("voice/later", "Not now", false, |s, _| {
                                    dismiss_setup(s)
                                }))
                                .child(button("voice/download", "Download", true, |s, _| {
                                    download(s)
                                })),
                        ),
                )
        }
        Setup::Loading(transfer) => {
            let done = transfer.done.load(Relaxed);
            let share = tf("{0} of {1} MB", &[&size(done), &size(total)]);
            frame("voice/loading")
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.)
                        .child(title("Downloading voice input").grow(1.))
                        .child(small(&share))
                        .child(close("Cancel download")),
                )
                .child(
                    Progress::new(Some(done as f32 / total.max(1) as f32))
                        .value_text(share)
                        .build(k)
                        .label(t("Downloading voice input")),
                )
        }
        Setup::Failed(error) => frame("voice/failed")
            .child(
                row()
                    .w_full()
                    .items_center()
                    .child(title("Voice input couldn’t be set up").grow(1.))
                    .child(close("Dismiss")),
            )
            .child(
                text(t(error).to_owned())
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap(),
            )
            .child(row().w_full().child(el().grow(1.)).child(button(
                "voice/download",
                "Try again",
                true,
                |s, _| download(s),
            ))),
        Setup::Ready => frame("voice/ready").child(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .child(icon(&icons::CHECK, 16.).color(k.c.text_accent))
                .child(title("Voice input is ready").grow(1.))
                .child(small(shortcut_label(Action::binding("dictate"))))
                .child(close("Dismiss")),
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
            .pl(14.)
            .pr(if narrow { 3. } else { 8. })
            .gap(10.)
            .shrink_by(0.)
            .items_center(),
    )
    .radius(height / 2.);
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
                    .h(28.)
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
