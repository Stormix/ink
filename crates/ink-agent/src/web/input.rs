//! Passes the pointer, the wheel and the keyboard on to a page, without piling up when the page
//! is slower than the hand.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::pin::Pin;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::timeout;

use super::browser::failed;
use super::canvas::{Action, Event, Pointer, Shared};
use super::session::{Page, Session};
use crate::wire::Fault;

/// The key that goes with a letter to copy or undo, as the browser counts modifiers.
const COMMAND: u8 = if cfg!(target_os = "macos") { 4 } else { 2 };

/// How long a move or a turn of the wheel may hold back the next one. A page that is being
/// replaced doesn't always answer.
const PATIENCE: Duration = Duration::from_secs(1);

type Queue = VecDeque<(u64, Action)>;
type Reply<'a> = Pin<Box<dyn Future<Output = Result<Value, Fault>> + 'a>>;

pub fn is_input(action: &Action) -> bool {
    matches!(
        action,
        Action::Pointer { .. }
            | Action::Wheel { .. }
            | Action::Text(_)
            | Action::Key { .. }
            | Action::Release
    )
}

/// Only the last place and the sum of these matter.
fn is_motion(action: &Action) -> bool {
    let phase = Pointer::Move;
    matches!(action, Action::Wheel { .. })
        || matches!(action, Action::Pointer { phase: p, .. } if *p == phase)
}

/// Adds a move or a turn of the wheel to one that still waits, unless something else came
/// between them.
pub fn merge(queue: &mut Queue, action: &Action) -> bool {
    let recent = queue.iter_mut().rev();
    for (_, waiting) in recent.take_while(|(_, action)| is_motion(action)) {
        match (waiting, action) {
            (
                Action::Pointer { at, modifiers, .. },
                Action::Pointer {
                    at: to,
                    phase: Pointer::Move,
                    modifiers: now,
                    ..
                },
            ) => {
                (*at, *modifiers) = (*to, *now);
                return true;
            }
            (
                Action::Wheel {
                    at,
                    delta,
                    modifiers,
                },
                Action::Wheel {
                    at: to,
                    delta: [x, y],
                    modifiers: now,
                },
            ) => {
                if modifiers != now {
                    return false;
                }
                *at = *to;
                *delta = [delta[0] + x, delta[1] + y];
                return true;
            }
            _ => {}
        }
    }
    false
}

#[derive(Default)]
pub struct Input {
    queue: RefCell<Queue>,
    added: Notify,
    /// Where Ink's script runs, and the document it belongs to.
    page: RefCell<Option<(u64, Page)>>,
}

/// What the page has been sent and hasn't answered yet.
struct Sent<'a> {
    input: &'a Input,
    s: &'a Shared,
    session: &'a Session,
    /// Where the button is held down.
    mouse: Option<[f32; 2]>,
    moved: Option<Reply<'a>>,
    wheeled: Option<Reply<'a>>,
    pressed: Option<Reply<'a>>,
    /// The page was asked for a field it doesn't let Ink type into, which is said once.
    refused: bool,
}

impl Input {
    pub fn push(&self, epoch: u64, action: Action) {
        let mut queue = self.queue.borrow_mut();
        if !merge(&mut queue, &action) {
            queue.push_back((epoch, action));
            self.added.notify_one();
        }
    }

    /// Runs for as long as the page does.
    pub async fn run(&self, s: &Shared, session: &Session) {
        let mut sent = Sent {
            input: self,
            s,
            session,
            mouse: None,
            moved: None,
            wheeled: None,
            pressed: None,
            refused: false,
        };
        loop {
            while let Some((epoch, action)) = self.next(&sent) {
                if let Err(error) = sent.send(epoch, action).await {
                    s.publish(s.epoch(), Event::Error(error.message));
                }
            }
            tokio::select! {
                _ = self.added.notified() => {}
                _ = answered(&mut sent.moved), if sent.moved.is_some() => {}
                _ = answered(&mut sent.wheeled), if sent.wheeled.is_some() => {}
            }
        }
    }

