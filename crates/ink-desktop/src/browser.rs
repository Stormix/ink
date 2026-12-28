//! Pages on the canvas. They belong to a tab and to this computer, never to the design file or to
//! an agent. Each page runs only while someone needs it, as `life` decides.
pub mod chromium;
mod drop;
mod input;
pub mod life;
mod memory;
pub mod panel;
mod store;
mod ui;
pub use input::key;
pub use ui::{controls, dialogs, surface};

use std::collections::BTreeMap;

use crate::{
    geometry::union,
    state::{HUMAN, Ink, new_id},
};
use ink_agent::web::canvas::{Action, Canvas, Edit, Event, Image, Pick, Setup, Shot, Site, Walk};
use ink_model::{Batch, Camera, Command, Kind, Rect};
use life::{Phase, Step};
use rune::{Pixels, TextEdit, Tx};

/// How many pages a design can have on its canvas.
const MOST: usize = 24;
/// How long a page gets to take its picture or to pause before Ink stops waiting for it.
const PATIENCE: f64 = 20.;
/// How many earlier addresses a page remembers for going back after it was unloaded.
const TRAIL: usize = 20;
/// How long after a change the list of pages is written.
const SAVE: f64 = 1.;
/// How long a page that finished loading draws before that becomes its first kept picture.
const SETTLE: f64 = 1.5;

#[derive(Default, PartialEq, Clone, Copy)]
enum Mode {
    #[default]
    Design,
    Selected,
    Interact,
    Pick {
        resume: bool,
    },
}
#[derive(PartialEq, Clone, Copy)]
enum Dialog {
    Open,
    Paste,
    Menu,
    Share,
    /// Asks before unloading a page that holds something typed.
    Unload,
}

/// One page on the canvas.
struct Frame {
    id: String,
    page: String,
    /// The design frame it was opened beside.
    source: Option<String>,
    area: Rect,
    site: Site,
    title: String,
    worker: Option<Canvas>,
    epoch: u64,
    /// The page as it runs, or the picture it rests behind.
    pixels: Option<Pixels>,
    blocked: Vec<String>,
    failure: Option<String>,
    loading: bool,
    life: life::Page,
    /// Where the page was scrolled to, as the page itself describes it.
    place: String,
    /// The addresses before this one, for after the page was unloaded and lost its own.
    back: Vec<String>,
    can_back: bool,
    can_forward: bool,
    /// Someone typed into it since it loaded.
    typed: bool,
    /// How many fields the page says were changed.
    changed: u32,
    /// The picture being taken before it rests, and when that started.
    shot: Option<u64>,
    /// Its scripts are being paused.
    pausing: bool,
    asked: f64,
    /// It was unloaded and has to scroll back once it has loaded again.
    returning: bool,
    /// When what it draws becomes the picture kept for it.
    keep_at: Option<f64>,
    /// The size and sharpness it was last asked to draw at.
    fit: Option<([u32; 2], f32)>,
}

impl Frame {
    fn new(id: String, page: String, area: Rect, site: Site) -> Self {
        Self {
            id,
            page,
            source: None,
            area,
            site,
            title: String::new(),
            worker: None,
            epoch: 0,
            pixels: None,
            blocked: vec![],
            failure: None,
            loading: false,
            life: life::Page::default(),
            place: String::new(),
            back: vec![],
            can_back: false,
            can_forward: false,
            typed: false,
            changed: 0,
            shot: None,
            pausing: false,
            asked: 0.,
            returning: false,
            keep_at: None,
            fit: None,
        }
    }

    fn send(&self, action: Action) {
        if let Some(worker) = &self.worker {
            worker.send(self.epoch, action);
        }
    }

    fn on_page(&self, s: &Ink) -> bool {
        !s.at_home && !crate::slides::presenting(s) && self.page == s.page_id
    }

    fn onscreen(&self, s: &Ink) -> bool {
        if !self.on_page(s) {
            return false;
        }
        let [x, y, w, h] = s.view.rect(self.area);
        let [l, t, r, b] = s.insets();
        x + w > l && y + h > t && x < s.view.size[0] - r && y < s.view.size[1] - b
    }

    /// Runs and shows what it draws, so it can be used.
    fn ready(&self) -> bool {
        self.worker.is_some()
            && self.pixels.is_some()
            && self.failure.is_none()
            && self.life.phase == Phase::Live
    }

    /// Holds something that would be lost with the page.
    fn unsaved(&self) -> bool {
        self.typed || self.changed > 0
    }

    fn size(&self) -> [u32; 2] {
        [self.area.width as u32, self.area.height as u32]
    }

    /// The address without what everyone knows.
    fn label(&self) -> &str {
        panel::short(self.site.url())
    }

