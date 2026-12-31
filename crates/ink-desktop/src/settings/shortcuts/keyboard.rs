use super::*;
use crate::{
    settings::{MAC, Panel, Section},
    wet,
};
use rune::{Key, KeyEvent, Mods, el};

pub(in crate::settings) const KEYS: &str = "shortcuts/keyboard";

pub(in crate::settings) fn initial_focus() -> &'static str {
    if ink().wet.is_some() { KEYS } else { INPUT }
}

pub(crate) fn shortcut_modifiers(s: &mut Ink, mods: Mods) {
    let state = &mut s.ext.settings;
    state.show.modifiers =
        if state.open == Some(Panel::Settings(Section::Shortcuts)) && ink().wet.is_some() {
            mods
        } else {
            Mods::default()
        };
}

pub(super) fn chord(mods: Mods, name: &str) -> String {
    let mut keys = String::new();
    if mods.cmd {
        keys.push_str("Ctrl+");
    }
    if MAC && mods.ctrl {
        keys.push_str("Control+");
    }
    if mods.alt {
        keys.push_str("Alt+");
    }
    if mods.shift {
        keys.push_str("Shift+");
    }
    keys.push_str(name);
    keys
}

pub(crate) fn capture(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.ext.settings.shortcut_dialog.is_some() {
        return editor::capture(s, e, tx);
    }
    if s.ext.settings.open != Some(Panel::Settings(Section::Shortcuts))
        || tx.focused() != Some(KEYS)
        || ink().wet.is_none()
    {
        return false;
    }
    let key = match &e.key {
        Key::Tab | Key::Escape | Key::Modifier { .. } => return false,
        Key::Text(t) if t == " " => "Space".into(),
        Key::Text(t) if t.chars().count() == 1 => tx.key_base().map_or_else(
            || t.to_uppercase(),
            |ch| ch.to_ascii_uppercase().to_string(),
        ),
        Key::Command(c) => c.to_ascii_uppercase().to_string(),
        Key::Function(n) => format!("F{n}"),
        Key::Left
        | Key::Right
        | Key::Down
        | Key::Up
        | Key::Enter
        | Key::Backspace
        | Key::Delete
        | Key::Home
        | Key::End => format!("{:?}", e.key),
        _ => return false,
    };
    let demo = &mut s.ext.settings.show;
    demo.modifiers = e.mods;
    demo.shortcut = chord(e.mods, if key == "+" { "Plus" } else { &key });
    true
}

const ROWS: &[&[&str]] = &[
    &[
        "`",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
        "0",
        "-",
        "=",
        "Backspace",
    ],
    &[
        "Tab", "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]", "\\",
    ],
    &[
        "Caps", "A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'", "Enter",
    ],
    &[
        "Shift", "Z", "X", "C", "V", "B", "N", "M", ",", ".", "/", "Shift",
    ],
    &[
        "Ctrl", "Alt", "Space", "Alt", "Ctrl", "Left", "Up", "Down", "Right",
    ],
];

fn weight(key: &str) -> f32 {
    match key {
        "Backspace" | "Tab" => 1.65,
        "Caps" | "Enter" => 1.85,
        "Shift" => 2.45,
        "Ctrl" | "Alt" => 1.25,
        "Space" => 6.,
        _ => 1.,
    }
}

fn key_caption(action: &Action) -> &'static str {
    t(match action.id {
        "fit-all" => "Fit all",
        "fit-selection" => "Selection",
        "zoom-actual" => "100%",
        "zoom-out" => "Smaller",
        "zoom-in" => "Larger",
        "icons" => "Icon",
        "back" => "To back",
        "front" => "To front",
        "backward" => "Back",
        "forward" => "Forward",
        "toggle-panels" => "Panels",
        "pixel-grid" => "Pixel grid",
        "path-join" => "Join",
        "tool-button" => "Button",
        "note" => "Note",
        "next-sibling" => "Next layer",
        "edit-content" => "Edit content",
        "new" => "New",
        "open" => "Open",
        "tab-close" => "Close",
        "tab-reopen" => "Reopen",
        "tab-last" => "Last tab",
        "select-all" => "All",
        "find-layer" => "Find",
        "palette" => "Search",
        "shortcuts" => "Shortcuts",
        "play-page" => "Play",
        _ => action.title,
    })
}

