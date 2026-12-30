//! Home: recovered work, recent designs and drafts, shown when no design is on screen.

pub(crate) mod checkpoints;
mod designs;
mod sample;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use ink_owner::{Entry, Place, Recovery, Sort, explain};
use rune::{El, Icon, Image, ImageCache, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, Menu, MenuItem, legible_on_all,
};

use crate::{
    brand, chrome,
    files::{self, Found, Loaded},
    icons,
    icons::icon,
    interchange,
    link::{Link, guard},
    settings::{t, tf, tn},
    state::{Confirm, Ink, Open},
    tabs,
    theme::{ink, kit, menu_kit},
};

const WIDEST: f32 = 1104.;
const DESIGN_MENU_WIDTH: f32 = 190.;
const PLACEHOLDER_DELAY: f64 = 0.2;

enum FirstLoad {
    Starting,
    Waiting(f64),
    Slow,
}

pub struct Home {
    entries: Vec<Entry>,
    recoveries: Vec<Recovery>,
    /// The recovered work listed on the page. The rest waits behind a button at the top, because
    /// listing it would move what the user may be about to press.
    listed: HashSet<String>,
    /// The first look for recovered work has ended.
    searched: bool,
    first_load: FirstLoad,
    covers: Option<sample::Gallery>,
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
            covers: Some(sample::covers(&images)),
            scale: 1.,
            query: TextEdit::default(),
            entries: vec![],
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
        let resized = self.scale != tx.scale();
        self.scale = tx.scale();
        if self.searched && self.loaded {
            return resized;
        }
        let due = match self.first_load {
            FirstLoad::Starting => now + PLACEHOLDER_DELAY,
            FirstLoad::Waiting(due) => due,
            FirstLoad::Slow => return resized,
        };
        if now < due {
            self.first_load = FirstLoad::Waiting(due);
            tx.wake_at(due);
            return resized;
        }
        self.first_load = FirstLoad::Slow;
        true
    }

    /// Once the list is visible, late recoveries must not push it down.
    fn settled(&self) -> bool {
        self.searched || matches!(self.first_load, FirstLoad::Slow)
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
    s.home.reading_recoveries = false;
    s.home.reading_entries = false;
    visit(s);
}

pub fn visit(s: &mut Ink) {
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
                    if !in_use {
                        s.home.list_recoveries();
                    }
                }
                Err(error) => s.fail(t("Recovered work couldn’t be listed"), explain(&error)),
            }
        },
    );
}