    fn navigated(&mut self, generation: u64, url: &str) {
        self.epoch = generation;
        if let Ok(site) = Site::parse(url) {
            self.site = site;
        }
    }

    fn kept(&self) -> store::Frame {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.area;
        store::Frame {
            id: self.id.clone(),
            page: self.page.clone(),
            source: self.source.clone(),
            area: [x, y, width, height],
            url: self.site.url().to_owned(),
            title: self.title.clone(),
            place: self.place.clone(),
            back: self.back.clone(),
        }
    }
}

#[derive(Default)]
pub struct State {
    frames: Vec<Frame>,
    /// The page that is selected, or was last. `mode` is about this one.
    at: usize,
    /// The design whose kept pages were read.
    document: Option<String>,
    /// Where imported layers came from, by layer.
    sources: BTreeMap<String, store::Source>,
    /// When the pages changed without being written yet.
    unsaved_since: Option<f64>,
    restore: Option<Camera>,
    mode: Mode,
    pressed: bool,
    pick: Option<Pick>,
    ticket: u64,
    /// The element is chosen, so moving the pointer doesn't change it.
    held: bool,
    drag: Option<drop::Drag>,
    /// Where the import that is running goes, and what it came from.
    landing: Option<drop::Landing>,
    importing: Option<store::Source>,
    busy: bool,
    import_id: u64,
    review: Option<(Edit, Pixels)>,
    dialog: Option<Dialog>,
    /// The address dialog changes the selected page instead of opening another.
    editing: bool,
    address: TextEdit,
    width: TextEdit,
    input: TextEdit,
    error: String,
    count: u64,
    room: Option<(life::Room, f64)>,
    now: f64,
    /// Device pixels for each point of the window.
    scale: f32,
}

impl State {
    fn frame(&self) -> Option<&Frame> {
        self.frames.get(self.at)
    }

    fn frame_mut(&mut self) -> Option<&mut Frame> {
        self.frames.get_mut(self.at)
    }

    /// The page that is selected, used or picked from.
    fn focused(&self) -> Option<&Frame> {
        self.frame().filter(|_| self.mode != Mode::Design)
    }

    fn is_focused(&self, index: usize) -> bool {
        self.mode != Mode::Design && index == self.at
    }

    fn send(&self, action: Action) {
        if let Some(frame) = self.frame() {
            frame.send(action);
        }
    }

    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    fn touch(&mut self) {
        self.unsaved_since.get_or_insert(self.now);
    }

    fn clear_pick(&mut self) {
        self.ticket += 1;
        self.pick = None;
        self.held = false;
        self.drag = None;
    }

    pub fn leave(&mut self) {
        if self.mode != Mode::Design {
            self.send(Action::Release);
            // Where it was left is worth knowing before anything else happens to the page.
            if self.mode == Mode::Interact && self.frame().is_some_and(Frame::ready) {
                self.send(Action::Rest { freeze: false });
            }
            self.pressed = false;
            self.input = Default::default();
            self.clear_pick();
            self.mode = Mode::Design;
        }
    }

    /// Stops using the selected page and keeps it selected.
    fn settle(&mut self) {
        if self.mode != Mode::Design {
            self.leave();
            self.mode = Mode::Selected;
        }
    }

    /// Another design is on screen now. Nothing plans for these pages until it comes back, so
    /// they pause at once.
    pub fn hide(&mut self) {
        self.leave();
        let now = self.now;
        for frame in &mut self.frames {
            if frame.worker.is_some() && frame.life.phase != Phase::Frozen {
                frame.send(Action::Visible(false));
                frame.send(Action::Rest { freeze: true });
                frame.life.phase = Phase::Frozen;
                frame.life.since = now;
                frame.shot = None;
                frame.pausing = false;
            }
        }
        if self.dialog != Some(Dialog::Open) && self.dialog != Some(Dialog::Paste) {
            self.dismiss();
        }
        self.busy = false;
    }

    fn dismiss(&mut self) {
        self.dialog = None;
        self.review = None;
        self.error.clear();
    }

    /// Closes the pages of a design page that is gone.
    pub fn check_page(&mut self, doc: &ink_model::Document) {
        let known = |frame: &Frame| doc.pages.iter().any(|page| page.id == frame.page);
        if self.frames.iter().all(known) {
            return;
        }
        self.leave();
        if let Some(document) = &self.document {
            for frame in self.frames.iter().filter(|frame| !known(frame)) {
                store::forget_picture(document, &frame.id);
            }
        }
        self.frames.retain(known);
        self.at = 0;
        self.touch();
    }
}

pub fn frame(s: &Ink) -> Option<Rect> {
    (s.shown().node(s.single()?)?.kind == Kind::Frame).then(|| s.bounds(&s.selection))?
}