    /// Asks Ink's script in the page, which only has to be set up once for each document.
    pub async fn ask(&self, s: &Shared, session: &Session, what: &str) -> Result<Value, Fault> {
        let document = s.document();
        let known = self.page.borrow().clone();
        if let Some((_, page)) = known.filter(|(of, _)| *of == document)
            && let Ok(answer) = session.run(&page, what).await
        {
            return Ok(answer);
        }
        let _turn = s.script.lock().await;
        let page = session.enter().await?;
        let answer = session.run(&page, what).await?;
        self.page.replace(Some((document, page)));
        Ok(answer)
    }

    /// One move and one turn of the wheel are on their way at a time. A press or a key sends
    /// what waits before it at once, so it stays quick and in order.
    fn next(&self, sent: &Sent) -> Option<(u64, Action)> {
        let mut queue = self.queue.borrow_mut();
        let hurry = queue.iter().any(|(_, action)| !is_motion(action));
        let at = queue.iter().position(|(_, action)| match action {
            Action::Wheel { .. } => hurry || sent.wheeled.is_none(),
            _ => hurry || sent.moved.is_none(),
        })?;
        queue.remove(at)
    }
}

async fn answered(reply: &mut Option<Reply<'_>>) {
    if let Some(waiting) = reply {
        let _ = timeout(PATIENCE, waiting).await;
        *reply = None;
    }
}

impl<'a> Sent<'a> {
    fn mouse(&self, event: Value) -> Option<Reply<'a>> {
        let reply = self.session.begin("Input.dispatchMouseEvent", event);
        Some(Box::pin(reply))
    }

    async fn send(&mut self, epoch: u64, action: Action) -> Result<(), Fault> {
        // A press or a key meant for the page before this one could do anything here.
        let late = epoch < self.s.document();
        match action {
            Action::Release => {
                if let Some([x, y]) = self.mouse.take() {
                    self.pressed = self.mouse(
                        json!({"type":"mouseReleased","x":x,"y":y,"button":"left","buttons":0}),
                    );
                }
            }
            Action::Pointer {
                at: [x, y],
                phase,
                modifiers,
                count,
            } => {
                let ty = match phase {
                    Pointer::Down if late => return Ok(()),
                    Pointer::Up if self.mouse.is_none() => return Ok(()),
                    Pointer::Down => "mousePressed",
                    Pointer::Move => "mouseMoved",
                    Pointer::Up => "mouseReleased",
                };
                // Dropping something takes the page a moment, and a press before then is lost.
                if phase == Pointer::Down {
                    self.refused = false;
                    answered(&mut self.pressed).await;
                }
                if phase == Pointer::Down || self.mouse.is_some() {
                    self.mouse = Some([x, y]);
                }
                let button = if self.mouse.is_some() { "left" } else { "none" };
                if phase == Pointer::Up {
                    self.mouse = None;
                }
                let reply = self.mouse(json!({
                    "type": ty, "x": x, "y": y, "button": button, "modifiers": modifiers,
                    "buttons": u8::from(self.mouse.is_some()), "clickCount": count
                }));
                if phase == Pointer::Move {
                    self.moved = reply;
                } else {
                    self.pressed = reply;
                }
            }
            Action::Wheel {
                at: [x, y],
                delta: [dx, dy],
                modifiers,
            } => {
                self.wheeled = self.mouse(json!({
                    "type": "mouseWheel", "x": x, "y": y, "deltaX": dx,
                    "deltaY": dy, "modifiers": modifiers
                }));
            }
            Action::Text(_) | Action::Key { .. } if late => {}
            Action::Text(text) => {
                if !self.check().await? {
                    return Ok(());
                }
                if let Some((code, name)) = pressed(&text) {
                    let event = json!({ "key": text, "text": text, "code": name,
                        "windowsVirtualKeyCode": code });
                    return self.press(event).await;
                }
                self.session
                    .send("Input.insertText", json!({"text":text}))
                    .await?;
            }
            Action::Key {
                key,
                code,
                modifiers,
            } => {
                let copies = modifiers == COMMAND && matches!(key.as_str(), "c" | "x");
                if copies {
                    self.settled().await?;
                    let text = self.input.ask(self.s, self.session, "ink.selection()");
                    if let Some(text) = text.await?.as_str().filter(|text| !text.is_empty()) {
                        self.s.publish(self.s.epoch(), Event::Copied(text.into()));
                    }
                }
                // There is nothing to say when a private field isn't copied.
                let refused = self.refused;
                self.refused |= copies && key == "c";
                if !self.check().await? {
                    self.refused = refused || !copies;
                    return Ok(());
                }
                let mut event =
                    json!({ "key":key, "windowsVirtualKeyCode":code, "modifiers":modifiers });
                if key == "Enter" {
                    event["text"] = json!("\r")
                }
                if let Some(command) = command(&key, modifiers) {
                    event["commands"] = json!([command]);
                }
                self.press(event).await?;
            }
            _ => {}
        }
        Ok(())
    }

    async fn press(&self, mut event: Value) -> Result<(), Fault> {
        event["type"] = json!("keyDown");
        let down = self.session.begin("Input.dispatchKeyEvent", event.clone());
        event["type"] = json!("keyUp");
        for only_down in ["text", "commands"] {
            event.as_object_mut().unwrap().remove(only_down);
        }
        let up = self.session.begin("Input.dispatchKeyEvent", event);
        down.await?;
        up.await.map(drop)
    }

    /// Waits for the last press, which can move the focus or change the selection.
    async fn settled(&mut self) -> Result<(), Fault> {
        answered(&mut self.moved).await;
        if let Some(pressed) = self.pressed.take() {
            pressed.await?;
        }
        Ok(())
    }

    /// Whether the page may get a key. Private fields and embedded pages don't. Each key asks
    /// again, because the one before it can move the focus.
    async fn check(&mut self) -> Result<bool, Fault> {
        self.settled().await?;
        let allowed = self.input.ask(self.s, self.session, "ink.canType()");
        if allowed.await? == true {
            self.refused = false;
            return Ok(true);
        }
        if std::mem::replace(&mut self.refused, true) {
            return Ok(false);
        }
        Err(failed(
            "Use an external browser for private fields or embedded pages.",
        ))
    }
}