fn read_entries(s: &mut Ink, library: ink_owner::Library, read: u64) {
    let known: Vec<PathBuf> = s.home.pictures.keys().cloned().collect();
    s.link.run(
        move || {
            guard(|| {
                let entries = library.entries()?;
                let pictures: Pictures = entries
                    .iter()
                    .filter_map(|entry| entry.thumbnail.clone())
                    .filter(|path| !known.contains(path))
                    .filter_map(|path| std::fs::read(&path).ok().map(|bytes| (path, bytes)))
                    .collect();
                Ok((entries, pictures))
            })
        },
        move |s, found: anyhow::Result<(Vec<Entry>, Pictures)>, _| {
            if s.home.reads != read {
                return;
            }
            s.home.reading_entries = false;
            s.home.loaded = true;
            match found {
                Ok((entries, pictures)) => {
                    let home = &mut s.home;
                    for (path, bytes) in pictures {
                        let image = home.images.load(bytes);
                        home.pictures.insert(path, image);
                    }
                    home.pictures.retain(|path, _| {
                        entries
                            .iter()
                            .any(|entry| entry.thumbnail.as_ref() == Some(path))
                    });
                    home.entries = entries;
                    arrange(s);
                }
                Err(error) => s.fail(t("Your designs couldn’t be listed"), explain(&error)),
            }
        },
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

fn restore(s: &mut Ink, id: String, name: String) {
    let Ok(library) = s.library.clone() else {
        return;
    };
    let work = id.clone();
    files::bring_in(
        s,
        name,
        Some(id.clone()),
        t("The work couldn’t be restored").to_owned(),
        move || {
            let owner = library
                .restore(&work)
                .map_err(|error| explain(&error))?
                .owner;
            let notes = vec![];
            Ok(Found::New(Loaded { owner, notes }))
        },
        move |s, tab| {
            s.home.recoveries.retain(|work| work.id != id);
            if s.home.reading_recoveries || s.home.reading_entries {
                refresh(s);
            }
            tabs::with(s, tab, |s| {
                if s.owner.path().is_some() {
                    s.say(t("Restored"), t("Save to keep it in its file"));
                } else {
                    s.say(
                        t("Restored as a new draft"),
                        t("The original file is missing or already open"),
                    );
                }
            });
        },
    );
}

fn show_recoveries(s: &mut Ink, tx: &mut Tx) {
    s.home.list_recoveries();
    tx.scroll_into_view("recovered");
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

// The view

pub fn view(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    if let Some(splash) = brand::splash(s) {
        return el()
            .key("splash")
            .pin(Some(0.), Some(chrome::CONTENT_TOP), Some(0.), Some(0.))
            .fill(k.c.bg_base)
            .child(splash);
    }
    let (width, height) = rune::memo::window_size().unwrap_or((WIDEST, 920.));
    let padding = if width < 900. { 20. } else { 32. };
    let content = (width - 2. * padding).min(WIDEST);
    let compact = content < 920. || height < 750.;
    let spacing = if compact { 24. } else { 50. };
    let mut page = col()
        .key("home-page")
        .w_full()
        .max_w(WIDEST + 2. * padding)
        .px(padding)
        .pt(spacing)
        .pb(40.)
        .gap(spacing)
        .child(top(s, compact));
    if let Err(error) = &s.library {
        page = page.child(problem(error));
    }
    let listed: Vec<&Recovery> = s
        .home
        .recoveries
        .iter()
        .filter(|work| s.home.is_listed(work))
        .collect();
    if !listed.is_empty() {
        page = page.child(recovered(&listed));
    }
    if let Some(covers) = &s.home.covers {
        page = page.child(sample::view(covers, content, s.home.scale));
    }
    if s.home.settled() {
        page = page.child(designs::view(s, layer));
    }
    entry_menu(s, layer);
    let body = col()
        .key("home-scroll")
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .scroll_margin(crate::theme::space::TIGHT)
        .items_center()
        .child(page);
    el().key("home-view")
        .pin(Some(0.), Some(chrome::CONTENT_TOP), Some(0.), Some(0.))
        .fill(ink().canvas)
        .hit()
        .on_drop_files(|s: &mut Ink, paths, _| {
            for path in paths {
                files::open_path(s, path.clone());
            }
        })
        .child(k.scroll_bar(body))
}

fn action(label: &'static str, glyph: &'static Icon, primary: bool) -> Button {
    let k = kit();
    let mut button = Button::new(t(label)).leading_with(move |color| icon(glyph, 16.).color(color));
    if primary {
        let fill = k.c.bg_accent;
        let fg = legible_on_all(k.c.submit_fg, &[fill], 4.5);
        button = button
            .variant(ButtonVariant::Contrast)
            .skin_with(move |skin| skin.fill(fill).icon(fg).ink(fg).sheen(None).shadows(vec![]));
    } else {
        button = button.skin_with(|skin| skin.shadows(vec![]));
    }
    button
}

fn top(s: &Ink, compact: bool) -> El {
    let k = &*kit();
    let home = &s.home;
    let more = home.recoveries.iter().any(|work| !home.is_listed(work));
    let button = |button: Button, key: &'static str, width| {
        button
            .control_size(ControlSize::ExtraLarge)
            .build(k)
            .key(key)
            .min_w(if compact { 0. } else { width })
    };
    row()
        .key("home-actions")
        .w_full()
        .flex_wrap()
        .gap(if compact { 6. } else { 11. })
        .items_center()
        .child(
            text(t("Home"))
                .font(ink().display)
                .color(k.c.text_base)
                .min_w(96.)
                .grow(1.),
        )
        .children(more.then(|| {
            Button::new(t("Recovered work"))
                .variant(ButtonVariant::Ghost)
                .on_press(show_recoveries)
                .build(k)
                .key("home-recovered")
        }))
        .child(button(
            action("Open file", &icons::OPEN, false).on_press(files::open),
            "home-open",
            120.,
        ))
        .child(button(
            action("Import", &icons::IMPORT, false).on_press(interchange::open),
            "home-import",
            116.,
        ))
        .child(button(
            action("Paste HTML", &icons::CODE, false).on_press(crate::paste_html::open),
            "home-paste-html",
            132.,
        ))
        .child(button(
            action("New design", &icons::PLUS, true).on_press(tabs::new),
            "home-new",
            168.,
        ))
}

fn problem(error: &str) -> El {
    let k = &*kit();
    col()
        .w_full()
        .px(16.)
        .py(12.)
        .gap(2.)
        .radius(k.radius.lg)
        .border(1., k.c.border_base)
        .role("alert")
        .child(
            text(t("Drafts, recent designs and recovery are unavailable"))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap(),
        )
        .child(text(error).font(k.ty.small).color(k.c.text_muted).wrap())
}

fn title(label: &str) -> El {
    let k = &*kit();
    text(label).font(k.ty.ui_medium).color(k.c.text_base)
}

fn recovered(listed: &[&Recovery]) -> El {
    let k = &*kit();
    let mut list = col()
        .w_full()
        .radius(k.radius.lg)
        .border(1., k.c.border_base);
    for (at, work) in listed.iter().enumerate() {
        let place = match &work.path {
            Some(path) => files::display(path),
            None => t("not saved to a file").to_owned(),
        };
        let detail = format!("{}, {place}", ago(work.kept));
        let conflict = work.changed_on_disk.then(|| {
            Badge::new(t("File changed on disk or missing"))
                .variant(BadgeVariant::Warning)
                .build(k)
        });
        let (id, discard, name) = (work.id.clone(), work.id.clone(), work.name.clone());
        let title = name.clone();
        let line = row()
            .key(format!("recovery/{}", work.id))
            .w_full()
            .px(16.)
            .py(8.)
            .gap(8.)
            .items_center()
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .child(
                        row()
                            .w_full()
                            .gap(8.)
                            .items_center()
                            .child(
                                text(work.name.as_str())
                                    .font(k.ty.ui_medium)
                                    .color(k.c.text_base)
                                    .truncate()
                                    .shrink(),
                            )
                            .children(conflict),
                    )
                    .child(
                        text(detail)
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .truncate(),
                    ),
            )
            .child(
                Button::new(t("Discard…"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Large)
                    .on_press(move |s: &mut Ink| {
                        s.confirm = Some(Confirm::DiscardRecovery {
                            id: discard.clone(),
                            name: name.clone(),
                        });
                    })
                    .build(k),
            )
            .child(
                Button::new(t("Restore"))
                    .control_size(ControlSize::Large)
                    .on_press(move |s: &mut Ink| restore(s, id.clone(), title.clone()))
                    .build(k),
            );
        list = list.child(if at > 0 {
            line.border_sides([1., 0., 0., 0.], k.c.border_base)
        } else {
            line
        });
    }
    col()
        .key("recovered")
        .w_full()
        .gap(8.)
        .child(
            row()
                .w_full()
                .gap(16.)
                .items_center()
                .child(brand::picture(brand::Art::RecoveredWork, 128.).ml(-37.))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(2.)
                        .child(title(t("Ink found unsaved work")))
                        .child(
                            text(t("Ink closed before these edits were saved."))
                                .font(k.ty.ui)
                                .color(k.c.text_muted)
                                .wrap(),
                        ),
                ),
        )
        .child(list)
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
    menu.build_overlay(&menu_kit(), layer);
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
