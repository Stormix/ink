//! Home: recovered work, recent designs and drafts, shown when no design is on screen.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use ink_owner::{Entry, Place, Recovery, Sort, explain};
use rune::{
    El, Icon, Image, ImageCache, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, icon, row, text,
};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, Menu, MenuItem, SegmentedControl,
    Skeleton,
};

use crate::{
    brand, chrome,
    files::{self, Found, Loaded},
    icons,
    link::{Link, guard},
    settings::{t, tf, tn},
    state::{Confirm, Ink, Open},
    tabs,
    theme::{ink, kit, menu_kit},
    widgets::{mini, select},
};

const CARD: f32 = 208.;
const PICTURE: f32 = 142.;
const WIDEST: f32 = 1180.;
const PLACEHOLDER_DELAY: f64 = 0.2;
/// Fills one row at the widest.
const PLACEHOLDERS: usize = 5;

static ASCENDING: Icon = Icon {
    name: "ink-ascending",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M12 20V4M6 10L12 4L18 10"/>"#,
};
static DESCENDING: Icon = Icon {
    name: "ink-descending",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M12 4V20M6 14L12 20L18 14"/>"#,
};

const SORTS: [(&str, &str, Sort); 5] = [
    ("opened", "Last opened", Sort::Opened),
    ("edited", "Last edited", Sort::Edited),
    ("created", "Created", Sort::Created),
    ("name", "Name", Sort::Name),
    ("size", "Size", Sort::Size),
];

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
    drafts_only: bool,
    sort: Sort,
    descending: bool,
    /// Counts reads of the library, so that an older one can’t replace a newer one.
    reads: u64,
    loaded: bool,
    /// Unsaved work found when Ink started has been announced.
    announced: bool,
    images: ImageCache,
    /// Thumbnails by file. Ink writes a new file for each picture, so a name never goes stale.
    pictures: HashMap<PathBuf, Image>,
}

impl Home {
    pub fn new(link: Arc<Link>) -> Self {
        Self {
            entries: vec![],
            recoveries: vec![],
            listed: HashSet::new(),
            searched: false,
            first_load: FirstLoad::Starting,
            drafts_only: false,
            sort: Sort::default(),
            descending: true,
            reads: 0,
            loaded: false,
            announced: false,
            images: ImageCache::new(Arc::new(move || link.wake())),
            pictures: HashMap::new(),
        }
    }

    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        if self.searched && self.loaded {
            return false;
        }
        let due = match self.first_load {
            FirstLoad::Starting => now + PLACEHOLDER_DELAY,
            FirstLoad::Waiting(due) => due,
            FirstLoad::Slow => return false,
        };
        if now < due {
            self.first_load = FirstLoad::Waiting(due);
            tx.wake_at(due);
            return false;
        }
        self.first_load = FirstLoad::Slow;
        true
    }

    /// Once the grid is visible, late recoveries must not push it down.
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