pub fn offer(s: &mut Ink, text: &str) -> bool {
    let url = text.trim();
    if !s.selection.is_empty()
        || url.contains(char::is_whitespace)
        || !["http://", "https://", "localhost:", "127.0.0.1:", "[::1]:"]
            .iter()
            .any(|prefix| url.starts_with(prefix))
        || Site::parse(url).is_err()
    {
        return false;
    }
    s.browser.leave();
    s.browser.address = TextEdit::new(text);
    s.browser.editing = false;
    s.browser.dialog = Some(Dialog::Paste);
    true
}

/// Asks for the address of another page.
pub fn open(s: &mut Ink, tx: &mut Tx) {
    ask_address(s, false, tx);
}

fn ask_address(s: &mut Ink, editing: bool, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    s.open = None;
    let b = &mut s.browser;
    let address = match b.frame().filter(|_| editing) {
        Some(frame) => frame.site.url().to_owned(),
        None => String::new(),
    };
    if !editing {
        b.leave();
    }
    b.editing = editing;
    b.address = TextEdit::new(address);
    b.dialog = Some(Dialog::Open);
    tx.focus_when_shown("browser/address", true);
}

fn place(s: &Ink) -> Rect {
    if let Some(f) = frame(s) {
        let area = Rect {
            x: f.x + f.width + 64.,
            y: f.y,
            width: f.width.round().clamp(200., 4096.),
            height: f.height.round().clamp(200., 4096.),
        };
        return free_space(s, area);
    }
    let [l, t, r, b] = s.insets();
    let center = s
        .view
        .to_world([(s.view.size[0] + l - r) / 2., (s.view.size[1] + t - b) / 2.]);
    let area = Rect {
        x: center.x - 384.,
        y: center.y - 360.,
        width: 768.,
        height: 720.,
    };
    free_space(s, area)
}

/// Moves an area to the right until it covers neither artwork nor another page.
fn free_space(s: &Ink, mut area: Rect) -> Rect {
    let shown = s.shown();
    let roots = shown.document.roots.iter();
    let mut bounds: Vec<Rect> = roots
        .filter_map(|id| shown.item(id).map(|i| i.bounds))
        .collect();
    let pages = s.browser.frames.iter().filter(|f| f.page == s.page_id);
    bounds.extend(pages.map(|f| f.area));
    bounds.sort_by(|a, b| a.x.total_cmp(&b.x));
    for f in bounds {
        if f.x < area.x + area.width + 32.
            && f.x + f.width > area.x - 32.
            && f.y < area.y + area.height
            && f.y + f.height > area.y
        {
            area.x = f.x + f.width + 64.;
        }
    }
    area
}

fn fit(s: &mut Ink) {
    let Some(frame) = s.browser.frame() else {
        return;
    };
    let mut insets = s.insets();
    insets[1] += 60.;
    insets[3] += 60.;
    let area = frame.area;
    let both = frame
        .source
        .as_ref()
        .and_then(|id| s.shown().item(id))
        .and_then(|item| union([area, item.bounds]))
        .unwrap_or(area);
    s.browser.restore.get_or_insert(s.view.camera);
    s.set_camera(s.view.fit(both, insets, 1.));
}

fn launch(s: &mut Ink, tx: &mut Tx) {
    let site = match Site::parse(&s.browser.address.text) {
        Ok(site) => site,
        Err(e) => {
            s.browser.error = e.to_string();
            return;
        }
    };
    if s.browser.editing && s.browser.frame().is_some() {
        s.browser.dismiss();
        go(s, site);
        tx.blur();
        return;
    }
    if s.browser.frames.len() >= MOST {
        s.browser.error = format!("A design holds up to {MOST} pages. Close one first.");
        return;
    }
    let area = place(s);
    let mut frame = Frame::new(new_id("page"), s.page_id.clone(), area, site);
    frame.source = self::frame(s).and_then(|_| s.single().map(str::to_owned));
    let b = &mut s.browser;
    b.leave();
    b.dismiss();
    b.frames.push(frame);
    b.at = b.frames.len() - 1;
    b.mode = Mode::Selected;
    b.touch();
    start(s, s.browser.at);
    fit(s);
    tx.blur();
}

/// Takes the selected page to another address.
fn go(s: &mut Ink, site: Site) {
    let b = &mut s.browser;
    b.leave();
    b.mode = Mode::Selected;
    b.busy = false;
    let Some(frame) = b.frame_mut() else { return };
    frame.blocked.clear();
    frame.place.clear();
    frame.returning = false;
    let fresh = frame.worker.is_none() || frame.failure.is_some();
    if fresh {
        frame.site = site;
        return start(s, s.browser.at);
    }
    frame.loading = true;
    frame.send(Action::Navigate(site.url().to_owned()));
    b.touch();
}

