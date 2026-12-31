//! The voice input settings and the dictionary.

use crate::wet::Pours;
use crate::widgets::Button;
use ink_voice::words::{LONGEST, MOST, MOST_HEARD, Word};
use rune::{AudioInputDevice, El, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog, Progress, Select, SelectAppearance, SelectOption};

use super::{
    Action, change,
    preferences::{
        choice, field, heading, heading_with_action, setting, setting_with_detail, switch, toggle,
    },
    prefs,
    prefs::{Microphone, Shortcut},
    shortcut_label, t, tf,
};
use crate::{
    icons,
    state::Ink,
    theme::{kit, menu_kit},
    voice,
    widgets::mini,
};

const WORD: &str = "voice/word";
const ACTION_WIDTH: f32 = 142.;
/// The choice that follows what the system uses.
const DEFAULT: &str = "";

#[derive(Default)]
pub(super) struct Editor {
    form: Option<Form>,
    picker: rune_kit::SelectState,
    microphones: Vec<AudioInputDevice>,
    deleting: bool,
}

/// One dictionary entry while it is edited.
struct Form {
    at: Option<usize>,
    word: TextEdit,
    heard: TextEdit,
}

impl Form {
    fn read(&self) -> Word {
        let heard = self.heard.text.split(',').map(str::trim);
        Word {
            word: self.word.text.trim().to_owned(),
            heard: heard
                .filter(|text| !text.is_empty())
                .map(Into::into)
                .collect(),
        }
    }

    fn error(&self) -> Option<&'static str> {
        let entry = self.read();
        let long = |text: &str| text.chars().count() > LONGEST;
        if long(&entry.word) || entry.heard.iter().any(|text| long(text)) {
            return Some("Use up to 50 characters for each.");
        }
        if entry.heard.len() > MOST_HEARD {
            return Some("Use up to 8 spellings.");
        }
        let words = &prefs().dictionary;
        let mut others = words.iter().enumerate();
        let same = |word: &Word| word.word.to_lowercase() == entry.word.to_lowercase();
        others
            .any(|(at, word)| Some(at) != self.at && same(word))
            .then_some("This word is already in the dictionary.")
    }

    fn is_ready(&self) -> bool {
        !self.word.text.trim().is_empty() && self.error().is_none()
    }
}

fn open_form(s: &mut Ink) -> &mut Form {
    s.ext.settings.voice.form.as_mut().unwrap()
}

pub(super) fn opened(s: &mut Ink) {
    s.ext.settings.voice = Editor::default();
    s.link
        .run(rune::list_audio_input_devices, |s, microphones, _| {
            s.ext.settings.voice.microphones = microphones;
        });
}

fn edit(s: &mut Ink, at: Option<usize>, tx: &mut Tx) {
    let entry = at.and_then(|at| prefs().dictionary.get(at).cloned());
    let entry = entry.unwrap_or_default();
    let page = &mut s.ext.settings.voice;
    page.deleting = false;
    page.form = Some(Form {
        at,
        word: TextEdit::new(&entry.word),
        heard: TextEdit::new(&entry.heard.join(", ")),
    });
    tx.focus(WORD, false);
}

pub(super) fn back(s: &mut Ink) -> bool {
    let page = &mut s.ext.settings.voice;
    page.form.take().is_some() || std::mem::take(&mut page.deleting)
}

fn save(s: &mut Ink, _: &mut Tx) {
    let page = &mut s.ext.settings.voice;
    let Some(form) = page.form.take_if(|form| form.is_ready()) else {
        return;
    };
    let entry = form.read();
    change(
        |prefs| match form.at.and_then(|at| prefs.dictionary.get_mut(at)) {
            Some(slot) => *slot = entry,
            None => prefs.dictionary.push(entry),
        },
    );
}

fn microphone(s: &Ink, saved: Option<&Microphone>, popups: &mut Vec<El>) -> El {
    let page = &s.ext.settings.voice;
    let mut options = vec![SelectOption::new(DEFAULT, t("System default"))];
    let found = page.microphones.iter();
    options.extend(found.map(|found| SelectOption::new(found.id(), found.name())));
    let gone = saved.filter(|saved| !page.microphones.iter().any(|found| found.id() == saved.id));
    options.extend(gone.map(|gone| SelectOption::new(&gone.id, &gone.name)));
    let picker = Select::options("voice/microphone", options)
        .label(t("Microphone"))
        .appearance(SelectAppearance::Field)
        .width(176.)
        .menu_min_width(230.)
        .press_on_return(true)
        .current(Some(saved.map_or(DEFAULT, |saved| &saved.id)))
        .open_state(&page.picker, |s: &mut Ink| &mut s.ext.settings.voice.picker)
        .on_choose(|s: &mut Ink, id, _| {
            let mut microphones = s.ext.settings.voice.microphones.iter();
            let chosen = microphones.find(|found| found.id() == id);
            let chosen = chosen.map(|found| Microphone {
                id: found.id().to_owned(),
                name: found.name().to_owned(),
            });
            if chosen.is_some() || id == DEFAULT {
                change(|p| p.microphone = chosen);
            }
        })
        .pour(&menu_kit(), popups);
    let missing = gone.is_some() && !page.microphones.is_empty();
    let detail = if missing {
        "It isn’t connected, so Ink uses the system default."
    } else {
        "Choose the input for dictation."
    };
    setting("Microphone", detail, picker)
}

