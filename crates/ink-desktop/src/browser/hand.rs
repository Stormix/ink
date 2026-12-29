//! What the pointer and the keyboard do to a page, in the panel and on the canvas alike. Each
//! surface decides when the page gets them and passes its own zoom.

use ink_agent::web::canvas::{Action, Pick, Pointer, Walk};
use rune::{Cursor, Drag, El, Key, KeyEvent, Mods, Phase, TextEdit, text_input};

use super::page::Facts;
use crate::{
    settings::t,
    state::Ink,
    theme::{ink, kit, opposite},
};

/// What is held in a page: a pressed button and a picked element.
#[derive(Default)]
pub(super) struct Hand {
    pressed: bool,
    pub pick: Option<Pick>,
    pub ticket: u64,
    /// The element is chosen, so moving the pointer doesn't change it.
    pub held: bool,
}

/// A shortcut for the browser around a page, which each surface has its own way to follow.
pub(super) enum Chrome {
    Address,
    Reload,
    Back,
    Forward,
    New,
    Close,
}

pub(super) enum Keyed {
    /// The page got it, or it means nothing in a page.
    Sent,
    /// The page got something that changes what is typed in it.
    Typed,
    Chrome(Chrome),
    /// The page got Escape, and its user leaves it.
    Escape,
    /// Something else takes it, such as the text field that passes on what is typed.
    Ignored,
}

fn modifiers(m: Mods) -> u8 {
    let command = m.logo || (cfg!(target_os = "macos") && m.cmd);
    m.alt as u8 | (m.ctrl as u8) << 1 | (command as u8) << 2 | (m.shift as u8) << 3
}

/// What the web calls a key, and its code.
fn named(key: &Key) -> Option<(&'static str, u32)> {
    Some(match key {
        Key::Enter => ("Enter", 13),
        Key::Backspace => ("Backspace", 8),
        Key::Delete => ("Delete", 46),
        Key::Left => ("ArrowLeft", 37),
        Key::Right => ("ArrowRight", 39),
        Key::Up => ("ArrowUp", 38),
        Key::Down => ("ArrowDown", 40),
        Key::Home => ("Home", 36),
        Key::End => ("End", 35),
        Key::Tab => ("Tab", 9),
        Key::PageUp => ("PageUp", 33),
        Key::PageDown => ("PageDown", 34),
        _ => return None,
    })
}

/// The pointer's shape from its name in CSS.
pub(super) fn cursor(name: &str) -> Cursor {
    match name {
        "pointer" => Cursor::Pointer,
        "text" | "vertical-text" => Cursor::Text,
        "grab" | "-webkit-grab" => Cursor::Grab,
        "grabbing" | "-webkit-grabbing" => Cursor::Grabbing,
        "not-allowed" | "no-drop" => Cursor::NotAllowed,
        "move" => Cursor::Move,
        "all-scroll" => Cursor::AllScroll,
        "crosshair" => Cursor::Crosshair,
        "cell" => Cursor::Cell,
        "alias" => Cursor::Alias,
        "copy" => Cursor::Copy,
        "help" => Cursor::Help,
        "wait" => Cursor::Wait,
        "progress" => Cursor::Progress,
        "zoom-in" | "-webkit-zoom-in" => Cursor::ZoomIn,
        "zoom-out" | "-webkit-zoom-out" => Cursor::ZoomOut,
        "none" => Cursor::Hidden,
        "col-resize" => Cursor::ResizeColumn,
        "row-resize" => Cursor::ResizeRow,
        "ew-resize" | "e-resize" | "w-resize" => Cursor::ResizeEw,
        "ns-resize" | "n-resize" | "s-resize" => Cursor::ResizeNs,
        "nesw-resize" | "ne-resize" | "sw-resize" => Cursor::ResizeNesw,
        "nwse-resize" | "nw-resize" | "se-resize" => Cursor::ResizeNwse,
        _ => Cursor::Default,
    }
}

impl Hand {
    /// Forgets the picked element, and any answer about one that is still on its way.
    pub fn clear(&mut self) {
        self.ticket += 1;
        self.pick = None;
        self.held = false;
    }

    /// Lets go of what was pressed or picked in a page that is about to change.
    pub fn release(&mut self, page: &Facts) {
        page.send(Action::Release);
        self.pressed = false;
        self.clear();
    }

    /// Asks which element is at a point, or around the element `parent`.
    fn probe(&mut self, page: &Facts, at: [f32; 2], parent: Option<String>) {
        self.ticket += 1;
        page.send(Action::Pick {
            at,
            parent,
            ticket: self.ticket,
        });
    }

    /// Picks the element around the picked one.
    /// The pick stays until the page answers, and the outermost element has nothing around it.
    pub fn parent(&mut self, page: &Facts) {
        let around = self.pick.as_ref().filter(|pick| pick.parent);
        if let Some(id) = around.map(|pick| pick.id.clone()) {
            self.held = true;
            self.probe(page, [0., 0.], Some(id));
        }
    }

    /// Picks the element before, after or inside the picked one.
    fn step(&mut self, page: &Facts, to: Walk) {
        if let Some(pick) = &self.pick {
            self.held = true;
            self.ticket += 1;
            page.send(Action::Step {
                from: pick.id.clone(),
                to,
                ticket: self.ticket,
            });
        }
    }

    /// The arrow keys move the pick to the element around, inside or beside it.
    pub fn walk(&mut self, page: &Facts, key: &Key) -> bool {
        if self.pick.is_none() {
            return false;
        }
        match key {
            Key::Up => self.parent(page),
            Key::Down => self.step(page, Walk::Child),
            Key::Left => self.step(page, Walk::Before),
            Key::Right => self.step(page, Walk::After),
            _ => return false,
        }
        true
    }

