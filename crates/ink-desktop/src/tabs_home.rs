//! Home: recovered work, recent designs and drafts, shown when no design is on screen.

mod activity;
mod chats;
pub(crate) mod checkpoints;
mod designs;
mod layout;
mod recovery;
mod sample;
mod start;

pub(crate) use activity::poll_activity;
use layout::{Layout, Wing};
pub(crate) use start::{create_sheet, reset_sheet_picker, sheet_picker};

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::widgets::Button;
use ink_owner::{Entry, Place, Recovery, Sort, explain};
use rune::{El, Image, ImageCache, ScrollSpec, TextEdit, Tx, col, el};
use rune_kit::{Menu, MenuItem};

use crate::{
    brand, files,
    link::{Link, guard},
    settings::{t, tf, tn},
    state::{Confirm, Ink, Open},
    theme::{ink, kit, menu_kit},
};

const DESIGN_MENU_WIDTH: f32 = 190.;
const PLACEHOLDER_DELAY: f64 = 0.2;

enum FirstLoad {
    Starting,
    Waiting(f64),
    Slow,
}

pub struct Home {
    entries: Vec<Entry>,
    activity: activity::Cache,
    recoveries: Vec<Recovery>,
    /// The recovered work listed on the page. The rest waits behind a button at the top, because
    /// listing it would move what the user may be about to press.
    listed: HashSet<String>,
    /// The first look for recovered work has ended.
    searched: bool,
    first_load: FirstLoad,
    covers: sample::Gallery,
    dismissed: bool,
    list: Option<bool>,
    wing: Option<Wing>,
    show_chats: bool,
    chats: chats::Chats,
    start: start::Start,
    reviewed_recovery: Option<String>,
    details: HashMap<String, ink_owner::RecoveryDetails>,
    detail_read: u64,
    entry_error: Option<String>,
    scale: f32,
    query: TextEdit,
    filter: designs::Filter,
    checkpoints: checkpoints::Shelf,
    sort: Sort,
    descending: bool,
    /// Reads started before the last library change must not replace the new results.
    reads: u64,
    reading_recoveries: bool,
    reading_entries: bool,
    loaded: bool,
    /// Unsaved work found when Ink started has been announced.
    announced: bool,
    images: ImageCache,
    /// Thumbnails by file. Ink writes a new file for each picture, so a name never goes stale.
    pictures: HashMap<PathBuf, Image>,
}

impl Home {
    pub fn new(link: Arc<Link>) -> Self {
        let images = ImageCache::new(Arc::new(move || link.wake()));
        Self {
            covers: sample::covers(&images),
            dismissed: false,
            list: None,
            wing: None,
            show_chats: true,
            chats: chats::Chats::default(),
            start: start::Start::default(),
            reviewed_recovery: None,
            details: HashMap::new(),
            detail_read: 0,
            entry_error: None,
            scale: 1.,
            query: TextEdit::default(),
            entries: vec![],
            activity: activity::Cache::default(),
            recoveries: vec![],
            listed: HashSet::new(),
            searched: false,
            first_load: FirstLoad::Starting,
            filter: designs::Filter::Recent,
            checkpoints: checkpoints::Shelf::default(),
            sort: Sort::default(),
            descending: true,
            reads: 0,
            reading_recoveries: false,
            reading_entries: false,
            loaded: false,
            announced: false,
            images,
            pictures: HashMap::new(),
        }
    }

    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = self.scale != tx.scale();
        self.scale = tx.scale();
        if ink().wet.is_some() {
            changed |= self.start.poll(now, tx);
            changed |= self.activity.poll_day(now, tx);
        }
        if self.searched && self.loaded {
            return changed;
        }
        let due = match self.first_load {
            FirstLoad::Starting => now + PLACEHOLDER_DELAY,
            FirstLoad::Waiting(due) => due,
            FirstLoad::Slow => return changed,
        };
        if now < due {
            self.first_load = FirstLoad::Waiting(due);
            tx.wake_at(due);
            return changed;
        }
        self.first_load = FirstLoad::Slow;
        true
    }

    /// Once the list is visible, late recoveries must not push it down.
    fn settled(&self) -> bool {
        self.searched || matches!(self.first_load, FirstLoad::Slow)
    }

    pub fn recovery_shortcut(&self) -> bool {
        !self.recoveries.is_empty()
            && (self.filter != designs::Filter::Recent
                || !self.query.text.trim().is_empty()
                || self.recoveries.iter().any(|work| !self.is_listed(work)))
    }

    fn list_recoveries(&mut self) {
        self.listed = self.recoveries.iter().map(|work| work.id.clone()).collect();
    }

    fn is_listed(&self, work: &Recovery) -> bool {
        self.listed.contains(&work.id)
    }
}

