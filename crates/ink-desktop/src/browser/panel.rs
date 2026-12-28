//! Websites beside the design. The pages belong to a design's tab while it is open, and are never
//! saved with it.

mod input;
mod view;

use std::sync::LazyLock;

use ink_agent::web::canvas::{
    Action, Canvas, Engine, Event, Image, Pick, Setup, Shot, destination,
};
use rune::{Color, Cursor, Pixels, TextEdit, Tx};

use super::{chromium, pixels};
use crate::{
    chat::{
        self,
        place::{self, Right},
    },
    extensions, files,
    settings::{change, prefs, t},
    state::Ink,
    theme::{self, ink},
};

pub use input::key;
pub use view::{build, button, refresh};

pub const WIDTH: [f32; 2] = [place::BROWSER, 1400.];
/// The edge that resizes it.
const GAP: f32 = place::GAP;
/// Pages that keep running. The oldest others start again when they are shown.
const RUNNING: usize = 6;
const RECENT: usize = 8;
/// The page's size in a picture unless a width was chosen.
const DESKTOP: [u32; 2] = [1440, 900];
const ADDRESS: &str = "web/address";
const PAGE: &str = "web/input";

static ENGINE: LazyLock<Engine> = LazyLock::new(Engine::default);

/// The browser that the panel's tabs and the pages on the canvas share.
pub(super) fn engine() -> Engine {
    ENGINE.clone()
}

/// Where a picture goes.
enum To {
    Chat(u64),
    Canvas { page: String, at: [f32; 2] },
}

struct Capture {
    ticket: u64,
    to: To,
    full: bool,
    progress: f32,
}

#[derive(Default)]
struct Page {
    id: u64,
    /// Empty for a new tab.
    url: String,
    title: String,
    icon: Option<Pixels>,
    pixels: Option<Pixels>,
    /// The page's size in that picture, and the color at its edge.
    drawn: [u32; 2],
    edge: Option<Color>,
    cursor: Cursor,
    worker: Option<Canvas>,
    epoch: u64,
    loading: bool,
    failure: Option<String>,
    back: bool,
    forward: bool,
    picking: bool,
    /// The element is chosen, so moving the pointer doesn't change it.
    frozen: bool,
    pick: Option<Pick>,
    ticket: u64,
    pressed: bool,
    capture: Option<Capture>,
    /// The draft that gets a picture once the page is there.
    waiting: Option<u64>,
    import: Option<u64>,
    /// Counts up, so the largest was shown last.
    shown: u64,
}

impl Page {
    fn send(&self, action: Action) {
        if let Some(worker) = &self.worker {
            worker.send(self.epoch, action);
        }
    }

    fn clear_pick(&mut self) {
        self.ticket += 1;
        self.pick = None;
        self.frozen = false;
    }

    fn stop_picking(&mut self) {
        self.clear_pick();
        self.picking = false;
    }

    fn ready(&self) -> bool {
        self.worker.is_some() && self.pixels.is_some() && self.failure.is_none()
    }

    fn name(&self) -> &str {
        match self.title.trim() {
            "" if self.url.is_empty() => t("New tab"),
            "" => short(&self.url),
            title => title,
        }
    }
}

#[derive(Default)]
pub struct State {
    open: bool,
    /// Covers the canvas.
    expanded: bool,
    pages: Vec<Page>,
    at: usize,
    address: TextEdit,
    input: TextEdit,
    /// Of the page on screen, in window points, and the pixels for each.
    size: [f32; 2],
    scale: f32,
    /// The page's own width, or as wide as the panel.
    width: Option<u32>,
    count: u64,
    /// Whether the pages were told that nobody sees them.
    hidden: bool,
}

impl State {
    fn page(&self) -> Option<&Page> {
        self.pages.get(self.at)
    }