/// Runs a page that has no browser yet, from its address.
fn start(s: &mut Ink, index: usize) {
    let link = s.link.clone();
    let b = &mut s.browser;
    let (now, scale) = (b.now, b.scale.max(1.));
    let zoom = s.view.camera.zoom;
    let Some(frame) = b.frames.get_mut(index) else {
        return;
    };
    frame.failure = None;
    frame.epoch = 0;
    frame.blocked.clear();
    frame.shot = None;
    frame.pausing = false;
    frame.typed = false;
    frame.changed = 0;
    frame.keep_at = None;
    frame.returning = !frame.place.is_empty();
    frame.life.phase = Phase::Live;
    frame.life.since = now;
    frame.life.wanted = now;
    frame.life.used = now;
    let Some(program) = chromium::program() else {
        frame.failure =
            Some("Open the browser from the globe at the top once, so Ink can download it.".into());
        frame.life.phase = Phase::Unloaded;
        return;
    };
    let sharp = sharpness(zoom * scale);
    frame.fit = Some((frame.size(), sharp));
    frame.loading = true;
    let setup = Setup {
        engine: panel::engine(),
        program,
        url: frame.site.url().to_owned(),
        size: frame.size(),
        scale: sharp,
        dark: false,
    };
    match Canvas::tab(setup, move || link.wake()) {
        Ok(worker) => frame.worker = Some(worker),
        Err(e) => {
            frame.failure = Some(e.to_string());
            frame.life.phase = Phase::Unloaded;
        }
    }
}

/// How sharp a page is drawn for a zoom, in steps, so that zooming doesn't restart its pictures
/// all the time. Never sharper than the browser draws.
fn sharpness(wanted: f32) -> f32 {
    [0.25, 0.35, 0.5, 0.71, 1., 1.41]
        .into_iter()
        .find(|step| *step >= wanted)
        .unwrap_or(2.)
}

fn close(s: &mut Ink, index: usize) {
    let b = &mut s.browser;
    b.leave();
    b.dismiss();
    if index >= b.frames.len() {
        return;
    }
    let frame = b.frames.remove(index);
    if let Some(document) = &b.document {
        store::forget_picture(document, &frame.id);
    }
    b.at = b.at.min(b.frames.len().saturating_sub(1));
    b.busy = false;
    b.touch();
}

/// Gives a page's memory back now. Its picture, address and place stay.
fn unload(s: &mut Ink, index: usize) {
    let b = &mut s.browser;
    if b.is_focused(index) {
        b.leave();
    }
    let now = b.now;
    if let Some(frame) = b.frames.get_mut(index) {
        frame.worker = None;
        frame.shot = None;
        frame.pausing = false;
        frame.loading = false;
        frame.typed = false;
        frame.changed = 0;
        frame.fit = None;
        frame.life.phase = Phase::Unloaded;
        frame.life.since = now;
    }
    b.touch();
}

fn import(s: &mut Ink, layers: bool, ask: bool, drop: Option<drop::Landing>) {
    if s.browser.busy || !s.finish_drafts() {
        return;
    }
    let Some(frame) = s.browser.frame().filter(|frame| frame.on_page(s)) else {
        return;
    };
    let base = s.revision();
    let at = match &drop {
        Some(landing) => [landing.at.x, landing.at.y],
        None => {
            let mut area = frame.area;
            area.x += area.width + 64.;
            if (layers || ask)
                && let Some(pick) = &s.browser.pick
            {
                area.width = pick.width;
                area.height = pick.height;
            }
            let area = free_space(s, area);
            [area.x, area.y]
        }
    };
    let b = &mut s.browser;
    let Some(frame) = b.frames.get(b.at) else {
        return;
    };
    if frame
        .worker
        .as_ref()
        .is_none_or(|w| w.generation() != frame.epoch)
    {
        return;
    }
    let element = if layers || ask {
        let Some(pick) = &b.pick else { return };
        Some(pick.id.clone())
    } else {
        None
    };
    b.importing = b
        .pick
        .as_ref()
        .filter(|_| layers)
        .map(|pick| store::Source {
            url: frame.site.url().to_owned(),
            selector: pick.selector.clone(),
            width: frame.area.width as u32,
        });
    b.landing = drop;
    b.busy = true;
    b.import_id += 1;
    frame.send(Action::Import {
        ticket: b.import_id,
        element,
        layers,
        page: frame.page.clone(),
        base,
        at,
        ask,
    });
}

fn root_size(edit: &Edit) -> (f32, f32) {
    edit.commands
        .iter()
        .find_map(|command| match command {
            Command::Create { node, .. } if node.id == edit.root => Some((node.width, node.height)),
            _ => None,
        })
        .unwrap_or_default()
}