pub(super) fn diagram(s: &Ink) -> El {
    let k = &*kit();
    let demo = &s.ext.settings.show;
    let mods = demo.modifiers;
    let p = prefs();
    let pressed = &demo.shortcut;
    let mut bindings = std::collections::HashMap::new();
    for action in actions::all() {
        for key in action.bindings(&p).split_whitespace() {
            bindings
                .entry(key.trim_start_matches('~'))
                .or_insert(action);
        }
    }
    let active = bindings.get(pressed.as_str());
    let keycap = rune::TextStyle {
        size: 12.,
        line_height: 15.,
        ..theme::menu_kit().ty.small_medium
    };
    let prefix = chord(mods, "");
    let mut matched = None;
    if !prefix.is_empty() && !pressed.starts_with(&prefix) {
        let count = ROWS
            .iter()
            .flat_map(|keys| keys.iter())
            .filter(|key| bindings.contains_key(chord(mods, key).as_str()))
            .count();
        let shortcuts = crate::settings::tn(count, "{0} command", "{0} commands");
        matched = Some(tf(
            "With {0}, {1}",
            &[&shortcut_label(prefix.trim_end_matches('+')), &shortcuts],
        ));
    }
    let status = if let Some(message) = &matched {
        message.as_str()
    } else if pressed.is_empty() {
        t("Hold a modifier to see more shortcuts.")
    } else {
        active.map_or(t("No command assigned"), |a| t(a.title))
    };
    let width = crate::settings::window::content_width(s);
    let small = width < 860.;
    let mut board = col()
        .key(KEYS)
        .role("group")
        .label(t("Shortcut keyboard"))
        .focusable(true)
        .focus_ring(1.5, 2., k.c.border_focus)
        .w_full()
        .gap(5.)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(14.)
                .min_h(26.)
                .mt(-6.)
                .mb(29.)
                .child(
                    text(status)
                        .role("status")
                        .font(rune::TextStyle::new(20., 500.).lh(26.))
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(shortcut_label(if matched.is_some() { "" } else { pressed }))
                        .font(rune::TextStyle {
                            size: 14.,
                            line_height: 19.,
                            ..keycap
                        })
                        .color(ink().wet.map_or(k.c.text_muted, |wet| wet.pale)),
                ),
        );
    for (r, names) in ROWS.iter().enumerate() {
        let mut line = row().w_full().gap(5.);
        for (c, &name) in names.iter().enumerate() {
            let id = format!("shortcuts/key/{r}/{c}");
            let key = chord(mods, name);
            let selected = match name {
                "Ctrl" => mods.cmd,
                "Alt" => mods.alt,
                "Shift" => mods.shift,
                _ => *pressed == key,
            };
            let bound = bindings.get(key.as_str()).copied();
            let legend = shortcut_label(name);
            let bg = if selected {
                ink().wet.map_or(k.c.bg_accent, |w| w.blue)
            } else if bound.is_some() {
                ink().field
            } else {
                k.c.bg_base
            };
            let mut cell = col()
                .key(id.clone())
                .w(0.)
                .min_w(0.)
                .grow(weight(name))
                .h(if small { 54. } else { 74. })
                .px(if small { 4. } else { 8. })
                .py(if small { 4. } else { 6. })
                .fill(bg)
                .child(
                    text(&legend)
                        .font(keycap)
                        .color(if selected {
                            k.c.text_base
                        } else {
                            k.c.text_muted
                        })
                        .truncate(),
                )
                .child(el().grow(1.))
                .children(bound.map(|action| {
                    text(key_caption(action))
                        .font(rune::TextStyle {
                            size: 10.,
                            line_height: 14.,
                            ..k.ty.small
                        })
                        .color(k.c.text_base)
                        .truncate()
                        .help(t(action.title))
                }));
            if let Some(wet) = ink().wet.filter(|_| selected) {
                cell = cell.linear_gradient(
                    std::f32::consts::PI * 0.75,
                    [(0., wet.deep), (0.62, wet.blue), (1., wet.edge)],
                );
            }
            if let Some(action) = bound.filter(|a| a.editable()) {
                cell = keyboard_button(
                    cell.role("button")
                        .label(tf("Change shortcut for {0}", &[t(action.title)]))
                        .description(shortcut_label(&key))
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            editor::open_from(s, action, KEYS.to_owned(), tx)
                        }),
                );
            } else {
                cell = cell.on_press(move |s: &mut Ink, tx: &mut Tx| {
                    let demo = &mut s.ext.settings.show;
                    match name {
                        "Ctrl" => demo.modifiers.cmd ^= true,
                        "Alt" => demo.modifiers.alt ^= true,
                        "Shift" => demo.modifiers.shift ^= true,
                        _ => demo.shortcut = key.clone(),
                    }
                    tx.focus(KEYS, false);
                });
            }
            line = line.child(wet::quiet(id, wet::From::Foot, bg, cell));
        }
        board = board.child(line);
    }
    board.child(
        text(t("Click a command to give it other keys"))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .mt(12.),
    )
}