fn button(key: String, label: &str, look: ButtonVariant, press: fn(&mut Ink, &mut Tx)) -> El {
    Button::new(t(label))
        .variant(look)
        .on_press(press)
        .build(&crate::theme::action_kit(look))
        .key(key)
}

fn dictionary(words: &[Word]) -> El {
    let k = &*kit();
    let add = (words.len() < MOST).then(|| {
        button(
            "voice/add".into(),
            "Add word",
            ButtonVariant::Neutral,
            |s, tx| edit(s, None, tx),
        )
        .w(128.)
    });
    let mut body = col()
        .w_full()
        .child(heading_with_action("Dictionary", add).pt(32.));
    if words.is_empty() {
        let hint = "Add names that dictation gets wrong, such as a brand or a component.";
        return body.child(
            text(t(hint))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .mt(12.),
        );
    }
    for (at, entry) in words.iter().enumerate() {
        let heard = (!entry.heard.is_empty()).then(|| {
            text(tf("Heard as {0}", &[&entry.heard.join(", ")]))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
        });
        body = body.child(
            row()
                .key(format!("voice/entry/{at}"))
                .w_full()
                .min_h(56.)
                .py(6.)
                .gap(12.)
                .items_center()
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(4.)
                        .child(
                            text(&entry.word)
                                .font(k.ty.ui_medium)
                                .color(k.c.text_base)
                                .wrap(),
                        )
                        .children(heard),
                )
                .child(mini(
                    format!("voice/edit/{at}"),
                    &icons::RENAME,
                    "Edit word",
                    move |s, tx| edit(s, Some(at), tx),
                ))
                .child(mini(
                    format!("voice/remove/{at}"),
                    &icons::TRASH,
                    "Remove word",
                    move |_, _| {
                        change(|p| {
                            if at < p.dictionary.len() {
                                p.dictionary.remove(at);
                            }
                        });
                    },
                )),
        );
    }
    body
}

fn model(s: &Ink) -> El {
    let k = &*kit();
    let megabytes = |bytes: u64| (bytes / 1_000_000).to_string();
    let name = "Parakeet, English";
    match voice::model(s) {
        voice::Status::Loading { done, total } => {
            let share = tf("{0} of {1} MB", &[&megabytes(done), &megabytes(total)]);
            col()
                .w_full()
                .gap(6.)
                .child(setting_with_detail(
                    name,
                    &share,
                    button(
                        "voice/stop-download".into(),
                        "Cancel",
                        ButtonVariant::Neutral,
                        |s, _| voice::dismiss_setup(s),
                    )
                    .w(ACTION_WIDTH),
                ))
                .child(
                    Progress::new(Some(done as f32 / total.max(1) as f32))
                        .value_text(share)
                        .build(k)
                        .label(t("Downloading voice input")),
                )
        }
        voice::Status::Failed(error) => setting_with_detail(
            name,
            t(&error),
            button(
                "voice/get".into(),
                "Try again",
                ButtonVariant::Neutral,
                |s, _| voice::download(s),
            )
            .w(ACTION_WIDTH),
        ),
        voice::Status::Missing { total } => setting_with_detail(
            name,
            &tf("{0} MB from Hugging Face and GitHub.", &[&megabytes(total)]),
            button(
                "voice/get".into(),
                "Download",
                ButtonVariant::Neutral,
                |s, _| voice::download(s),
            )
            .w(ACTION_WIDTH),
        ),
        voice::Status::Here { bytes } => {
            let deleting = s.ext.settings.voice.deleting;
            let detail = if deleting {
                t("This removes the model from this computer. You can download it again later.")
                    .to_owned()
            } else {
                tf("{0} MB on this computer", &[&megabytes(bytes)])
            };
            let keep = deleting.then(|| {
                button(
                    "voice/keep".into(),
                    "Cancel",
                    ButtonVariant::Ghost,
                    |s, _| s.ext.settings.voice.deleting = false,
                )
            });
            let look = match deleting {
                true => ButtonVariant::Danger,
                false => ButtonVariant::Neutral,
            };
            let label = if deleting {
                "Delete model"
            } else {
                "Delete…"
            };
            let delete = button("voice/delete".into(), label, look, |s, _| {
                let page = &mut s.ext.settings.voice;
                page.deleting = !page.deleting;
                if !page.deleting {
                    voice::delete_model(s);
                }
            })
            .w(ACTION_WIDTH);
            let controls = row().gap(8.).children(keep).child(delete);
            setting_with_detail(name, &detail, controls)
        }
    }
}