fn commit(s: &mut Ink, mut edit: Edit, ask: Option<&mut Tx>) {
    let b = &s.browser;
    let current = b.frame().is_some_and(|frame| {
        frame.on_page(s)
            && frame
                .worker
                .as_ref()
                .is_some_and(|w| w.generation() == frame.epoch)
    });
    if !current || edit.page != s.page_id {
        s.say("Page changed", "Pick the element again");
        return;
    }
    let label = if edit.layers {
        "Import web layers"
    } else {
        "Capture viewport"
    };
    let landing = s.browser.landing.take();
    let inside = landing
        .as_ref()
        .and_then(|landing| drop::adopt(s, &mut edit, landing));
    let batch = Batch {
        author: HUMAN.into(),
        request_id: new_id("browser"),
        base_revision: edit.base,
        label: label.into(),
        commands: edit.commands,
    };
    let area = s.browser.frame().map(|frame| frame.area);
    if s.apply_current(&edit.page, batch, None) {
        if let Some(source) = s.browser.importing.take().filter(|_| edit.layers) {
            s.browser.sources.insert(edit.root.clone(), source);
            s.browser.touch();
        }
        s.browser.leave();
        s.select(vec![edit.root]);
        if let Some(tx) = ask {
            crate::chat::ask(s, tx);
        }
        if let Some(r) = s.bounds(&s.selection) {
            let [x, y, w, h] = s.view.rect(r);
            let [l, t, right, bottom] = s.insets();
            if x + w < l || y + h < t || x > s.view.size[0] - right || y > s.view.size[1] - bottom {
                let mut insets = s.insets();
                insets[1] += 60.;
                insets[2] += 36.;
                insets[3] += 60.;
                let area = area.and_then(|area| union([area, r])).unwrap_or(r);
                s.set_camera(s.view.fit(area, insets, s.view.camera.zoom));
            }
        }
        if edit.layers {
            let counts = format!("{} rasterized, {} omitted", edit.pictures, edit.omitted);
            match inside {
                Some(name) => s.say(format!("Imported into {name}"), counts),
                None => s.say("Imported web layers", counts),
            }
        }
    }
}

/// Adds layers that were imported in the panel.
fn commit_layers(s: &mut Ink, edit: Edit) {
    if edit.page != s.page_id {
        s.say("Page changed", "Pick the element again");
        return;
    }
    let batch = Batch {
        author: HUMAN.into(),
        request_id: new_id("browser"),
        base_revision: edit.base,
        label: "Import web layers".into(),
        commands: edit.commands,
    };
    if s.apply_current(&edit.page, batch, None) {
        s.select(vec![edit.root]);
        if let Some(area) = s.bounds(&s.selection) {
            s.set_camera(s.view.fit(area, s.insets(), 1.));
        }
        s.say(
            "Imported web layers",
            format!("{} rasterized, {} omitted", edit.pictures, edit.omitted),
        );
    }
}

fn pixels(image: Image) -> Pixels {
    Pixels::from_rgba(image.width, image.height, image.rgba)
}

/// Reads the pages that were kept for the design on screen. They start unloaded, with their
/// pictures, and nothing loads until someone selects one.
fn load(s: &mut Ink) {
    if s.browser.document.as_deref() == Some(s.full().id.as_str()) {
        return;
    }
    let document = s.full().id.clone();
    let kept = store::open(&document);
    let known = |layer: &String| s.full().nodes.contains_key(layer);
    let sources = kept.sources.into_iter().filter(|(layer, _)| known(layer));
    let sources: BTreeMap<_, _> = sources.collect();
    let pages = |frame: &store::Frame| s.full().pages.iter().any(|page| page.id == frame.page);
    let frames: Vec<Frame> = kept
        .frames
        .into_iter()
        .filter(pages)
        .filter_map(|kept| {
            let [x, y, width, height] = kept.area;
            let area = Rect {
                x,
                y,
                width,
                height,
            };
            let mut frame = Frame::new(kept.id, kept.page, area, Site::parse(&kept.url).ok()?);
            frame.source = kept.source;
            frame.title = kept.title;
            frame.place = kept.place;
            frame.back = kept.back;
            Some(frame)
        })
        .take(MOST)
        .collect();
    let ids: Vec<String> = frames.iter().map(|frame| frame.id.clone()).collect();
    let b = &mut s.browser;
    *b = State {
        frames,
        sources,
        now: b.now,
        scale: b.scale,
        document: Some(document.clone()),
        ..State::default()
    };
    if ids.is_empty() {
        return;
    }
    // Reading and shrinking the pictures takes a moment, so the window doesn't wait for them.
    let from = document.clone();
    s.link.run(
        move || {
            let read = |id: &String| {
                let file = store::read_picture(&from, id)?;
                Some((id.clone(), ink_agent::web::canvas::picture(&file, 1440)?))
            };
            ids.iter().filter_map(read).collect::<Vec<_>>()
        },
        move |s, pictures, _| {
            let b = &mut s.browser;
            if b.document.as_ref() != Some(&document) {
                return;
            }
            for (id, image) in pictures {
                let unloaded = |frame: &&mut Frame| frame.id == id && frame.pixels.is_none();
                if let Some(frame) = b.frames.iter_mut().find(unloaded) {
                    frame.pixels = Some(pixels(image));
                }
            }
            crate::chrome::refresh_canvas(s);
        },
    );
}

