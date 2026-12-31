//! Record keys before the settings window or an editor command can consume them.

use std::sync::Arc;

use crate::widgets::Button;
use rune::{El, Key, KeyEvent, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize, Dialog};

use super::{
    PRESETS,
    actions::{self, Action, GESTURES, MAC, shortcut_label},
    prefs, t, tf,
};
use crate::{
    settings::change,
    state::Ink,
    theme::{ink, kit},
};

pub(in crate::settings) enum Editor {
    Record {
        action: &'static Action,
        keys: String,
        error: Option<String>,
        swap: Option<&'static Action>,
        back_to: String,
    },
    Reset,
}

pub(super) fn trigger(action: &Action) -> String {
    format!("shortcuts/edit/{}", action.id)
}

const RECORDER: &str = "shortcut/recorder";

pub(super) fn open(s: &mut Ink, action: &'static Action, tx: &mut Tx) {
    open_from(s, action, trigger(action), tx);
}

pub(super) fn open_from(s: &mut Ink, action: &'static Action, back_to: String, tx: &mut Tx) {
    s.ext.settings.shortcut_dialog = Some(Editor::Record {
        action,
        keys: String::new(),
        error: None,
        swap: None,
        back_to,
    });
    tx.focus(RECORDER, false);
}

fn close(s: &mut Ink) {
    s.ext.settings.shortcut_dialog = None;
}

fn record(e: &KeyEvent, tx: &Tx) -> Option<String> {
    let mods = e.mods;
    if !MAC && mods.logo || tx.key_modifier_state().alt_graph() {
        return None;
    }
    let mut keys = super::keyboard::chord(mods, "");
    let character = match &e.key {
        Key::Text(s) if s.chars().count() == 1 => s.chars().next()?,
        Key::Command(c) => *c,
        Key::Function(n) if *n != 6 && !(*n == 4 && mods.alt) => {
            keys.push_str(&format!("F{n}"));
            return Some(keys);
        }
        _ => return None,
    };
    let c = tx.key_base().unwrap_or(character).to_ascii_uppercase();
    if c.is_control()
        || c.is_whitespace()
        || c == '~'
        || (!mods.cmd
            && !mods.ctrl
            && !mods.alt
            && (c == 'Z' || character == '?' || c == '/' && mods.shift))
        || (MAC
            && mods.cmd
            && !mods.alt
            && !mods.shift
            && (c.is_ascii_digit() && c != '0' || matches!(c, 'Q' | 'H' | 'M')))
    {
        return None;
    }
    if c == '+' {
        keys.push_str("Plus");
    } else {
        keys.push(c);
    }
    actions::parse(&keys)?.matches_tx(e, tx).then_some(keys)
}

fn conflict(action: &Action, keys: &str, tx: &Tx, event: Option<&KeyEvent>) -> Option<String> {
    let p = prefs();
    for key in keys.split_whitespace() {
        let chord = actions::parse(key)?;
        let matches = |keys: &str| {
            keys.split_whitespace().any(|k| {
                actions::parse(k.trim_start_matches('~')).is_some_and(|other| {
                    chord.same_keys(&other, tx.key_platform())
                        || event.is_some_and(|e| other.matches_tx(e, tx))
                })
            })
        };
        let owner = actions::all()
            .filter(|a| a.id != action.id)
            // Presets deliberately share some keys across different selection contexts.
            .filter(|a| event.is_some() || a.custom(&p).is_some())
            .find(|a| matches(a.bindings(&p)))
            .map(|a| a.title)
            .or_else(|| {
                event?;
                GESTURES
                    .iter()
                    .find(|(_, _, keys)| matches(keys))
                    .map(|(_, title, _)| *title)
            });
        if let Some(title) = owner {
            return Some(tf(
                "{0} is already assigned to {1}. Try another shortcut.",
                &[&shortcut_label(key), t(title)],
            ));
        }
    }
    None
}