/// Reads the library again, off the UI thread.
pub fn refresh(s: &mut Ink) {
    let Ok(library) = s.library.clone() else {
        s.home.loaded = true;
        s.home.searched = true;
        return;
    };
    s.home.reads += 1;
    let read = s.home.reads;
    // Recent files can be on a drive that takes long to answer. Unsaved work doesn't wait for them.
    let shelf = library.clone();
    s.link.run(
        move || guard(|| shelf.recoveries()),
        move |s, found, _| {
            if s.home.reads != read {
                return;
            }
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
            .pin(Some(0.), Some(chrome::TITLEBAR), Some(0.), Some(0.))
            .fill(k.c.bg_base)
            .child(splash);
    }
    let mut page = col()
        .key("home-page")
        .w_full()
        .max_w(WIDEST)
        .px(32.)
        .pt(28.)
        .pb(40.)
        .gap(26.)
        .child(top(s));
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
    if s.home.settled() {
        page = page.child(designs(s, layer));
    }
    entry_menu(s, layer);
    let body = col()
        .key("home-scroll")
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .items_center()
        .child(page);
    el().key("home-view")
        .pin(Some(0.), Some(chrome::TITLEBAR), Some(0.), Some(0.))
        .fill(k.c.bg_base)
        .hit()
        .on_drop_files(|s: &mut Ink, paths, _| {
            for path in paths {
                files::open_path(s, path.clone());
            }
        })
        .child(k.scroll_bar(body))
}

fn top(s: &Ink) -> El {
    let k = &*kit();
    let home = &s.home;
    let more = home.recoveries.iter().any(|work| !home.is_listed(work));
    row()
        .w_full()
        .gap(8.)
        .items_center()
        .child(
            text(t("Home"))
                .font(TextStyle::new(20., 620.).lh(26.))
                .color(k.c.text_base)
                .grow(1.),
        )
        .children(more.then(|| {
            Button::new(t("Recovered work"))
                .variant(ButtonVariant::Ghost)
                .on_press(show_recoveries)
                .build(k)
                .key("home-recovered")
        }))
        .child(
            Button::new(t("Open…"))
                .on_press(files::open)
                .build(k)
                .key("home-open"),
        )
        .child(
            Button::new(t("New design"))
                .variant(ButtonVariant::Contrast)
                .leading_with(|color| icon(&icons::PLUS, 14.).color(color))
                .on_press(tabs::new)
                .build(k)
                .key("home-new"),
        )
}

fn problem(error: &str) -> El {
    let k = &*kit();
    col()
        .w_full()
        .px(14.)
        .py(11.)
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
            None => t("Not saved to a file").to_owned(),
        };
        let detail = tf("{0} · {1}", &[&ago(work.kept), &place]);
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
            .pl(14.)
            .pr(10.)
            .py(9.)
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
                    .control_size(ControlSize::Small)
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
                    .control_size(ControlSize::Small)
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
        .gap(9.)
        .child(
            row()
                .w_full()
                .gap(16.)
                .items_center()
                .child(brand::picture(brand::Art::RecoveredWork, 128.).ml(-28.))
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

fn designs(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let home = &s.home;
    let options = SORTS.map(|(id, label, _)| (id, t(label)));
    let current = SORTS
        .iter()
        .find(|(_, _, sort)| *sort == home.sort)
        .map(|(id, ..)| *id);
    let sorting = select(
        s,
        layer,
        "home-sort",
        "",
        &options,
        current,
        |s, picked, _| {
            if let Some((_, _, sort)) = SORTS.iter().find(|(id, ..)| *id == picked) {
                // Names read best from A, everything else from the newest or largest.
                s.home.descending = *sort != Sort::Name;
                s.home.sort = *sort;
                arrange(s);
            }
        },
    );
    let (glyph, label) = if home.descending {
        (&DESCENDING, t("Descending"))
    } else {
        (&ASCENDING, t("Ascending"))
    };
    let bar = row()
        .w_full()
        .gap(6.)
        .items_center()
        .child(
            SegmentedControl::new(
                &[t("All designs"), t("Drafts")],
                Some(usize::from(home.drafts_only)),
            )
            .key("home-filter")
            .label(t("Show"))
            .fit()
            .on_pick(|s: &mut Ink, picked, _| s.home.drafts_only = picked == 1)
            .build(k),
        )
        .child(el().grow(1.))
        .child(sorting)
        .child(mini("home-direction".into(), glyph, label, |s, _| {
            s.home.descending = !s.home.descending;
            arrange(s);
        }));
    let shown: Vec<&Entry> = home
        .entries
        .iter()
        .filter(|entry| !home.drafts_only || is_draft(entry))
        .collect();
    let out = col().key("designs").w_full().gap(14.).child(bar);
    if !home.loaded {
        return out.children(matches!(home.first_load, FirstLoad::Slow).then(placeholder));
    }
    if shown.is_empty() {
        return out.child(nothing(home.drafts_only));
    }
    out.child(grid("design-grid").children(shown.into_iter().map(|entry| card(s, entry))))
}

/// Stands in for the cards when there are none.
fn nothing(drafts: bool) -> El {
    let k = &*kit();
    let empty = if drafts {
        brand::empty(
            brand::Art::NoDrafts,
            320.,
            t("No drafts"),
            t("A new design stays here until you save it to a file."),
        )
    } else {
        brand::empty(
            brand::Art::HomeEmpty,
            320.,
            t("Designs you create or open appear here."),
            t("A new design stays here as a draft until you save it."),
        )
    };
    empty.py(36.).child(
        row()
            .pt(12.)
            .gap(8.)
            .child(
                Button::new(t("New design"))
                    .variant(ButtonVariant::Contrast)
                    .on_press(tabs::new)
                    .build(k)
                    .key("empty-new"),
            )
            .child(
                Button::new(t("Open…"))
                    .on_press(files::open)
                    .build(k)
                    .key("empty-open"),
            ),
    )
}

fn grid(key: &'static str) -> El {
    el().key(key).w_full().auto_fill_columns(CARD).gap(16.)
}

fn tile() -> El {
    col().padding(6.).gap(8.).min_w(0.).radius(kit().radius.xl)
}

fn caption() -> El {
    col().w_full().px(4.).pb(3.).min_w(0.)
}

/// Stands in for the cards while the first read takes long.
fn placeholder() -> El {
    let k = &*kit();
    let line = |font: TextStyle, width: f32| {
        row()
            .h(font.line_px())
            .items_center()
            .child(Skeleton::new().size(width, 9.).build(k))
    };
    grid("design-placeholder")
        .role("status")
        .label(t("Loading…"))
        .busy(true)
        .children((0..PLACEHOLDERS).map(|_| {
            tile()
                .child(Skeleton::new().height(PICTURE).radius(k.radius.lg).build(k))
                .child(
                    caption()
                        .child(line(k.ty.ui_medium, 112.))
                        .child(line(k.ty.small, 76.)),
                )
        }))
}

fn is_draft(entry: &Entry) -> bool {
    matches!(entry.place, Place::Draft(_))
}

fn key(place: &Place) -> String {
    match place {
        Place::File(path) => format!("design/{}", path.display()),
        Place::Draft(id) => format!("design/{id}"),
    }
}

fn card(s: &Ink, entry: &Entry) -> El {
    let k = &*kit();
    let image = entry
        .thumbnail
        .as_ref()
        .and_then(|path| s.home.pictures.get(path));
    let mut picture = row()
        .w_full()
        .h(PICTURE)
        .center()
        .clip_rounded(k.radius.lg)
        .fill(ink().canvas)
        .border(1., k.c.border_base);
    picture = match image {
        Some(image) => picture.child(
            el().w_full().h_full().padding(10.).child(
                el().w_full()
                    .h_full()
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            ),
        ),
        None => picture.child(icon(&tabs::FILE, 26.).color(k.c.icon_faint)),
    };
    if entry.missing {
        picture = picture.opacity(0.45);
    }
    let when = if entry.missing {
        t("File not found").to_owned()
    } else {
        ago(match s.home.sort {
            Sort::Opened => entry.opened,
            Sort::Created => entry.created,
            _ => entry.edited,
        })
    };
    let mut facts = vec![];
    if is_draft(entry) {
        facts.push(t("Draft").to_owned());
    }
    facts.push(when);
    if s.home.sort == Sort::Size {
        facts.push(size(entry.size));
    } else if entry.pages > 1 {
        facts.push(tn(entry.pages, "{0} page", "{0} pages"));
    }
    let place = match &entry.place {
        Place::File(path) => files::display(path),
        Place::Draft(_) => t("Draft").to_owned(),
    };
    let (pressed, menu) = (entry.clone(), entry.place.clone());
    k.interactive(
        tile()
            .key(key(&entry.place))
            .role("button")
            .label(entry.name.as_str())
            .help(place),
    )
    .hover(k.c.hover)
    .on_press(move |s: &mut Ink| open(s, &pressed))
    .on_secondary_press(move |s: &mut Ink, at, _| {
        s.open = Some(Open::Design([at.x, at.y], menu.clone()));
    })
    .child(picture)
    .child(
        caption()
            .child(
                text(entry.name.as_str())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .truncate(),
            )
            .child(
                text(facts.join(" · "))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate(),
            ),
    )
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
        .min_width(190.)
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
fn ago(then: u64) -> String {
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