type Pictures = Vec<(PathBuf, Vec<u8>)>;

/// Whether unsaved work from an earlier session waits on Home.
pub fn has_recovered(s: &Ink) -> bool {
    !s.home.recoveries.is_empty()
}

/// A library change invalidates earlier reads, even if they are still running.
pub fn refresh(s: &mut Ink) {
    s.home.reads += 1;
    s.home.activity.invalidate();
    s.home.reading_recoveries = false;
    s.home.reading_entries = false;
    visit(s);
}

pub fn visit(s: &mut Ink) {
    if s.at_home {
        crate::chat::home::discover(s);
    }
    checkpoints::refresh(s);
    let Ok(library) = s.library.clone() else {
        s.home.loaded = true;
        s.home.searched = true;
        return;
    };
    let read = s.home.reads;
    // Recent files can be on a drive that takes long to answer. Unsaved work doesn't wait for them.
    if !s.home.reading_recoveries {
        s.home.reading_recoveries = true;
        read_recoveries(s, library.clone(), read);
    }
    if !s.home.reading_entries {
        s.home.reading_entries = true;
        read_entries(s, library, read);
    }
}

fn read_recoveries(s: &mut Ink, shelf: ink_owner::Library, read: u64) {
    s.link.run(
        move || guard(|| shelf.recoveries()),
        move |s, found, _| {
            if s.home.reads != read {
                return;
            }
            s.home.reading_recoveries = false;
            let in_use = s.at_home && s.home.settled();
            s.home.searched = true;
            match found {
                Ok(recoveries) => {
                    let first = !std::mem::replace(&mut s.home.announced, true);
                    if first && !s.at_home && !recoveries.is_empty() {
                        s.say(t("Ink found unsaved work"), t("Restore it from Home"));
                    }
                    s.home.recoveries = recoveries;
                    read_details(s);
                    if !in_use {
                        s.home.list_recoveries();
                    }
                }
                Err(error) => s.fail(t("Recovered work couldn’t be listed"), explain(&error)),
            }
        },
    );
}

fn read_details(s: &mut Ink) {
    let home = &mut s.home;
    home.details.clear();
    home.detail_read += 1;
    if home.recoveries.is_empty() {
        return;
    }
    let Ok(library) = s.library.clone() else {
        return;
    };
    let mut work = home.recoveries.clone();
    if let Some(id) = &home.reviewed_recovery
        && let Some(i) = work.iter().position(|copy| &copy.id == id)
    {
        work.swap(0, i);
    }
    let generation = home.detail_read;
    let link = s.link.clone();
    s.link.run(
        move || {
            // A sleeping drive further down the list must not delay the card under review.
            for copy in work {
                let details = library.recovery_details(&copy);
                link.post(Box::new(move |s, _| {
                    if s.home.detail_read == generation
                        && s.home.recoveries.iter().any(|work| work.id == copy.id)
                    {
                        s.home.details.insert(copy.id, details);
                    }
                }));
            }
        },
        |_, (), _| {},
    );
}

fn read_entries(s: &mut Ink, library: ink_owner::Library, read: u64) {
    s.link.run(
        move || guard(|| library.entries()),
        move |s, found, _| {
            if s.home.reads != read {
                return;
            }
            s.home.reading_entries = false;
            s.home.loaded = true;
            match found {
                Ok(entries) => {
                    let home = &mut s.home;
                    home.entry_error = None;
                    home.entries = entries;
                    home.activity.invalidate();
                    arrange(s);
                    read_thumbnails(s, read);
                }
                Err(error) => s.home.entry_error = Some(explain(&error)),
            }
        },
    );
}

fn read_thumbnails(s: &mut Ink, read: u64) {
    let home = &mut s.home;
    let mut visible = HashSet::new();
    let missing: Vec<_> = home
        .entries
        .iter()
        .filter_map(|entry| entry.thumbnail.as_ref())
        .filter(|path| visible.insert(*path) && !home.pictures.contains_key(*path))
        .cloned()
        .collect();
    home.pictures.retain(|path, _| visible.contains(path));
    if missing.is_empty() {
        return;
    }
    let link = s.link.clone();
    s.link.run(
        move || {
            for batch in missing.chunks(12) {
                let pictures: Pictures = batch
                    .iter()
                    .filter_map(|path| std::fs::read(path).ok().map(|bytes| (path.clone(), bytes)))
                    .collect();
                link.post(Box::new(move |s, _| {
                    if s.home.reads == read {
                        for (path, bytes) in pictures {
                            let image = s.home.images.load(bytes);
                            s.home.pictures.insert(path, image);
                        }
                    }
                }));
            }
        },
        |_, (), _| {},
    );
}