// A preset can share a chord across contexts. Swapping is only safe with two exclusive bindings.
fn exchange(action: &Action, next: &str, tx: &Tx, event: &KeyEvent) -> Option<&'static Action> {
    let p = prefs();
    let current = action.bindings(&p);
    if current.split_whitespace().count() != 1 {
        return None;
    }
    let old = actions::parse(current)?;
    let new = actions::parse(next)?;
    let mut other = None;
    for candidate in actions::all() {
        if candidate.id == action.id {
            continue;
        }
        let keys = candidate.bindings(&p);
        for key in keys.split_whitespace() {
            let Some(chord) = actions::parse(key.trim_start_matches('~')) else {
                continue;
            };
            if chord.same_keys(&old, tx.key_platform()) {
                return None;
            }
            if chord.same_keys(&new, tx.key_platform()) || chord.matches_tx(event, tx) {
                if keys != key || !candidate.editable() || other.is_some() {
                    return None;
                }
                other = Some(candidate);
            }
        }
    }
    for (_, _, keys) in GESTURES {
        for key in keys.split_whitespace() {
            if let Some(chord) = actions::parse(key.trim_start_matches('~'))
                && (chord.same_keys(&old, tx.key_platform())
                    || chord.same_keys(&new, tx.key_platform())
                    || chord.matches_tx(event, tx))
            {
                return None;
            }
        }
    }
    other
}

pub(crate) fn capture(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(editor) = &mut s.ext.settings.shortcut_dialog else {
        return false;
    };
    if e.key == Key::Escape || (e.key == Key::Enter && tx.focused() == Some("close")) {
        close(s);
        return true;
    }
    match e.key {
        Key::Tab => return false,
        Key::Text(ref text) if text == " " => return false,
        Key::Modifier { .. } => return true,
        _ => {}
    }
    let Editor::Record {
        action,
        keys,
        error,
        swap,
        ..
    } = editor
    else {
        return e.key != Key::Enter;
    };
    if e.key == Key::Enter {
        if tx.focused().is_some_and(|id| id != RECORDER) {
            return false;
        }
        save(s);
        return true;
    }
    tx.focus(RECORDER, false);
    *swap = None;
    if let Some(next) = record(e, tx) {
        *error = conflict(action, &next, tx, Some(e));
        if error.is_some() && ink().wet.is_some() {
            *swap = exchange(action, &next, tx, e);
            if swap.is_some() {
                *error = None;
            }
        }
        *keys = next;
    } else {
        keys.clear();
        *error = Some(t("This key is reserved. Try a letter, number or function key.").to_owned());
    }
    true
}

fn assign(p: &mut super::Prefs, action: &Action, replacement: Option<String>) {
    let preset = p.keymap.name();
    let all = Arc::make_mut(&mut p.overrides);
    if let Some(value) = replacement.filter(|v| v != action.preset_keys(p.keymap)) {
        all.entry(preset.into())
            .or_default()
            .insert(action.id.into(), value);
    } else if let Some(overrides) = all.get_mut(preset) {
        overrides.remove(action.id);
        if overrides.is_empty() {
            all.remove(preset);
        }
    }
}

fn apply(s: &mut Ink, replacement: Option<String>) {
    let Some(Editor::Record { action, swap, .. }) = s.ext.settings.shortcut_dialog.take() else {
        return;
    };
    change(|p| {
        if let Some(other) = swap
            && replacement.as_ref().is_some_and(|keys| !keys.is_empty())
        {
            let previous = action.bindings(p).to_owned();
            assign(p, other, Some(previous));
        }
        assign(p, action, replacement);
    });
}

fn save(s: &mut Ink) {
    if let Some(Editor::Record {
        keys, error: None, ..
    }) = &s.ext.settings.shortcut_dialog
        && !keys.is_empty()
    {
        let keys = keys.clone();
        apply(s, Some(keys));
    }
}

fn reset(s: &mut Ink, tx: &mut Tx) {
    let Some(Editor::Record {
        action,
        error,
        keys,
        swap,
        ..
    }) = &mut s.ext.settings.shortcut_dialog
    else {
        return;
    };
    *swap = None;
    *error = conflict(action, action.preset_keys(prefs().keymap), tx, None);
    if error.is_some() {
        keys.clear();
    } else {
        apply(s, None);
    }
}