/// Writes the pages a moment after they changed.
fn save(s: &mut Ink) {
    let b = &mut s.browser;
    let due = b.unsaved_since.is_some_and(|since| b.now - since >= SAVE);
    let Some(document) = b.document.as_ref().filter(|_| due) else {
        return;
    };
    b.unsaved_since = None;
    let kept = store::Kept {
        frames: b.frames.iter().map(Frame::kept).collect(),
        sources: b.sources.clone(),
    };
    store::save(document, &kept);
}

/// Keeps what a page draws now as the picture shown the next time the design opens.
fn keep_picture(s: &Ink, frame: &Frame) {
    let (Some(document), Some(pixels)) = (s.browser.document.clone(), frame.pixels.clone()) else {
        return;
    };
    let id = frame.id.clone();
    s.link.run(
        move || {
            if let Ok(file) = pixels.to_png() {
                store::save_picture(&document, &id, file);
            }
        },
        |_, (), _| {},
    );
}

/// The memory the computer has left, looked up every few seconds.
fn room(b: &mut State) -> life::Room {
    if let Some((room, at)) = b.room
        && b.now - at < 3.
    {
        return room;
    }
    let room = match forced_room() {
        Some(room) => room,
        None => life::Room::of(memory::free()),
    };
    b.room = Some((room, b.now));
    room
}

/// `INK_BROWSER_ROOM=live,resting` sets how many pages run and rest, to try this out.
fn forced_room() -> Option<life::Room> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let text = std::env::var("INK_BROWSER_ROOM").ok()?;
    let (live, resting) = text.split_once(',')?;
    Some(life::Room {
        live: live.trim().parse().ok()?,
        resting: resting.trim().parse().ok()?,
        tight: false,
    })
}

/// `INK_BROWSER_LIFE=off` keeps every page running, to measure what resting saves.
fn never_rests() -> bool {
    static OFF: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        cfg!(debug_assertions) && std::env::var("INK_BROWSER_LIFE").is_ok_and(|life| life == "off")
    });
    *OFF
}

/// Moves every page to the phase it should have by now.
fn pace(s: &mut Ink) -> bool {
    let now = s.browser.now;
    let room = room(&mut s.browser);
    let zoom = s.view.camera.zoom;
    let sharp = sharpness(zoom * s.browser.scale.max(1.));
    let working = s.browser.busy || s.browser.dialog == Some(Dialog::Share);
    let facts: Vec<(bool, bool)> = (0..s.browser.frames.len())
        .map(|index| {
            let frame = &s.browser.frames[index];
            let active = s.browser.is_focused(index)
                || (working && index == s.browser.at)
                || (never_rests() && frame.worker.is_some());
            let readable = frame.area.width * zoom >= life::READABLE;
            (active, frame.onscreen(s) && readable)
        })
        .collect();
    let b = &mut s.browser;
    let mut pages: Vec<life::Page> = b
        .frames
        .iter()
        .zip(&facts)
        .map(|(frame, (active, seen))| life::Page {
            active: *active,
            seen: *seen,
            unsaved: frame.unsaved(),
            // A page that couldn't start waits for its user to try again.
            busy: frame.shot.is_some()
                || frame.pausing
                || (frame.failure.is_some() && frame.worker.is_none()),
            ..frame.life
        })
        .collect();
    let steps = life::plan(&mut pages, room, now);
    let mut changed = false;
    for (index, (page, step)) in pages.into_iter().zip(steps).enumerate() {
        let frame = &mut s.browser.frames[index];
        frame.life = page;
        // A page that never answers doesn't keep the others waiting for its memory.
        if (frame.shot.is_some() || frame.pausing) && now - frame.asked > PATIENCE {
            let paused = std::mem::take(&mut frame.pausing);
            frame.shot = None;
            if paused {
                frame.life.phase = Phase::Frozen;
            } else {
                frame.send(Action::Visible(false));
                frame.life.phase = Phase::Still;
            }
            frame.life.since = now;
            changed = true;
            continue;
        }
        match step {
            Step::Stay => {
                if frame.life.phase == Phase::Live
                    && frame.worker.is_some()
                    && frame.fit != Some((frame.size(), sharp))
                {
                    frame.fit = Some((frame.size(), sharp));
                    frame.send(Action::Fit(frame.size(), sharp));
                }
                continue;
            }
            Step::Wake => match frame.life.phase {
                Phase::Unloaded => start(s, index),
                phase => {
                    if phase == Phase::Frozen {
                        frame.send(Action::Wake { place: None });
                    }
                    frame.fit = Some((frame.size(), sharp));
                    frame.send(Action::Fit(frame.size(), sharp));
                    frame.send(Action::Visible(true));
                    frame.life.phase = Phase::Live;
                    frame.life.since = now;
                }
            },
            Step::Rest if frame.ready() && !frame.loading => {
                let ticket = s.browser.next();
                let frame = &mut s.browser.frames[index];
                frame.shot = Some(ticket);
                frame.asked = now;
                frame.send(Action::Capture {
                    ticket,
                    shot: Shot::Visible,
                    size: None,
                });
            }
            Step::Rest => {
                frame.send(Action::Visible(false));
                frame.send(Action::Rest { freeze: false });
                frame.life.phase = Phase::Still;
                frame.life.since = now;
            }
            Step::Freeze => {
                frame.pausing = true;
                frame.asked = now;
                frame.send(Action::Rest { freeze: true });
            }
            Step::Unload => unload(s, index),
        }
        changed = true;
    }
    changed
}