    /// The pointer moved over the page, at a point in the page's own pixels.
    pub fn hover(&mut self, page: &Facts, at: [f32; 2], picking: bool, mods: Mods) {
        if picking {
            if !self.held {
                self.probe(page, at, None);
            }
        } else if !self.pressed {
            page.send(Action::Pointer {
                at,
                phase: Pointer::Move,
                modifiers: modifiers(mods),
                count: 0,
            });
        }
    }

    /// Tells the page that the pointer left, so nothing on it stays highlighted.
    pub fn left(&self, page: &Facts) {
        if !self.pressed {
            page.send(Action::Pointer {
                at: [-1., -1.],
                phase: Pointer::Move,
                modifiers: 0,
                count: 0,
            });
        }
    }

    /// A press on the page and the drag that follows. True for the press itself.
    pub fn press(&mut self, page: &Facts, at: [f32; 2], d: &Drag, mods: Mods) -> bool {
        if d.cancelled() {
            self.pressed = false;
            page.send(Action::Release);
            return false;
        }
        let phase = match d.phase {
            Phase::Down => {
                self.pressed = true;
                Pointer::Down
            }
            Phase::Move => Pointer::Move,
            Phase::Up => Pointer::Up,
        };
        if !self.pressed {
            return false;
        }
        if phase == Pointer::Up {
            self.pressed = false;
        }
        page.send(Action::Pointer {
            at,
            phase,
            modifiers: modifiers(mods),
            count: if phase == Pointer::Move {
                0
            } else {
                d.clicks.clamp(1, 3) as u8
            },
        });
        phase == Pointer::Down
    }

    /// A press while picking chooses the element under it.
    pub fn choose(&mut self, page: &Facts, at: [f32; 2]) {
        self.pick = None;
        self.held = true;
        self.probe(page, at, None);
    }
}

pub(super) fn wheel(page: &Facts, at: [f32; 2], delta: [f32; 2], mods: Mods) {
    page.send(Action::Wheel {
        at,
        delta,
        modifiers: modifiers(mods),
    });
}

/// The shortcut a key is for the browser around a page.
pub(super) fn chrome(key: &Key) -> Option<Chrome> {
    let Key::Command(c) = key else { return None };
    Some(match c.to_ascii_lowercase() {
        'l' => Chrome::Address,
        'r' => Chrome::Reload,
        '[' => Chrome::Back,
        ']' => Chrome::Forward,
        't' => Chrome::New,
        'w' => Chrome::Close,
        _ => return None,
    })
}

/// What a key does while a page has the keyboard. `field` says that the text field for the page
/// has it, which passes on what is typed and pasted.
pub(super) fn key(page: &Facts, e: &KeyEvent, field: bool) -> Keyed {
    if let Some(shortcut) = chrome(&e.key) {
        return Keyed::Chrome(shortcut);
    }
    let send = |key: String, code: u32, modifiers: u8| {
        page.send(Action::Key {
            key,
            code,
            modifiers,
        })
    };
    match &e.key {
        // The text field takes the paste and passes it on.
        Key::Command(c) if c.eq_ignore_ascii_case(&'v') => Keyed::Ignored,
        Key::Command(c) => {
            send(
                c.to_string(),
                c.to_ascii_uppercase() as u32,
                modifiers(e.mods),
            );
            Keyed::Sent
        }
        Key::Text(_) if field => Keyed::Ignored,
        Key::Text(text) => {
            page.send(Action::Text(text.clone()));
            Keyed::Typed
        }
        Key::Escape => {
            send("Escape".into(), 27, 0);
            Keyed::Escape
        }
        other => {
            if let Some((key, code)) = named(other) {
                send(key.into(), code, modifiers(e.mods));
            }
            match other {
                Key::Backspace | Key::Delete => Keyed::Typed,
                _ => Keyed::Sent,
            }
        }
    }
}

/// Takes what is typed into the page, also with an input method. It is too small to see.
pub(super) fn field(
    edit: &TextEdit,
    key: &'static str,
    state: fn(&mut Ink) -> &mut TextEdit,
    typed: fn(&mut Ink, String),
) -> El {
    let clear = ink().selection.alpha(0.);
    text_input(edit, kit().ty.ui)
        .key(key)
        .absolute(0., 0.)
        .size(1., 1.)
        .label(t("Type in page"))
        .color(clear)
        .caret(clear, clear)
        .no_focus_ring()
        .on_edit(state)
        .on_input_change(move |s: &mut Ink, _| {
            let edit = state(s);
            // An input method is still putting a word together.
            if edit.is_composing() {
                return;
            }
            // It keeps the keyboard. Otherwise the next letter would be a shortcut of Ink.
            let text = std::mem::take(&mut edit.text);
            let focused = edit.focused;
            *edit = TextEdit::default();
            edit.focused = focused;
            if !text.is_empty() {
                typed(s, text);
            }
        })
}

/// The outline of the picked element, at `zoom` window points for each of the page's pixels.
pub(super) fn pick_box(pick: &Pick, zoom: f32) -> El {
    rune::el()
        .absolute(pick.x * zoom, pick.y * zoom)
        .size(pick.width * zoom, pick.height * zoom)
        .fill(ink().selection.alpha(0.13))
        .border(2., ink().selection)
        .outline(1., 0., opposite(ink().selection))
}