pub(in crate::settings) fn reset_button() -> Option<El> {
    let p = prefs();
    p.overrides.contains_key(p.keymap.name()).then(|| {
        Button::new(t("Reset shortcuts"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut Ink| s.ext.settings.shortcut_dialog = Some(Editor::Reset))
            .build(&kit())
            .press_on_return()
            .key("shortcuts/reset-all")
    })
}

fn button(label: &str, key: &str, disabled: bool, press: fn(&mut Ink, &mut Tx)) -> El {
    let primary = key == "shortcut/save";
    let button = Button::new(t(label))
        .variant(if primary {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Ghost
        })
        .control_size(ControlSize::Large)
        .disabled(disabled)
        .on_press(press)
        .build(&kit())
        .press_on_return()
        .key(key.to_owned());
    if primary { button.w(100.) } else { button }
}

pub(in crate::settings) fn dialog(s: &Ink, layer: &mut Vec<El>) {
    let Some(editor) = &s.ext.settings.shortcut_dialog else {
        return;
    };
    let p = prefs();
    let k = &*kit();
    let cancel = button("Cancel", "shortcut/cancel", false, |s, _| close(s));
    let footer = row().w_full().items_center().gap(8.);
    let dialog = match editor {
        Editor::Reset => {
            let name = PRESETS
                .iter()
                .find(|(preset, _)| *preset == p.keymap)
                .unwrap()
                .1;
            let body = tf(
                "This removes your changes to the {0} preset. Other presets keep their shortcuts.",
                &[name],
            );
            let confirm = button("Reset", "shortcut/save", false, |s, _| {
                change(|p| {
                    Arc::make_mut(&mut p.overrides).remove(p.keymap.name());
                });
                close(s);
            });
            Dialog::new("shortcut/reset-dialog", tf("Reset {0} shortcuts?", &[name]))
                .focus_return("shortcuts/reset-all")
                .height(180.)
                .child(text(body).font(k.ty.ui).wrap().pt(8.))
                .footer(footer.child(el().grow(1.)).child(cancel).child(confirm))
        }
        Editor::Record {
            action,
            keys,
            error,
            swap,
            back_to,
        } => {
            let current = action.bindings(&p);
            let detail = if current.is_empty() {
                t("No shortcut assigned").to_owned()
            } else {
                let labels = current
                    .split_whitespace()
                    .map(shortcut_label)
                    .collect::<Vec<_>>()
                    .join(", ");
                tf("Current shortcut    {0}", &[&labels])
            };
            let prompt = if keys.is_empty() {
                t("Press a shortcut").to_owned()
            } else {
                shortcut_label(keys)
            };
            let exchange = swap.map(|other| {
                tf(
                    "{0} will move to {1}. Press Enter to swap or Escape to cancel.",
                    &[t(other.title), &shortcut_label(current)],
                )
            });
            let message = error
                .as_deref()
                .or(exchange.as_deref())
                .unwrap_or_else(|| t("Press Enter to save or Escape to cancel."));
            let body = col()
                .w_full()
                .pt(6.)
                .gap(12.)
                .child(text(detail).font(k.ty.ui).color(k.c.text_muted).wrap())
                .child(
                    row()
                        .key(RECORDER)
                        .focusable(true)
                        .focus_ring(1., 1., k.c.border_focus)
                        .role("group")
                        .label(&prompt)
                        .description(message)
                        .w_full()
                        .h(48.)
                        .center()
                        .fill(ink().field)
                        .child(text(prompt).font(if keys.is_empty() {
                            k.ty.ui_medium
                        } else {
                            k.ty.mono
                        })),
                )
                .child(
                    text(message)
                        .role(if error.is_some() { "alert" } else { "status" })
                        .font(k.ty.ui)
                        .color(if error.is_some() {
                            k.c.text_base
                        } else {
                            k.c.text_muted
                        })
                        .wrap(),
                );
            let footer = footer
                .child(button(
                    "Clear",
                    "shortcut/clear",
                    current.is_empty(),
                    |s, _| apply(s, Some(String::new())),
                ))
                .child(button(
                    "Reset",
                    "shortcut/reset",
                    action.custom(&p).is_none(),
                    reset,
                ))
                .child(el().grow(1.))
                .child(cancel)
                .child(button(
                    if swap.is_some() { "Swap" } else { "Save" },
                    "shortcut/save",
                    keys.is_empty() || error.is_some(),
                    |s, _| save(s),
                ));
            Dialog::new(
                "shortcut/dialog",
                tf("Shortcut for {0}", &[t(action.title)]),
            )
            .focus_return(back_to.clone())
            .height(248.)
            .child(body)
            .footer(footer)
        }
    };
    dialog
        .width(460.)
        .body_padded(true)
        .body_scrollable(true)
        .on_close(close)
        .open(true)
        .build(k, layer);
}
