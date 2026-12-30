//! What a page of Ink's browser knows about itself, as a tab of the panel or on the canvas. Both
//! hear the page through `Facts::hear`, so neither misses what the other shows.

use std::sync::Arc;

use ink_agent::web::canvas::{Action, Canvas, Edit, Event, Image, Pick, Picture, Setup};
use rune::{Cursor, Pixels};

use super::{chromium, hand, panel, pixels, rules};
use crate::{chat, files, link::Link, settings::t, state::Ink, theme};
use rune::Tx;

/// How many blocked addresses a page lists.
const BLOCKED: usize = 20;

#[derive(Default)]
pub(super) struct Facts {
    pub worker: Option<Canvas>,
    epoch: u64,
    /// Empty for a new tab.
    pub url: String,
    /// The address the page last said it shows. `url` can be ahead of it, on the way somewhere.
    at: String,
    pub title: String,
    pub icon: Option<Pixels>,
    /// The page as it runs, or the picture it rests behind.
    pub pixels: Option<Pixels>,
    /// The page's size in what it drew since it started. Zero until then.
    pub drawn: [u32; 2],
    pub cursor: Cursor,
    pub loading: bool,
    pub failure: Option<String>,
    pub can_back: bool,
    pub can_forward: bool,
    pub blocked: Vec<String>,
}

/// Where a picture goes.
pub(super) enum To {
    Chat(u64),
    /// `reveal` moves the view to it. Otherwise the view only moves when it would be out of sight.
    Canvas {
        page: String,
        at: [f32; 2],
        reveal: bool,
    },
}

/// A picture someone asked for and that the page is still taking.
pub(super) struct Capture {
    pub ticket: u64,
    pub to: To,
    pub full: bool,
    pub progress: f32,
}

/// The draft a picture for chat goes to. Showing it also starts a conversation the first time.
pub(super) fn chat_draft(s: &mut Ink, tx: &mut Tx) -> Option<u64> {
    chat::leave_teammate(s);
    chat::compose(s, tx);
    let draft = s.chat.capture_draft();
    if draft.is_none() {
        s.fail(
            "There is no chat to send this to",
            t("Add a provider in Chat, or add it to the canvas instead."),
        );
    }
    draft
}

/// Puts a finished picture where it was asked for.
pub(super) fn deliver(s: &mut Ink, to: To, url: &str, picture: Picture) {
    let name = rules::file_name(url);
    match to {
        To::Chat(draft) => chat::add_picture(s, draft, name, picture.file),
        To::Canvas { page, at, reveal } => {
            if page != s.page_id {
                s.say(
                    t("Page changed"),
                    t("Capture the page again to add it here."),
                );
                return;
            }
            files::place_capture(s, &name, picture.file, picture.width, at, reveal);
        }
    }
    if picture.unsettled {
        s.say(
            t("The page was still loading or moving"),
            t("Check the picture, or capture it again."),
        );
    }
}

/// What a page said, for the panel or the canvas to act on. What only changes `Facts` is already
/// done.
pub(super) enum Heard {
    /// Nothing around the page changed.
    Quiet,
    /// Its title, icon, arrows or blocked addresses changed.
    Around,
    /// It shows another address, and `from` is the one it showed before, or nothing for a page that
    /// just started. `document` is false for another place in the same document.
    Moved {
        from: String,
        document: bool,
    },
    Loading(bool),
    /// What it looks like, and its size in its own pixels. `Facts::draw` keeps it.
    Drew(Image, [u32; 2]),
    /// The address could not be opened, and the page still runs.
    Unavailable,
    /// The page is gone, with its browser.
    Failed,
    Error(String),
    /// It asked for a new window.
    Popup(String),
    Picked(u64, Option<Pick>),
    Progress(f32),
    Captured(Picture),
    NotCaptured(u64, String),
    Imported(Edit),
    Rested {
        place: String,
        unsaved: u32,
        frozen: bool,
    },
    Woke(Option<bool>),
    Copied(String),
}

impl Facts {
    pub fn share(&self) -> Option<ink_agent::web::canvas::SharedPage> {
        if !self.ready() || self.url != self.at {
            return None;
        }
        self.worker.as_ref()?.share(self.epoch, &self.at)
    }

    /// A page that will open an address once it starts.
    pub fn new(url: String) -> Self {
        Self {
            url,
            ..Self::default()
        }
    }

    pub fn send(&self, action: Action) {
        if let Some(worker) = &self.worker {
            worker.send(self.epoch, action);
        }
    }

    /// Runs and has drawn, so it can be used.
    pub fn ready(&self) -> bool {
        self.worker.is_some() && self.failure.is_none() && self.drawn != [0, 0]
    }