    fn page_mut(&mut self) -> Option<&mut Page> {
        self.pages.get_mut(self.at)
    }

    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    /// Another design is on screen now.
    pub fn hide(&mut self) {
        for page in &mut self.pages {
            page.stop_picking();
            page.pressed = false;
            page.send(Action::Release);
            page.send(Action::Visible(false));
        }
        self.hidden = true;
    }

    /// The page's size in its own pixels, and how many device pixels each gets.
    fn fit(&self) -> ([u32; 2], f32) {
        let [w, h] = self.size.map(|side| side.max(1.));
        let width = self.width.map_or(w, |width| width as f32);
        let size = [width, width * h / w].map(|side| (side.round() as u32).clamp(200, 4096));
        (size, self.scale.max(1.) * w / width)
    }

    /// The page's size in a picture, or `None` to keep the one on screen. The panel is so narrow
    /// that many sites show their phone layout in it, so that is only pictured when it was chosen.
    fn capture_size(&self, shot: &Shot) -> Option<[u32; 2]> {
        match (shot, self.width) {
            (Shot::Element(_), _) | (Shot::Visible, Some(_)) => None,
            (_, None) => Some(DESKTOP),
            // The panel is taller than the screen of such a device, and some sections follow it.
            (Shot::Full, Some(width)) => Some(match width {
                ..600 => [width, width * 2],
                600..1000 => [width, width * 4 / 3],
                _ => [width, width * 5 / 8],
            }),
        }
    }

    /// How many window points a page's pixel takes.
    fn zoom(&self) -> f32 {
        self.size[0].max(1.) / self.fit().0[0] as f32
    }
}

pub fn is_open(s: &Ink) -> bool {
    s.web.open && !s.at_home
}

/// A web address without what everyone knows.
pub(super) fn short(url: &str) -> &str {
    let url = url.strip_prefix("https://").unwrap_or(url);
    let url = url.strip_prefix("http://").unwrap_or(url);
    url.strip_suffix('/').unwrap_or(url)
}

// Layout

/// How narrow it gets, and how wide the user left it.
pub fn room() -> Right {
    Right {
        least: WIDTH[0],
        saved: prefs().browser_width,
    }
}

/// Whether it covers the canvas.
pub fn is_expanded(s: &Ink) -> bool {
    is_open(s) && s.web.expanded
}

fn limits(s: &Ink) -> (f32, f32) {
    (WIDTH[0], s.place().right_most.clamp(WIDTH[0], WIDTH[1]))
}

fn width(s: &Ink) -> f32 {
    s.place().right_width
}

fn height(s: &Ink) -> f32 {
    let taken = crate::chrome::panel_top() + ink().gutter;
    (s.view.size[1] - taken).max(160.)
}

// Tabs

pub fn toggle(s: &mut Ink, tx: &mut Tx) {
    if is_open(s) {
        close(s, tx);
    } else {
        open(s, tx);
    }
}

pub fn open(s: &mut Ink, tx: &mut Tx) {
    if s.at_home {
        return;
    }
    show(s);
    if s.web.pages.is_empty() {
        new_tab(s, tx);
    }
}

fn show(s: &mut Ink) {
    reveal(s);
    select(s, s.web.at);
}

fn reveal(s: &mut Ink) {
    let before = s.insets();
    s.open = None;
    extensions::close_drawer(s);
    s.web.open = true;
    s.web.hidden = false;
    s.refit_if_needed(before);
}

pub fn close(s: &mut Ink, tx: &mut Tx) {
    s.web.hide();
    s.web.open = false;
    s.web.expanded = false;
    if tx.focused().is_some_and(|id| id.starts_with("web/")) {
        tx.blur();
    }
}

/// Makes room for the inspector.
pub fn put_away(s: &mut Ink) {
    if is_open(s) {
        s.web.hide();
        s.web.open = false;
        s.web.expanded = false;
    }
}

fn new_tab(s: &mut Ink, tx: &mut Tx) {
    add(s, String::new());
    tx.focus_when_shown(ADDRESS, true);
}