/// The key that types a letter, a digit or a space. Pages listen for these, and a space scrolls.
fn pressed(text: &str) -> Option<(u32, String)> {
    let mut chars = text.chars();
    let (key, None) = (chars.next()?.to_ascii_uppercase(), chars.next()) else {
        return None;
    };
    let name = match key {
        ' ' => "Space".into(),
        '0'..='9' => format!("Digit{key}"),
        'A'..='Z' => format!("Key{key}"),
        '!'..='~' => return Some((0, String::new())),
        _ => return None,
    };
    Some((key as u32, name))
}

/// On a Mac the system turns these keys into what they do, so a page has to be told.
fn command(key: &str, modifiers: u8) -> Option<&'static str> {
    const ALT: u8 = 1;
    const SHIFT: u8 = 8;
    if !cfg!(target_os = "macos") {
        return None;
    }
    let select = modifiers & SHIFT != 0;
    Some(match (key, modifiers & !SHIFT) {
        ("a", COMMAND) => "selectAll",
        ("x", COMMAND) => "cut",
        ("z", COMMAND) if select => "redo",
        ("z", COMMAND) => "undo",
        ("ArrowLeft", COMMAND) if select => "moveToBeginningOfLineAndModifySelection",
        ("ArrowLeft", COMMAND) => "moveToBeginningOfLine",
        ("ArrowRight", COMMAND) if select => "moveToEndOfLineAndModifySelection",
        ("ArrowRight", COMMAND) => "moveToEndOfLine",
        ("ArrowUp", COMMAND) if select => "moveToBeginningOfDocumentAndModifySelection",
        ("ArrowUp", COMMAND) => "moveToBeginningOfDocument",
        ("ArrowDown", COMMAND) if select => "moveToEndOfDocumentAndModifySelection",
        ("ArrowDown", COMMAND) => "moveToEndOfDocument",
        ("ArrowLeft", ALT) if select => "moveWordLeftAndModifySelection",
        ("ArrowLeft", ALT) => "moveWordLeft",
        ("ArrowRight", ALT) if select => "moveWordRightAndModifySelection",
        ("ArrowRight", ALT) => "moveWordRight",
        ("Backspace", COMMAND) => "deleteToBeginningOfLine",
        ("Backspace", ALT) => "deleteWordBackward",
        ("Delete", ALT) => "deleteWordForward",
        _ => return None,
    })
}
