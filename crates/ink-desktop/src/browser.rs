//! A browser belongs to a tab, never to its document or to an agent.
pub mod chromium;
mod input;
pub mod panel;
mod ui;
pub use input::key;
pub use ui::{controls, dialogs, surface};

use crate::{
    geometry::union,
    state::{HUMAN, Ink, new_id},
};
use ink_agent::web::canvas::{Action, Canvas, Edit, Event, Image, Pick, Site};
use ink_model::{Batch, Camera, Command, Kind, Rect};
use rune::{Pixels, TextEdit, Tx};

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
}

#[derive(Default)]
pub struct State {
    page: String,
    source: Option<String>,
    area: Rect,
    restore: Option<Camera>,
    site: Option<Site>,
    worker: Option<Canvas>,
    epoch: u64,
    visible: bool,
    pixels: Option<Pixels>,
    blocked: Vec<String>,
    failure: Option<String>,
    still: bool,
    mode: Mode,
    pressed: bool,
    pick: Option<Pick>,
    ticket: u64,
    frozen: bool,
    drop_at: Option<[f32; 2]>,
    busy: bool,
    import_id: u64,
    review: Option<(Edit, Pixels)>,
    dialog: Option<Dialog>,
    address: TextEdit,
    width: TextEdit,
    input: TextEdit,
    error: String,
}