/// Adds a tab after the one on screen and shows it.
fn add(s: &mut Ink, url: String) {
    let id = s.web.next();
    let at = (s.web.at + 1).min(s.web.pages.len());
    s.web.pages.insert(
        at,
        Page {
            id,
            url,
            ..Page::default()
        },
    );
    select(s, at);
}

fn select(s: &mut Ink, at: usize) {
    let stamp = s.web.next();
    let ((size, scale), fitted) = (s.web.fit(), s.web.size[0] > 1.);
    let web = &mut s.web;
    web.at = at.min(web.pages.len().saturating_sub(1));
    for (index, page) in web.pages.iter_mut().enumerate() {
        let on = index == web.at;
        if !on {
            page.stop_picking();
            page.send(Action::Release);
            page.pressed = false;
        }
        if on && fitted {
            page.send(Action::Fit(size, scale));
        }
        page.send(Action::Visible(on));
    }
    // The tabs shown longest ago give their memory back.
    let mut running: Vec<_> = web
        .pages
        .iter()
        .filter(|page| page.worker.is_some())
        .map(|page| page.shown)
        .collect();
    running.sort_unstable();
    if running.len() > RUNNING {
        let oldest = running[running.len() - RUNNING];
        for page in &mut web.pages {
            if page.shown < oldest && page.capture.is_none() && page.waiting.is_none() {
                page.worker = None;
            }
        }
    }
    let Some(page) = web.page_mut() else { return };
    page.shown = stamp;
    let address = TextEdit::new(short(&page.url));
    let start = page.worker.is_none() && !page.url.is_empty();
    web.address = address;
    if start {
        run(s);
    }
}

fn close_tab(s: &mut Ink, id: u64, tx: &mut Tx) {
    let Some(index) = s.web.pages.iter().position(|page| page.id == id) else {
        return;
    };
    s.web.pages.remove(index);
    if s.web.pages.is_empty() {
        s.web.at = 0;
        close(s, tx);
        return;
    }
    let at = s.web.at - usize::from(index < s.web.at);
    select(s, at);
}

/// Starts the page on screen, or takes it to its address.
fn run(s: &mut Ink) {
    let link = s.link.clone();
    let (size, scale) = s.web.fit();
    let measured = s.web.size[0] > 1.;
    let Some(page) = s.web.page_mut() else { return };
    page.failure = None;
    page.stop_picking();
    if page.url.is_empty() {
        return;
    }
    page.loading = true;
    if page.worker.is_some() {
        page.send(Action::Navigate(page.url.clone()));
        return;
    }
    // Without a browser the panel offers to download one. Without a size it isn't on screen yet.
    let Some(program) = chromium::program().filter(|_| measured) else {
        return;
    };
    page.epoch = 0;
    page.pixels = None;
    let setup = Setup {
        engine: ENGINE.clone(),
        program,
        url: page.url.clone(),
        size,
        scale,
        dark: theme::is_dark(),
    };
    match Canvas::tab(setup, move || link.wake()) {
        Ok(worker) => page.worker = Some(worker),
        Err(error) => page.failure = Some(error.to_string()),
    }
}

pub(super) fn start_waiting(s: &mut Ink) {
    if s.web.page().is_some_and(|page| page.worker.is_none()) {
        run(s);
    }
}

/// Goes to what the address field says.
fn go(s: &mut Ink, tx: &mut Tx) {
    match destination(&s.web.address.text) {
        Ok(url) => {
            if let Some(page) = s.web.page_mut() {
                let place = |url: &str| url.split('#').next().map(str::to_owned);
                // Another place on the same page keeps them.
                if place(&page.url) != place(&url) {
                    page.title.clear();
                    page.icon = None;
                }
                page.url = url;
                page.waiting = None;
            }
            run(s);
            tx.focus_when_shown(PAGE, false);
        }
        Err(error) => s.fail("That address can’t be opened", error),
    }
}