pub(super) fn rows(s: &Ink, popups: &mut Vec<El>) -> Vec<El> {
    let p = prefs();
    let mut rows = vec![toggle(
        "Voice input",
        "Show the microphone in chat.",
        p.voice,
        |s, on| {
            change(|p| p.voice = on);
            if !on {
                voice::turn_off(s);
            }
        },
        None,
    )];
    let wet = crate::theme::ink().wet.is_some();
    if wet {
        rows.insert(0, super::show::voice(s, super::window::content_width(s)));
    }
    if p.voice {
        let hint = match p.shortcut {
            Shortcut::Auto => "Tap to start and stop, or hold to talk.",
            Shortcut::Hold => "Hold to talk. Letting go stops.",
            Shortcut::Toggle => "Press to start and press again to stop.",
        };
        let cleanup = if voice::can_clean() {
            "Remove filler words and false starts on this computer."
        } else {
            "Removes only ums for now. Ink gets the rest the next time you dictate."
        };
        let mode = choice(
            &shortcut_label(Action::binding("dictate")),
            hint,
            &[
                (Shortcut::Auto, "Auto"),
                (Shortcut::Hold, "Hold"),
                (Shortcut::Toggle, "Toggle"),
            ],
            |p| p.shortcut,
            |p, shortcut| p.shortcut = shortcut,
        );
        let input = microphone(s, p.microphone.as_ref(), popups).mt(6.);
        if wet {
            rows.insert(1, mode.min_h(32.).py(0.).mt(11.).mb(26.));
            rows.push(input);
        } else {
            rows.extend([input, mode.mt(6.)]);
        }
        rows.extend([
            heading("Cleanup").pt(32.),
            switch(
                "Smart cleanup",
                cleanup,
                |p| p.cleanup,
                |p, on| p.cleanup = on,
            ),
            switch(
                "AI cleanup",
                "Your chat provider receives the transcript and surrounding message to tidy the text. The recording stays on this computer.",
                |p| p.ai_cleanup,
                |p, on| p.ai_cleanup = on,
            ),
            dictionary(&p.dictionary),
        ]);
    }
    rows.push(heading("Speech model").pt(if p.voice { 60. } else { 32. }));
    rows.push(model(s));
    rows
}

fn editor(form: &Form) -> El {
    let k = &*kit();
    let small = |label: &str| text(t(label)).font(k.ty.ui).wrap();
    col()
        .w_full()
        .gap(12.)
        .px(24.)
        .child(
            field(
                &form.word,
                WORD,
                "Word",
                "Forma",
                |s| &mut open_form(s).word,
                save,
            )
            .mb(16.),
        )
        .child(
            field(
                &form.heard,
                "voice/heard",
                "Heard as (optional)",
                "former, four ma",
                |s| &mut open_form(s).heard,
                save,
            )
            .child(
                small("Separate alternate spellings with commas.")
                    .color(k.c.text_muted)
                    .mt(6.),
            ),
        )
        .children(
            form.error()
                .map(|error| small(error).color(k.c.text_base).role("alert")),
        )
}

/// The form for one word over the current dictionary.
pub(super) fn form_dialog(s: &Ink, layer: &mut Vec<El>) -> bool {
    let k = &*kit();
    let Some(form) = &s.ext.settings.voice.form else {
        return false;
    };
    let title = match form.at {
        Some(_) => "Edit word",
        None => "Add word",
    };
    let footer = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(el().grow(1.))
        .child(
            Button::new(t("Cancel"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Ink| s.ext.settings.voice.form = None)
                .build(k)
                .key("voice/cancel-word"),
        )
        .child(
            Button::new(t("Save"))
                .variant(ButtonVariant::Contrast)
                .disabled(!form.is_ready())
                .on_press(save)
                .build(k)
                .w(100.)
                .key("voice/save-word"),
        );
    Dialog::new("voice-word", t(title))
        .width(486.)
        .height(330.)
        .body_scrollable(true)
        .focus_return(
            form.at
                .map_or_else(|| "voice/add".into(), |at| format!("voice/edit/{at}")),
        )
        .child(editor(form))
        .footer(footer)
        .on_close(|s: &mut Ink| s.ext.settings.voice.form = None)
        .open(true)
        .build(k, layer);
    true
}