impl State {
    fn send(&self, action: Action) {
        if let Some(worker) = &self.worker {
            worker.send(self.epoch, action);
        }
    }
    fn clear_pick(&mut self) {
        self.ticket += 1;
        self.pick = None;
        self.frozen = false;
        self.drop_at = None;
    }
    pub fn leave(&mut self) {
        if self.mode != Mode::Design {
            self.send(Action::Release);
            self.pressed = false;
            self.input = Default::default();
            self.clear_pick();
            self.mode = Mode::Design;
        }
    }
    pub fn hide(&mut self) {
        self.leave();
        if self.visible {
            self.send(Action::Visible(false));
            self.visible = false;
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
    fn on_page(&self, s: &Ink) -> bool {
        !s.at_home && !crate::slides::presenting(s) && self.site.is_some() && self.page == s.page_id
    }
    fn onscreen(&self, s: &Ink) -> bool {
        if !self.on_page(s) {
            return false;
        }
        let [x, y, w, h] = s.view.rect(self.area);
        let [l, t, r, b] = s.insets();
        x + w > l && y + h > t && x < s.view.size[0] - r && y < s.view.size[1] - b
    }
    pub fn check_page(&mut self, doc: &ink_model::Document) {
        if self.site.is_some() && !doc.pages.iter().any(|page| page.id == self.page) {
            *self = Self::default();
        }
    }
    fn navigated(&mut self, generation: u64, url: &str) {
        self.busy = false;
        if self.dialog == Some(Dialog::Share) {
            self.dismiss();
        }
        self.epoch = generation;
        if let Ok(site) = Site::parse(url) {
            self.site = Some(site);
        }
    }

    fn ready(&self) -> bool {
        self.pixels.is_some() && !self.still && self.failure.is_none()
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
    s.browser.dialog = Some(Dialog::Paste);
    true
}

pub fn open(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    s.open = None;
    s.browser.leave();
    s.browser.address = TextEdit::new(s.browser.site.as_ref().map_or("", Site::url));
    s.browser.dialog = Some(Dialog::Open);
    tx.focus_when_shown("browser/address", true);
}

fn place(s: &Ink) -> Rect {
    if let Some(f) = frame(s) {
        return Rect {
            x: f.x + f.width + 64.,
            y: f.y,
            width: f.width.round().clamp(200., 4096.),
            height: f.height.round().clamp(200., 4096.),
        };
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

fn free_space(s: &Ink, mut area: Rect) -> Rect {
    let mut bounds = s
        .shown()
        .document
        .roots
        .iter()
        .filter_map(|id| s.shown().item(id).map(|i| i.bounds))
        .collect::<Vec<_>>();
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
    let mut insets = s.insets();
    insets[1] += 60.;
    insets[3] += 60.;
    let area = s.browser.area;
    let both = s
        .browser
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
    let area = place(s);
    s.browser = State {
        page: s.page_id.clone(),
        source: frame(s).and_then(|_| s.single().map(str::to_owned)),
        area,
        site: Some(site),
        ..Default::default()
    };
    start(s);
    fit(s);
    tx.blur();
}

fn start(s: &mut Ink) {
    let link = s.link.clone();
    let b = &mut s.browser;
    let Some(site) = b.site.clone() else { return };
    b.failure = None;
    b.pixels = None;
    b.still = false;
    b.epoch = 0;
    b.blocked.clear();
    b.visible = true;
    let Some(program) = chromium::program() else {
        b.failure =
            Some("Open the browser from the globe at the top once, so Ink can download it.".into());
        return;
    };
    match Canvas::start(
        program,
        site,
        [b.area.width as u32, b.area.height as u32],
        move || link.wake(),
    ) {
        Ok(worker) => b.worker = Some(worker),
        Err(e) => b.failure = Some(e.to_string()),
    }
}

fn import(s: &mut Ink, layers: bool, ask: bool, drop: Option<[f32; 2]>) {
    if s.browser.busy || !s.finish_drafts() {
        return;
    }
    if !s.browser.on_page(s) {
        return;
    }
    let base = s.revision();
    let at = drop.unwrap_or_else(|| {
        let b = &s.browser;
        let mut area = b.area;
        area.x += area.width + 64.;
        if (layers || ask)
            && let Some(pick) = &b.pick
        {
            area.width = pick.width;
            area.height = pick.height;
        }
        let area = free_space(s, area);
        [area.x, area.y]
    });
    let b = &mut s.browser;
    if b.worker.as_ref().is_none_or(|w| w.generation() != b.epoch) {
        return;
    }
    let element = if layers || ask {
        let Some(pick) = &b.pick else { return };
        Some(pick.id.clone())
    } else {
        None
    };
    b.busy = true;
    b.import_id += 1;
    b.send(Action::Import {
        ticket: b.import_id,
        element,
        layers,
        page: b.page.clone(),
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

fn commit(s: &mut Ink, edit: Edit, ask: Option<&mut Tx>) {
    let b = &s.browser;
    if !b.on_page(s)
        || edit.page != s.page_id
        || b.worker.as_ref().is_none_or(|w| w.generation() != b.epoch)
    {
        s.say("Page changed", "Pick the element again");
        return;
    }
    let label = if edit.layers {
        "Import web layers"
    } else {
        "Capture viewport"
    };
    let batch = Batch {
        author: HUMAN.into(),
        request_id: new_id("browser"),
        base_revision: edit.base,
        label: label.into(),
        commands: edit.commands,
    };
    if s.apply_current(&edit.page, batch, None) {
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
                let area = union([s.browser.area, r]).unwrap_or(r);
                s.set_camera(s.view.fit(area, insets, s.view.camera.zoom));
            }
        }
        if edit.layers {
            s.say(
                "Imported web layers",
                format!("{} rasterized · {} omitted", edit.pictures, edit.omitted),
            );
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
            format!("{} rasterized · {} omitted", edit.pictures, edit.omitted),
        );
    }
}

fn pixels(image: Image) -> Pixels {
    Pixels::from_rgba(image.width, image.height, image.rgba)
}

pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    if s.browser.site.is_none() {
        return false;
    }
    let doc = s.full().clone();
    s.browser.check_page(&doc);
    let visible = s.browser.onscreen(s);
    let active = s.browser.on_page(s);
    let b = &mut s.browser;
    let mut changed = false;
    if !active {
        b.hide();
    }
    if visible != b.visible {
        b.visible = visible;
        b.send(Action::Visible(visible));
        if !visible {
            b.leave();
        }
        changed = true;
    }
    if s.confirm.is_some()
        || s.chat.is_viewing()
        || crate::settings::is_open(s)
        || crate::shapes::icons_open(s)
        || s.open.is_some()
    {
        s.browser.leave();
    }
    let Some(worker) = &s.browser.worker else {
        return changed;
    };
    let events = worker.take();
    let frames_only =
        !changed && !events.is_empty() && events.iter().all(|(_, e)| matches!(e, Event::Frame(..)));
    for (generation, event) in events {
        let b = &mut s.browser;
        if b.worker
            .as_ref()
            .is_none_or(|w| generation != w.generation())
        {
            continue;
        }
        changed = true;
        match event {
            Event::Route(url) => {
                b.clear_pick();
                b.navigated(generation, &url);
            }
            Event::Location(url) => {
                b.leave();
                b.pixels = None;
                b.navigated(generation, &url);
            }
            Event::Blocked(urls) => {
                for url in urls {
                    if b.blocked.len() < 20 && !b.blocked.contains(&url) {
                        b.blocked.push(url);
                    }
                }
            }
            Event::Still => b.still = true,
            Event::Live => b.still = false,
            Event::Error(e) => {
                b.busy = false;
                if matches!(b.mode, Mode::Pick { .. }) {
                    b.clear_pick();
                }
                s.say("Browser", e);
            }
            Event::Failed(e) => {
                b.leave();
                b.busy = false;
                b.worker = None;
                b.failure = Some(e);
                if b.dialog == Some(Dialog::Share) {
                    b.dismiss();
                }
            }
            Event::Frame(image, _) => {
                if image.width == b.area.width as u32 && image.height == b.area.height as u32 {
                    b.pixels = Some(pixels(image));
                }
            }
            Event::Picked(ticket, pick) if ticket == b.ticket => {
                b.pick = pick;
                if let Some(at) = b.drop_at.take() {
                    import(s, true, false, Some(at));
                }
            }
            Event::Unavailable(e) => b.failure = Some(e),
            Event::Picked(..) => {}
            Event::Imported(mut edit) => {
                if edit.ticket != b.import_id || !std::mem::take(&mut b.busy) || !active {
                    continue;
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
            _ => {}
        }
    }
    changed && !(frames_only && crate::chrome::refresh_canvas(s))
}