/// Opens a link, in the tab that already has it if there is one.
pub fn follow(s: &mut Ink, url: &str, tx: &mut Tx) {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        if let Err(error) = tx.open_url(url) {
            s.fail("The link couldn’t be opened", error.to_string());
        }
        return;
    }
    match destination(url) {
        Ok(url) => open_link(s, url),
        Err(error) => s.fail("That address can’t be opened", error),
    }
}

fn open_link(s: &mut Ink, url: String) {
    let same = |page: &Page| short(&page.url) == short(&url);
    let known = s.web.pages.iter().position(same);
    let empty = s.web.page().is_some_and(|page| page.url.is_empty());
    reveal(s);
    match known {
        Some(at) => select(s, at),
        None if empty => {
            if let Some(page) = s.web.page_mut() {
                page.url = url;
            }
            select(s, s.web.at);
        }
        None => add(s, url),
    }
}

/// Opens a link pasted into a message and adds a picture of the page to the draft. The link itself
/// still goes into the message.
pub fn pasted(s: &mut Ink, text: &str) {
    if !prefs().open_links {
        return;
    }
    let Some(url) = chat::links::alone(text).and_then(|url| destination(url).ok()) else {
        return;
    };
    let Some(draft) = s.chat.capture_draft() else {
        return;
    };
    open_link(s, url);
    if let Some(page) = s.web.page_mut() {
        page.waiting = Some(draft);
        if page.ready() && !page.loading {
            picture_waiting(s);
        }
    }
}

// Pictures

fn capture(s: &mut Ink, shot: Shot, canvas: bool, tx: &mut Tx) {
    if canvas {
        if s.finish_drafts() {
            let area = super::place(s);
            take(
                s,
                shot,
                To::Canvas {
                    page: s.page_id.clone(),
                    at: [area.x, area.y],
                },
            );
        }
        return;
    }
    // Shows where the picture will go. The first time, this also starts a conversation.
    chat::leave_teammate(s);
    chat::compose(s, tx);
    if let Some(draft) = s.chat.capture_draft() {
        take(s, shot, To::Chat(draft));
    } else {
        s.fail(
            "There is no chat to send this to",
            t("Add a provider in Chat, or add it to the canvas instead."),
        );
    }
}

fn take(s: &mut Ink, shot: Shot, to: To) {
    let ticket = s.web.next();
    let size = s.web.capture_size(&shot);
    let Some(page) = s.web.page_mut() else { return };
    if !page.ready() || page.capture.is_some() {
        return;
    }
    let full = shot == Shot::Full;
    page.stop_picking();
    page.capture = Some(Capture {
        ticket,
        to,
        full,
        progress: 0.,
    });
    page.send(Action::Capture { ticket, shot, size });
}

fn picture_waiting(s: &mut Ink) {
    let waiting = s
        .web
        .page_mut()
        .filter(|page| page.ready() && page.capture.is_none())
        .and_then(|page| page.waiting.take());
    if let Some(draft) = waiting {
        take(s, Shot::Visible, To::Chat(draft));
    }
}

fn cancel_capture(s: &mut Ink) {
    if let Some(page) = s.web.page_mut() {
        // Retire the ticket even when the worker has already queued the picture.
        page.capture = None;
        if let Some(worker) = &page.worker {
            worker.cancel_capture();
        }
    }
}

/// Imports the chosen element as layers.
fn import(s: &mut Ink) {
    if !s.finish_drafts() {
        return;
    }
    let (ticket, base, page_id) = (s.web.next(), s.revision(), s.page_id.clone());
    let at = super::place(s);
    let Some(page) = s.web.page_mut() else { return };
    let Some(pick) = page.pick.as_ref().filter(|_| page.import.is_none()) else {
        return;
    };
    let element = Some(pick.id.clone());
    page.import = Some(ticket);
    page.send(Action::Import {
        ticket,
        element,
        layers: true,
        page: page_id,
        base,
        at: [at.x, at.y],
        ask: false,
    });
}