/// The page has its picture, or will not get one, and rests behind what it shows now.
fn rested(s: &mut Ink, index: usize, file: Option<Vec<u8>>) {
    let now = s.browser.now;
    let document = s.browser.document.clone();
    let frame = &mut s.browser.frames[index];
    frame.shot = None;
    frame.keep_at = None;
    let id = frame.id.clone();
    // Someone came back to it while the picture was taken.
    let resting = !s.browser.is_focused(index);
    let frame = &mut s.browser.frames[index];
    if resting {
        frame.send(Action::Visible(false));
        frame.send(Action::Rest { freeze: false });
        frame.life.phase = Phase::Still;
        frame.life.since = now;
    }
    let Some(file) = file else {
        if let Some(frame) = s.browser.frames.get(index) {
            keep_picture(s, frame);
        }
        return;
    };
    let width = frame.area.width as u32;
    s.link.run(
        move || {
            let image = ink_agent::web::canvas::picture(&file, width);
            if let Some(document) = &document {
                store::save_picture(document, &id, file);
            }
            (id, image)
        },
        |s, (id, image), _| {
            let still = |frame: &&mut Frame| frame.id == id && frame.life.phase != Phase::Live;
            if let (Some(frame), Some(image)) = (s.browser.frames.iter_mut().find(still), image) {
                frame.pixels = Some(pixels(image));
                crate::chrome::refresh_canvas(s);
            }
        },
    );
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    s.browser.now = now;
    s.browser.scale = tx.scale();
    load(s);
    if s.browser.frames.is_empty() {
        save(s);
        return false;
    }
    let doc = s.full().clone();
    s.browser.check_page(&doc);
    if s.confirm.is_some()
        || s.chat.is_viewing()
        || crate::settings::is_open(s)
        || crate::shapes::icons_open(s)
        || s.open.is_some()
        || !s.browser.frame().is_some_and(|frame| frame.onscreen(s))
    {
        s.browser.leave();
    }
    let mut changed = false;
    let mut only_pictures = true;
    for index in 0..s.browser.frames.len() {
        let Some(worker) = &s.browser.frames[index].worker else {
            continue;
        };
        for (generation, event) in worker.take() {
            let frame = &s.browser.frames[index];
            if frame
                .worker
                .as_ref()
                .is_none_or(|w| generation != w.generation())
            {
                continue;
            }
            only_pictures &= matches!(event, Event::Frame(..));
            changed |= apply(s, index, generation, event, tx);
        }
    }
    if pace(s) {
        changed = true;
        only_pictures = false;
    }
    save(s);
    changed && !(only_pictures && crate::chrome::refresh_canvas(s))
}