fn arrange(s: &mut Ink) {
    let (sort, descending) = (s.home.sort, s.home.descending);
    ink_owner::sort(&mut s.home.entries, sort, descending);
}

/// Changes the library off the UI thread, then shows the result.
fn change(
    s: &mut Ink,
    failure: &'static str,
    work: impl FnOnce(&ink_owner::Library) -> anyhow::Result<()> + Send + 'static,
) {
    let Ok(library) = s.library.clone() else {
        return;
    };
    s.link.run(
        move || work(&library),
        move |s, result, _| {
            if let Err(error) = result {
                s.fail(t(failure), explain(&error));
            }
            refresh(s);
        },
    );
}

pub fn delete_draft(s: &mut Ink, id: String) {
    change(s, "The draft couldn’t be deleted", move |library| {
        library.delete_draft(&id)
    });
}

pub fn discard_recovery(s: &mut Ink, id: String) {
    change(
        s,
        "The recovered work couldn’t be discarded",
        move |library| library.discard_recovery(&id),
    );
}

fn show_recoveries(s: &mut Ink, tx: &mut Tx) {
    s.home.filter = designs::Filter::Recent;
    s.home.query.clear();
    s.home.list_recoveries();
    tx.scroll_into_view("recovered");
    tx.focus_when_shown("recovery/restore", tx.by_keys());
}

fn open(s: &mut Ink, entry: &Entry) {
    if entry.missing {
        s.fail(
            tf("{0} can’t be found", &[&entry.name]),
            t("It may have been moved or deleted, or its drive is disconnected"),
        );
        return refresh(s);
    }
    files::open_place(s, entry.place.clone(), |_, _| {});
}

pub fn discard_message(s: &Ink, id: &str) -> String {
    if s.home
        .recoveries
        .iter()
        .any(|work| work.id == id && work.path.is_none())
    {
        t("This permanently deletes the recovery copy. There’s no saved file.").to_owned()
    } else {
        t("This permanently deletes the recovery copy. The original file stays as it is.")
            .to_owned()
    }
}

pub fn placement(s: &Ink) -> Layout {
    let [w, h] = s.view.size;
    let mut at = Layout::new(w.max(760.), h.max(480.), s.home.show_chats);
    if ink().wet.is_some() && w < 1260. {
        at.left = 16.;
        at.width = w.max(760.) - 32.;
        at.columns = 2;
        at.card = ((at.width - at.gap) / 2.).floor();
    }
    at
}

pub fn toggle_chats(s: &mut Ink, tx: &mut Tx) {
    s.home.show_chats = !s.home.show_chats;
    s.home.wing = None;
    tx.focus("home-toggle-chats", tx.by_keys());
}

pub fn enter(s: &mut Ink) {
    s.home.activity.invalidate();
    s.home.wing = None;
    s.home.list_recoveries();
    visit(s);
}

pub fn modal(s: &Ink) -> bool {
    s.home.start.address_open() || (!placement(s).docked && s.home.wing.is_some())
}

fn overlay(s: &Ink, wing: Wing, height: f32, layer: &mut Vec<El>) {
    let left = wing == Wing::Chats;
    let (label, trigger) = if left {
        ("Chats", "home-show-chats")
    } else {
        ("New sheet", "home-show-start")
    };
    let mut menus = vec![];
    let panel = if left {
        chats::view(s, height, &mut menus, true)
    } else {
        start::view(s, height)
    };
    layer.push(
        el().key("home-shade")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(kit().c.scrim),
    );
    layer.push(
        panel
            .pin(left.then_some(0.), Some(0.), (!left).then_some(0.), None)
            .role("dialog")
            .label(t(label))
            .modal_tx(true, move |s: &mut Ink, tx| {
                s.home.wing = None;
                tx.focus(trigger, tx.by_keys());
            }),
    );
    layer.extend(menus);
}