// Changes from the pages

fn remember(url: &str) {
    // What follows a question mark can be private.
    let url = url.split(['?', '#']).next().unwrap_or(url).to_owned();
    if prefs().recent_sites.first() == Some(&url) {
        return;
    }
    change(|p| {
        p.recent_sites.retain(|other| *other != url);
        p.recent_sites.insert(0, url);
        p.recent_sites.truncate(RECENT);
    });
}

/// Keeps the pages the size they are shown at.
fn measured(s: &mut Ink, [_, _, w, h]: [f32; 4], tx: &mut Tx) {
    let web = &mut s.web;
    let scale = tx.scale();
    if web.size == [w, h] && web.scale == scale {
        return;
    }
    web.size = [w, h];
    web.scale = scale;
    resize(s);
}

fn resize(s: &mut Ink) {
    let (size, scale) = s.web.fit();
    // The others get it when they are shown.
    if let Some(page) = s.web.page() {
        page.send(Action::Fit(size, scale));
    }
    view::refresh(s);
    let waits = |page: &Page| page.worker.is_none() && page.failure.is_none();
    if s.web.page().is_some_and(waits) {
        run(s);
    }
}

pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    if s.web.pages.is_empty() {
        return s.ext.chromium.transfer.is_some();
    }
    let seen = is_open(s) && !crate::slides::presenting(s);
    let mut changed = false;
    if seen == s.web.hidden {
        s.web.hidden = !seen;
        if let Some(page) = s.web.page() {
            page.send(Action::Visible(seen));
        }
    }
    let typing = tx.focused() == Some(ADDRESS);
    // Most of what a page says only changes the page, and not the window around it.
    let mut window = s.ext.chromium.transfer.is_some();
    for index in 0..s.web.pages.len() {
        let Some(events) = s.web.pages[index].worker.as_ref().map(Canvas::take) else {
            continue;
        };
        for (epoch, event) in events {
            let on = index == s.web.at;
            window |= shows_around(&s.web.pages[index], &event);
            changed |= on;
            if let Event::Copied(text) = event {
                tx.copy(text);
            } else if !apply(s, index, epoch, event, typing) {
                break;
            }
        }
    }
    window || (changed && !view::refresh(s))
}

/// Whether an event changes more than the page itself, such as its tab or a button.
fn shows_around(page: &Page, event: &Event) -> bool {
    match event {
        Event::Frame(..) => page.pixels.is_none() || page.waiting.is_some(),
        Event::Cursor(_) | Event::Copied(_) => false,
        Event::Picked(..) => page.frozen,
        Event::Loading(on) => *on != page.loading || page.waiting.is_some(),
        Event::Route(url) => {
            *url != page.url || page.failure.is_some() || page.pick.is_some() && page.frozen
        }
        Event::About {
            title,
            back,
            forward,
        } => (title, *back, *forward) != (&page.title, page.back, page.forward),
        _ => true,
    }
}