    /// Whether the document it runs is the one it last told about.
    pub fn current(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| worker.generation() == self.epoch)
    }

    /// Runs the page in a tab of the browser, from its address. False without a browser to run.
    pub fn start(&mut self, size: [u32; 2], scale: f32, link: Arc<Link>) -> bool {
        let Some(program) = chromium::program() else {
            return false;
        };
        self.failure = None;
        self.epoch = 0;
        self.at.clear();
        self.drawn = [0, 0];
        self.cursor = Cursor::default();
        self.can_back = false;
        self.can_forward = false;
        self.blocked.clear();
        self.loading = true;
        let setup = Setup {
            engine: panel::engine(),
            program,
            url: self.url.clone(),
            size,
            scale,
            dark: theme::is_dark(),
        };
        match Canvas::tab(setup, move || link.wake()) {
            Ok(worker) => self.worker = Some(worker),
            Err(error) => {
                self.loading = false;
                self.failure = Some(error.to_string());
            }
        }
        true
    }

    /// Goes to an address. False when the page has to be started for it.
    pub fn navigate(&mut self, url: String) -> bool {
        self.go(url, Action::Navigate)
    }

    /// Goes to an address the page had before its browser forgot where it was, in place of the
    /// visit it shows. False when the page has to be started for it.
    pub fn return_to(&mut self, url: String) -> bool {
        self.go(url, Action::Return)
    }

    /// The address is kept before the page gets there, so trying again goes where it was sent.
    fn go(&mut self, url: String, action: fn(String) -> Action) -> bool {
        self.url = url;
        self.blocked.clear();
        if self.worker.is_none() {
            return false;
        }
        self.failure = None;
        self.loading = true;
        self.send(action(self.url.clone()));
        true
    }

    /// False when the page has to be started for it.
    pub fn reload(&mut self) -> bool {
        self.blocked.clear();
        if self.worker.is_none() {
            return false;
        }
        self.loading = true;
        match self.failure.take() {
            // What didn't open was never the page's own address, so there is nothing to reload.
            Some(_) => self.send(Action::Navigate(self.url.clone())),
            None => self.send(Action::Reload),
        }
        true
    }

    pub fn stop(&mut self) {
        self.loading = false;
        // What it was on the way to was never reached.
        if !self.at.is_empty() {
            self.url.clone_from(&self.at);
        }
        self.send(Action::Stop);
    }

    /// Gives the browser's memory back. The address and the last picture stay.
    pub fn unload(&mut self) {
        self.worker = None;
        self.loading = false;
        self.drawn = [0, 0];
        self.can_back = false;
        self.can_forward = false;
        self.cursor = Cursor::default();
    }

    /// The same picture with other contents takes its place on the graphics card.
    pub fn draw(&mut self, image: Image, size: [u32; 2]) {
        self.drawn = size;
        match &self.pixels {
            Some(pixels) => pixels.set(image.width, image.height, image.rgba),
            None => self.pixels = Some(pixels(image)),
        }
    }

    fn moved(&mut self, epoch: u64, url: String) -> String {
        self.epoch = epoch;
        self.failure = None;
        self.url.clone_from(&url);
        std::mem::replace(&mut self.at, url)
    }

    pub fn hear(&mut self, epoch: u64, event: Event) -> Heard {
        match event {
            Event::Location(url) => Heard::Moved {
                from: self.moved(epoch, url),
                document: true,
            },
            Event::Route(url) => Heard::Moved {
                from: self.moved(epoch, url),
                document: false,
            },
            Event::Loading(on) => {
                self.loading = on;
                Heard::Loading(on)
            }
            Event::About {
                title,
                back,
                forward,
            } => {
                self.title = title;
                self.can_back = back;
                self.can_forward = forward;
                Heard::Around
            }
            Event::Icon(icon) => {
                self.icon = Some(pixels(icon));
                Heard::Around
            }
            Event::Cursor(name) => {
                self.cursor = hand::cursor(&name);
                Heard::Quiet
            }
            Event::Blocked(urls) => {
                for url in urls {
                    if self.blocked.len() < BLOCKED && !self.blocked.contains(&url) {
                        self.blocked.push(url);
                    }
                }
                Heard::Around
            }
            Event::Frame(image, size) => Heard::Drew(image, size),
            Event::Unavailable(message) => {
                self.loading = false;
                self.epoch = epoch;
                // The first one says more than those that follow.
                self.failure.get_or_insert(message);
                Heard::Unavailable
            }
            Event::Failed(message) => {
                self.unload();
                self.failure = Some(message);
                Heard::Failed
            }
            Event::Error(message) => Heard::Error(message),
            Event::Popup(url) => Heard::Popup(url),
            Event::Picked(ticket, pick) => Heard::Picked(ticket, pick),
            Event::Progress(progress) => Heard::Progress(progress),
            Event::Captured(picture) => Heard::Captured(picture),
            Event::NotCaptured(ticket, error) => Heard::NotCaptured(ticket, error),
            Event::Imported(edit) => Heard::Imported(edit),
            Event::Rested {
                place,
                unsaved,
                frozen,
            } => Heard::Rested {
                place,
                unsaved,
                frozen,
            },
            Event::Woke { returned } => Heard::Woke(returned),
            Event::Copied(text) => Heard::Copied(text),
        }
    }
}