pub fn view(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    if let Some(splash) = brand::splash(s) {
        return el()
            .key("splash")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(k.c.bg_base)
            .child(splash);
    }
    let at = placement(s);
    let height = s.view.size[1].max(480.);
    let mut root = el()
        .key("home-view")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(ink().canvas)
        .hit();
    if at.docked {
        if at.chats {
            root = root.child(chats::view(s, height, layer, false).absolute(0., 0.));
        }
        root = root.child(start::view(s, height).pin(None, Some(0.), Some(0.), None));
    } else {
        let [leading, trailing] = s.window_controls.get();
        let show = |wing: Wing, label: &'static str, key: &'static str, width| {
            Button::new(t(label))
                .on_press(move |s: &mut Ink| s.home.wing = Some(wing))
                .build(k)
                .key(key)
                .size(width, 32.)
        };
        root = root
            .child(show(Wing::Chats, "Chats", "home-show-chats", 76.).absolute(leading + 20., 20.))
            .child(show(Wing::Start, "New sheet", "home-show-start", 100.).pin(
                None,
                Some(20.),
                Some(trailing + 14.),
                None,
            ));
        if let Some(wing) = s.home.wing {
            overlay(s, wing, height, layer);
        }
    }
    if s.home.recovery_shortcut() {
        let end = if at.docked {
            at.left + at.width
        } else {
            at.left + at.width - s.window_controls.get()[1] - 102.
        };
        root = root.child(
            Button::new(t("Recovered work"))
                .on_press(show_recoveries)
                .build(k)
                .key("home-recovered")
                .size(138., 32.)
                .absolute(end - 138., 20.),
        );
    }
    let page = col()
        .key("home-page")
        .w(at.width)
        .pb(32.)
        .child(designs::view(s, at));
    let body = col()
        .key("home-scroll")
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .scroll_margin(crate::theme::space::TIGHT)
        .items_center()
        .child(page);
    let wet = ink().wet.is_some();
    let (content_top, scroll_top) = if wet { (72., 115.) } else { (70., layout::TOP) };
    let content = col()
        .key("designs")
        .absolute(at.left, content_top)
        .size(at.width, height - content_top)
        .gap(scroll_top - content_top - 28.)
        .child(designs::toolbar(s, layer, at))
        .child(
            el().w_full()
                .h(height - scroll_top)
                .child(k.scroll_bar(body)),
        );
    if s.open.is_none() && !modal(s) {
        activity::overlay(s, layer);
    }
    entry_menu(s, layer);
    start::dialog(s, layer);
    start::drop_target(s, root.child(content))
}

fn entry_menu(s: &Ink, layer: &mut Vec<El>) {
    let Some(Open::Design([x, y], place)) = &s.open else {
        return;
    };
    let Some(entry) = s.home.entries.iter().find(|entry| entry.place == *place) else {
        return;
    };
    let chosen = entry.clone();
    let mut menu = Menu::new("design-menu")
        .label(t("Design actions"))
        .open(true)
        .at(*x, *y)
        .min_width(DESIGN_MENU_WIDTH)
        .on_close(|s: &mut Ink| s.open = None)
        .item(MenuItem::new(t("Open")).on_select(move |s: &mut Ink| {
            s.open = None;
            open(s, &chosen);
        }))
        .separator();
    menu = match place.clone() {
        Place::Draft(id) => {
            let name = entry.name.clone();
            menu.item(MenuItem::new(t("Delete draft…")).danger(true).on_select(
                move |s: &mut Ink| {
                    s.open = None;
                    s.confirm = Some(Confirm::DeleteDraft {
                        id: id.clone(),
                        name: name.clone(),
                    });
                },
            ))
        }
        place => menu.item(MenuItem::new(t("Remove from this list")).on_select(
            move |s: &mut Ink| {
                s.open = None;
                let place = place.clone();
                change(s, "The list couldn’t be changed", move |library| {
                    library.forget(&place)
                });
            },
        )),
    };
    crate::wet::pour_overlay(menu, &menu_kit(), layer);
}

/// How long ago a Unix time in milliseconds was.
pub(crate) fn ago(then: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_millis() as u64);
    let minutes = (now.saturating_sub(then) / 60_000) as usize;
    match minutes {
        0 => t("Just now").to_owned(),
        1..60 => tn(minutes, "{0} minute ago", "{0} minutes ago"),
        60..1440 => tn(minutes / 60, "{0} hour ago", "{0} hours ago"),
        1440..43_200 => tn(minutes / 1440, "{0} day ago", "{0} days ago"),
        43_200..525_600 => tn(minutes / 43_200, "{0} month ago", "{0} months ago"),
        _ => tn(minutes / 525_600, "{0} year ago", "{0} years ago"),
    }
}

fn size(bytes: u64) -> String {
    if bytes < 1024 * 1024 {
        tf("{0} KB", &[&bytes.div_ceil(1024).to_string()])
    } else {
        tf("{0} MB", &[&format!("{:.1}", bytes as f64 / 1_048_576.)])
    }
}