/// What a page says. True when it changes what is on screen.
fn apply(s: &mut Ink, index: usize, generation: u64, event: Event, tx: &mut Tx) -> bool {
    let now = s.browser.now;
    let focused = s.browser.is_focused(index);
    let current = index == s.browser.at;
    let on_page = s.browser.frames[index].on_page(s);
    let b = &mut s.browser;
    let frame = &mut b.frames[index];
    match event {
        Event::Route(url) => {
            frame.navigated(generation, &url);
            if current {
                b.clear_pick();
                b.busy = false;
                if b.dialog == Some(Dialog::Share) {
                    b.dismiss();
                }
            }
            b.touch();
        }
        Event::Location(url) => {
            let before = frame.site.url().to_owned();
            frame.navigated(generation, &url);
            if frame.back.last().map(String::as_str) == Some(frame.site.url()) {
                frame.back.pop();
            } else if before != frame.site.url() {
                frame.back.push(before);
                let extra = frame.back.len().saturating_sub(TRAIL);
                frame.back.drain(..extra);
            }
            // A new document starts with nothing typed and at its top.
            frame.typed = false;
            frame.changed = 0;
            if !frame.returning {
                frame.place.clear();
            }
            frame.failure = None;
            if current {
                // The page that was pressed or picked from is gone. The frame is still the one in use.
                b.settle();
                b.busy = false;
                if b.dialog == Some(Dialog::Share) {
                    b.dismiss();
                }
            }
            b.touch();
        }
        Event::Loading(on) => {
            frame.loading = on;
            if !on {
                frame.keep_at = Some(now + SETTLE);
                if std::mem::take(&mut frame.returning) && !frame.place.is_empty() {
                    let place = Some(frame.place.clone());
                    frame.send(Action::Wake { place });
                }
            }
        }
        Event::About {
            title,
            back,
            forward,
        } => {
            frame.title = title;
            frame.can_back = back;
            frame.can_forward = forward;
            b.touch();
        }
        Event::Blocked(urls) => {
            for url in urls {
                if frame.blocked.len() < 20 && !frame.blocked.contains(&url) {
                    frame.blocked.push(url);
                }
            }
        }
        Event::Error(e) => {
            if current {
                b.busy = false;
                if matches!(b.mode, Mode::Pick { .. }) {
                    b.clear_pick();
                }
            }
            s.say("Browser", e);
        }
        Event::Failed(e) => {
            frame.worker = None;
            frame.failure = Some(e);
            frame.loading = false;
            frame.shot = None;
            frame.pausing = false;
            frame.life.phase = Phase::Unloaded;
            frame.life.since = now;
            if current {
                b.leave();
                b.busy = false;
                if b.dialog == Some(Dialog::Share) {
                    b.dismiss();
                }
            }
        }
        Event::Unavailable(e) => {
            frame.loading = false;
            frame.returning = false;
            frame.failure.get_or_insert(e);
        }
        Event::Frame(image, size) => {
            if frame.life.phase != Phase::Live || size != frame.size() {
                return false;
            }
            // The same picture with other contents takes its place on the graphics card.
            match &frame.pixels {
                Some(pixels) => pixels.set(image.width, image.height, image.rgba),
                None => frame.pixels = Some(pixels(image)),
            }
            if frame.keep_at.is_some_and(|at| now >= at) && !frame.loading {
                frame.keep_at = None;
                let frame = &s.browser.frames[index];
                keep_picture(s, frame);
            }
        }
        Event::Captured(picture) => {
            if frame.shot != Some(picture.ticket) {
                return false;
            }
            rested(s, index, Some(picture.file));
        }
        Event::NotCaptured(ticket, _) => {
            if frame.shot != Some(ticket) {
                return false;
            }
            rested(s, index, None);
        }
        Event::Rested {
            place,
            unsaved,
            frozen,
        } => {
            if !place.is_empty() {
                frame.place = place;
                frame.changed = unsaved;
            }
            if frozen && std::mem::take(&mut frame.pausing) {
                frame.life.phase = Phase::Frozen;
                frame.life.since = now;
            }
            b.touch();
        }
        Event::Woke { returned } => {
            if returned == Some(false) {
                s.say(
                    "The page is not where you left it",
                    "It is shorter than before, so Ink scrolled as far as it goes.",
                );
            }
        }
        Event::Picked(ticket, pick) => {
            if !focused || ticket != b.ticket {
                return false;
            }
            b.pick = pick;
            if let Some(landing) = b.drag.as_mut().and_then(drop::Drag::dropped) {
                b.drag = None;
                import(s, true, false, Some(landing));
            }
        }
        Event::Imported(mut edit) => {
            if !current || edit.ticket != b.import_id || !std::mem::take(&mut b.busy) || !on_page {
                return false;
            }
            if let Some(preview) = edit.preview.take() {
                b.leave();
                b.review = Some((edit, pixels(preview)));
                b.dialog = Some(Dialog::Share);
                tx.blur();
            } else {
                commit(s, edit, None);
            }
        }
        Event::Copied(text) => tx.copy(text),
        // Only a tab of the panel has these.
        _ => return false,
    }
    true
}
