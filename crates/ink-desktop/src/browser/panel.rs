//! Websites beside the design. The pages belong to a design's tab while it is open, and are never
//! saved with it.

mod input;
mod view;

use std::sync::LazyLock;

use ink_agent::web::canvas::{Action, Canvas, Engine, Event, Image, Shot, destination};
use ink_agent::web::chat::{Browser, OpenPage};
use rune::{Color, TextEdit, Tx};

use super::{
    hand::Hand,
    page::{self, Capture, Facts, Heard, To},
    rules::{self, short},
};
use crate::{
    chat::{
        self,
        place::{self, Right},
    },
    extensions,
    settings::{change, prefs, t},
    state::Ink,
};

pub use input::key;
pub(crate) use view::download;
pub use view::{build, button, refresh};

pub const WIDTH: [f32; 2] = [place::BROWSER, 1400.];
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

#[derive(Default)]
struct Page {
    id: u64,
    facts: Facts,
    /// The color at the edge of its picture.
    edge: Option<Color>,
    picking: bool,
    hand: Hand,
    /// Someone typed into it since it loaded, so it keeps its memory.
    typed: bool,
    capture: Option<Capture>,
    /// The draft that gets a picture once the page is there.
    waiting: Option<u64>,
    opening: Vec<OpenPage>,
    import: Option<u64>,
    /// Counts up, so the largest was shown last.
    shown: u64,
}

impl Page {
    fn answer_chat(&mut self) {
        self.opening.retain(OpenPage::pending);
        if self.opening.is_empty() {
            return;
        }
        if self.facts.failure.is_some() {
            for request in self.opening.drain(..) {
                request.failed("Ink couldn’t load the page. Check its address and try again.");
            }
        } else if !self.facts.loading
            && let Some(page) = self.facts.share()
        {
            for request in self.opening.drain(..) {
                request.loaded(page.clone());
            }
        }
    }

    fn stop_picking(&mut self) {
        self.hand.clear();
        self.picking = false;
    }

    fn ready(&self) -> bool {
        self.facts.ready()
    }

    fn name(&self) -> &str {
        match self.facts.title.trim() {
            "" if self.facts.url.is_empty() => t("New tab"),
            "" => short(&self.facts.url),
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
            page.picking = false;
            page.hand.release(&page.facts);
            page.facts.send(Action::Visible(false));
        }
        self.hidden = true;
    }

    /// The page's size in its own pixels, and how many device pixels each gets.
    fn fit(&self) -> ([u32; 2], f32) {
        let [w, h] = self.size.map(|side| side.max(1.));
        let width = self.width.map_or(w, |width| width as f32);
        let size = [width, width * h / w]
            .map(|side| (side.round() as u32).clamp(rules::NARROWEST, rules::WIDEST));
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
            facts: Facts::new(url),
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
            page.picking = false;
            page.hand.release(&page.facts);
        }
        if on && fitted {
            page.facts.send(Action::Fit(size, scale));
        }
        page.facts.send(Action::Visible(on));
    }
    // The tabs shown longest ago give their memory back.
    let mut running: Vec<_> = web
        .pages
        .iter()
        .filter(|page| page.facts.worker.is_some())
        .map(|page| page.shown)
        .collect();
    running.sort_unstable();
    if running.len() > RUNNING {
        let oldest = running[running.len() - RUNNING];
        for page in &mut web.pages {
            let busy = page.capture.is_some() || page.waiting.is_some() || !page.opening.is_empty();
            // What someone typed is worth more than the memory it takes.
            if page.shown < oldest && !busy && !page.typed {
                page.facts.unload();
            }
        }
    }
    let Some(page) = web.page_mut() else { return };
    page.shown = stamp;
    let address = TextEdit::new(short(&page.facts.url));
    let start = page.facts.worker.is_none() && !page.facts.url.is_empty();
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
    page.facts.failure = None;
    page.stop_picking();
    if page.facts.url.is_empty() || page.facts.navigate(page.facts.url.clone()) {
        return;
    }
    // Without a browser the panel offers to download one. Without a size it isn't on screen yet.
    if measured && page.facts.start(size, scale, link) {
        page.facts.pixels = None;
    }
}