/// False when the tabs changed, so an index no longer says which page it is.
fn apply(s: &mut Ink, index: usize, epoch: u64, event: Event, typing: bool) -> bool {
    let on = index == s.web.at;
    let page = &mut s.web.pages[index];
    match event {
        Event::Location(url) | Event::Route(url) => {
            let moved = short(&page.url) != short(&url);
            page.epoch = epoch;
            page.failure = None;
            page.clear_pick();
            page.url = url;
            if on && !typing {
                s.web.address = TextEdit::new(short(&page.url));
            }
            if moved || prefs().recent_sites.is_empty() {
                remember(&s.web.pages[index].url);
            }
        }
        Event::Loading(loading) => {
            page.loading = loading;
            if !loading && on {
                remember(&s.web.pages[index].url);
                picture_waiting(s);
            }
        }
        Event::About {
            title,
            back,
            forward,
        } => {
            page.title = title;
            page.back = back;
            page.forward = forward;
        }
        Event::Icon(icon) => page.icon = Some(pixels(icon)),
        Event::Frame(image, size) => {
            page.drawn = size;
            page.edge = edge(&image);
            // The same picture with other contents takes its place on the graphics card.
            match &page.pixels {
                Some(pixels) => pixels.set(image.width, image.height, image.rgba),
                None => page.pixels = Some(pixels(image)),
            }
            // A quick page is there before its first picture is.
            if on && !page.loading && page.waiting.is_some() {
                picture_waiting(s);
            }
        }
        Event::Unavailable(message) => {
            page.loading = false;
            page.waiting = None;
            page.epoch = epoch;
            // The first one says more than those that follow.
            page.failure.get_or_insert(message);
        }
        Event::Failed(message) => {
            page.loading = false;
            page.waiting = None;
            page.capture = None;
            page.import = None;
            page.worker = None;
            page.stop_picking();
            page.failure = Some(message);
        }
        Event::Error(message) => {
            page.import = None;
            if page.picking {
                page.clear_pick();
            }
            s.say(t("Browser"), message);
        }
        Event::Picked(ticket, pick) => {
            if ticket == page.ticket && page.picking {
                page.pick = pick;
            }
        }
        Event::Popup(url) => {
            if on && let Ok(url) = destination(&url) {
                add(s, url);
                return false;
            }
        }
        Event::Progress(progress) => {
            if let Some(capture) = &mut page.capture {
                capture.progress = progress;
            }
        }
        Event::Captured(picture) => {
            let ours = page
                .capture
                .take_if(|capture| capture.ticket == picture.ticket);
            let Some(capture) = ours else { return true };
            let name = file_name(&page.url);
            match capture.to {
                To::Chat(draft) => chat::add_picture(s, draft, name, picture.file),
                To::Canvas { page, at } => {
                    if page != s.page_id {
                        s.say(
                            t("Page changed"),
                            t("Capture the page again to add it here."),
                        );
                        return true;
                    }
                    files::place_capture(s, &name, picture.file, picture.width, at);
                }
            }
            if picture.unsettled {
                s.say(
                    t("The page was still loading or moving"),
                    t("Check the picture, or capture it again."),
                );
            }
        }
        Event::NotCaptured(ticket, error) => {
            let ours = page.capture.take_if(|capture| capture.ticket == ticket);
            if ours.is_some() && !error.is_empty() {
                s.fail("The page couldn’t be captured", error);
            }
        }
        Event::Imported(edit) => {
            if page
                .import
                .take_if(|ticket| *ticket == edit.ticket)
                .is_some()
            {
                page.stop_picking();
                super::commit_layers(s, edit);
            }
        }
        Event::Cursor(name) => page.cursor = input::cursor(&name),
        Event::Blocked(_) | Event::Still | Event::Live | Event::Copied(_) => {}
        // Only a page on the canvas rests.
        Event::Rested { .. } | Event::Woke { .. } => {}
    }
    true
}

/// The page's color halfway down its right side, for the room beside it until it fills a wider
/// panel.
fn edge(image: &Image) -> Option<Color> {
    let end = (image.height / 2 + 1) as usize * image.width as usize * 4;
    let [r, g, b, _] = *image.rgba.get(end.checked_sub(4)?..end)? else {
        return None;
    };
    Some(Color::srgb_u8(r, g, b))
}

/// A picture's name for the site it shows.
fn file_name(url: &str) -> String {
    let host = short(url).split(['/', ':', '?', '#']).next().unwrap_or("");
    let host = host.strip_prefix("www.").unwrap_or(host);
    match host {
        "" => "page.png".into(),
        host => format!("{host}.png"),
    }
}