pub(super) fn start_waiting(s: &mut Ink) {
    if s.web.page().is_some_and(|page| page.facts.worker.is_none()) {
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
                if place(&page.facts.url) != place(&url) {
                    page.facts.title.clear();
                    page.facts.icon = None;
                }
                page.facts.url = url;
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

pub(crate) fn for_chat(s: &Ink, text: &str) -> Option<Browser> {
    let links: Vec<_> = chat::links::mentioned(text).map(str::to_owned).collect();
    if links.is_empty() {
        return None;
    }
    let current = s
        .web
        .page()
        .filter(|page| is_open(s) && !s.web.hidden && !page.facts.loading)
        .and_then(|page| page.facts.share())
        .filter(|page| links.iter().any(|url| page.matches(url)));
    let tab = s.tab_id;
    let link = s.link.clone();
    Some(Browser::new(links, current, move |request| {
        link.post(Box::new(move |s, _| {
            if !request.pending() {
                return;
            }
            if s.tab_id != tab || s.at_home || crate::slides::presenting(s) {
                request.failed("Return to the design that started this chat and try again.");
                return;
            }
            if super::chromium::program().is_none() {
                request.failed("Open Ink’s browser panel to install Chromium first.");
                return;
            }
            let known =
                s.web.pages.iter().position(|page| {
                    page.facts.failure.is_none() && request.matches(&page.facts.url)
                });
            show_link(s, request.url().to_owned(), known);
            if let Some(page) = s.web.page_mut() {
                page.opening.push(request);
                page.answer_chat();
            }
        }));
    }))
}

fn open_link(s: &mut Ink, url: String) {
    let same = |page: &Page| short(&page.facts.url) == short(&url);
    let known = s.web.pages.iter().position(same);
    show_link(s, url, known);
}

fn show_link(s: &mut Ink, url: String, known: Option<usize>) {
    let empty = s.web.page().is_some_and(|page| page.facts.url.is_empty());
    reveal(s);
    match known {
        Some(at) => select(s, at),
        None if empty => {
            if let Some(page) = s.web.page_mut() {
                page.facts.url = url;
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
        if page.ready() && !page.facts.loading {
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
                    reveal: true,
                },
            );
        }
        return;
    }
    if let Some(draft) = page::chat_draft(s, tx) {
        take(s, shot, To::Chat(draft));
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
    page.facts.send(Action::Capture { ticket, shot, size });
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
        if let Some(worker) = &page.facts.worker {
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
    let Some(pick) = page.hand.pick.as_ref().filter(|_| page.import.is_none()) else {
        return;
    };
    let element = Some(pick.id.clone());
    page.import = Some(ticket);
    page.facts.send(Action::Import {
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

pub(super) fn remember(url: &str) {
    let url = rules::public(url).to_owned();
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
        page.facts.send(Action::Fit(size, scale));
    }
    view::refresh(s);
    let waits = |page: &Page| page.facts.worker.is_none() && page.facts.failure.is_none();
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
            page.facts.send(Action::Visible(seen));
        }
    }
    let typing = tx.focused() == Some(ADDRESS);
    // Most of what a page says only changes the page, and not the window around it.
    let mut window = s.ext.chromium.transfer.is_some();
    for index in 0..s.web.pages.len() {
        let events = s.web.pages[index]
            .facts
            .worker
            .as_ref()
            .map(Canvas::take)
            .unwrap_or_default();
        for (epoch, event) in events {
            let on = index == s.web.at;
            window |= shows_around(&s.web.pages[index], &event);
            changed |= on;
            if !apply(s, index, epoch, event, typing, tx) {
                break;
            }
        }
        s.web.pages[index].answer_chat();
    }
    window || (changed && !view::refresh(s))
}

/// Whether an event changes more than the page itself, such as its tab or a button.
fn shows_around(page: &Page, event: &Event) -> bool {
    match event {
        Event::Frame(..) => page.facts.pixels.is_none() || page.waiting.is_some(),
        Event::Cursor(_) | Event::Copied(_) => false,
        Event::Picked(..) => page.hand.held,
        Event::Loading(on) => *on != page.facts.loading || page.waiting.is_some(),
        Event::Route(url) => {
            *url != page.facts.url
                || page.facts.failure.is_some()
                || page.hand.pick.is_some() && page.hand.held
        }
        Event::About {
            title,
            back,
            forward,
        } => {
            (title, *back, *forward)
                != (
                    &page.facts.title,
                    page.facts.can_back,
                    page.facts.can_forward,
                )
        }
        _ => true,
    }
}

/// False when the tabs changed, so an index no longer says which page it is.
fn apply(s: &mut Ink, index: usize, epoch: u64, event: Event, typing: bool, tx: &mut Tx) -> bool {
    let on = index == s.web.at;
    let page = &mut s.web.pages[index];
    match page.facts.hear(epoch, event) {
        Heard::Quiet | Heard::Around => {}
        Heard::Moved { from, document } => {
            page.hand.clear();
            // A new document starts with nothing typed.
            page.typed &= !document;
            let moved = short(&from) != short(&page.facts.url);
            if on && !typing {
                s.web.address = TextEdit::new(short(&page.facts.url));
            }
            if moved || prefs().recent_sites.is_empty() {
                remember(&s.web.pages[index].facts.url);
            }
        }
        Heard::Loading(loading) => {
            if !loading && on {
                remember(&s.web.pages[index].facts.url);
                picture_waiting(s);
            }
        }
        Heard::Drew(image, size) => {
            page.edge = edge(&image);
            page.facts.draw(image, size);
            // A quick page is there before its first picture is.
            if on && !page.facts.loading && page.waiting.is_some() {
                picture_waiting(s);
            }
        }
        Heard::Unavailable => page.waiting = None,
        Heard::Failed => {
            page.typed = false;
            page.waiting = None;
            page.capture = None;
            page.import = None;
            page.stop_picking();
        }
        Heard::Error(message) => {
            page.import = None;
            if page.picking {
                page.hand.clear();
            }
            s.say(t("Browser"), message);
        }
        Heard::Picked(ticket, pick) => {
            if ticket == page.hand.ticket && page.picking {
                page.hand.pick = pick;
            }
        }
        Heard::Popup(url) => {
            if on && let Ok(url) = destination(&url) {
                add(s, url);
                return false;
            }
        }
        Heard::Progress(progress) => {
            if let Some(capture) = &mut page.capture {
                capture.progress = progress;
            }
        }
        Heard::Captured(picture) => {
            let ours = page
                .capture
                .take_if(|capture| capture.ticket == picture.ticket);
            let Some(capture) = ours else { return true };
            let url = page.facts.url.clone();
            page::deliver(s, capture.to, &url, picture);
        }
        Heard::NotCaptured(ticket, error) => {
            let ours = page.capture.take_if(|capture| capture.ticket == ticket);
            if ours.is_some() && !error.is_empty() {
                s.fail("The page couldn’t be captured", error);
            }
        }
        Heard::Imported(edit) => {
            if page
                .import
                .take_if(|ticket| *ticket == edit.ticket)
                .is_some()
            {
                page.stop_picking();
                super::commit_layers(s, edit);
            }
        }
        Heard::Copied(text) => tx.copy(text),
        // Only a page on the canvas rests.
        Heard::Rested { .. } | Heard::Woke(_) => {}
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
