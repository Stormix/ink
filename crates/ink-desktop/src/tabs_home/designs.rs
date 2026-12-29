//! Search and sort the library snapshot. File reads stay on Home's worker.

use ink_owner::{Entry, Place, Sort};
use rune::{El, Icon, Key, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{
    Button, ControlSize, IconButton, IconButtonVariant, Menu, MenuItem, Placement, Skeleton,
    TextInput,
};

use super::{DESIGN_MENU_WIDTH, FirstLoad, Home, ago, arrange, checkpoints, open, size};
use crate::{
    brand, files, icons,
    icons::icon,
    settings::{t, tn},
    state::{Ink, Open},
    tabs,
    theme::{ink, kit, menu_kit, weighted},
};

const MENU_WIDTH: f32 = 42.;
const ROW_BLEED: f32 = 12.;
const ROW_HEIGHT: f32 = 70.;
const SORT_MENU: &str = "home-sort";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Filter {
    Recent,
    Drafts,
    Checkpoints,
}

static FOLDER: Icon = Icon {
    name: "ink-design-folder",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" d="M3 6Q3 4 5 4H10L13 7H20Q22 7 22 9V18Q22 20 20 20H5Q3 20 3 18Z"/>"#,
};

static ASCENDING: Icon = Icon {
    name: "ink-ascending",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M12 20V4M6 10L12 4L18 10"/>"#,
};
static DESCENDING: Icon = Icon {
    name: "ink-descending",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M12 4V20M6 14L12 20L18 14"/>"#,
};

const SORTS: [(&str, Sort); 5] = [
    ("Last opened", Sort::Opened),
    ("Last edited", Sort::Edited),
    ("Created", Sort::Created),
    ("Name", Sort::Name),
    ("Size", Sort::Size),
];

fn sort_by(s: &mut Ink, sort: Sort) {
    s.home.descending = if s.home.sort == sort {
        !s.home.descending
    } else {
        sort != Sort::Name
    };
    s.home.sort = sort;
    arrange(s);
}

fn sorting(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let trigger = IconButton::new(&icons::PREFERENCES)
        .variant(IconButtonVariant::Ghost)
        .side(36.)
        .help(t("Sort designs"))
        .build(k)
        .label(t("Sort designs"));
    let open = s.open == Some(Open::Select(SORT_MENU));
    let mut menu = Menu::new(SORT_MENU)
        .label(t("Sort designs"))
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .open(open)
        .on_toggle(move |s: &mut Ink| {
            s.open = (!open).then_some(Open::Select(SORT_MENU));
        })
        .on_close(|s: &mut Ink| s.open = None);
    for (label, sort) in SORTS {
        menu = menu.item(
            MenuItem::new(t(label))
                .checked(s.home.sort == sort)
                .on_select(move |s: &mut Ink| {
                    s.open = None;
                    if s.home.sort != sort {
                        sort_by(s, sort);
                    }
                }),
        );
    }
    menu = menu.separator();
    for (label, descending) in [("Ascending", false), ("Descending", true)] {
        menu = menu.item(
            MenuItem::new(t(label))
                .checked(s.home.descending == descending)
                .on_select(move |s: &mut Ink| {
                    s.open = None;
                    s.home.descending = descending;
                    arrange(s);
                }),
        );
    }
    menu.build(&menu_kit(), layer)
}

fn search(home: &Home) -> El {
    let mut input = TextInput::new(&home.query)
        .leading_icon(&icons::SEARCH)
        .label(t("Find a design"))
        .placeholder(t("Find a design"))
        .text_style(kit().ty.ui)
        .width(None)
        .height(36.)
        .on_edit(|s: &mut Ink| &mut s.home.query)
        .on_submit(|s: &mut Ink, _| {
            let first = matches(&s.home).next().cloned();
            if let Some(entry) = first {
                open(s, &entry);
            }
        })
        .on_key(|s: &mut Ink, event, _| {
            if event.key == Key::Escape && !s.home.query.text.is_empty() {
                s.home.query.clear();
                return true;
            }
            false
        });
    if !home.query.text.is_empty() {
        input = input
            .clear_button()
            .clear_button_label(t("Clear search"))
            .on_action(|s: &mut Ink, _| s.home.query.clear());
    }
    input
        .build(&kit())
        .key("home-search")
        .fill(ink().field)
        .border(0., kit().c.border_strong)
}

fn matches(home: &Home) -> impl Iterator<Item = &Entry> {
    let query = home.query.text.trim().to_lowercase();
    home.entries.iter().filter(move |entry| {
        if home.filter == Filter::Drafts && !matches!(entry.place, Place::Draft(_)) {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        let name = entry.name.to_lowercase();
        let location = match &entry.place {
            Place::File(path) => files::display(path).to_lowercase(),
            Place::Draft(_) => t("Drafts").to_lowercase(),
        };
        query
            .split_whitespace()
            .all(|word| name.contains(word) || location.contains(word))
    })
}

fn interactive(element: El, focus_offset: f32) -> El {
    let k = &*kit();
    k.interactive(element)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., focus_offset, k.c.border_focus)
}

fn toolbar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let filter = |choice: Filter, key: &'static str, label: &'static str| {
        let active = choice == s.home.filter;
        let (weight, color) = if active {
            (600., k.c.text_base)
        } else {
            (500., k.c.text_muted)
        };
        interactive(
            row()
                .key(key)
                .h(32.)
                .pl(if choice == Filter::Recent { 0. } else { 8. })
                .pr(8.)
                .center()
                .radius(k.radius.md)
                .role("button")
                .label(t(label))
                .checked(active),
            2.,
        )
        .on_press(move |s: &mut Ink| {
            s.home.filter = choice;
            if choice == Filter::Checkpoints {
                checkpoints::refresh(s);
            }
        })
        .child(
            text(t(label))
                .font(weighted(ink().reading, weight))
                .color(color),
        )
    };
    let bar = row()
        .key("home-filter")
        .w_full()
        .items_center()
        .gap(16.)
        .child(
            row()
                .gap(12.)
                .child(filter(Filter::Recent, "home-recent", "Recent"))
                .child(filter(Filter::Drafts, "home-drafts", "Drafts"))
                .child(filter(
                    Filter::Checkpoints,
                    "home-checkpoints",
                    "Checkpoints",
                )),
        )
        .child(el().grow(1.));
    if s.home.filter == Filter::Checkpoints {
        return bar.child(checkpoints::usage(s));
    }
    bar.child(el().w(278.).shrink().child(search(&s.home)))
        .child(sorting(s, layer))
}

fn column(weight: f32) -> El {
    row().grow(weight).min_w(0.).pr(16.).items_center()
}

fn heading(home: &Home, label: &str, sort: Sort) -> El {
    let k = &*kit();
    let active = home.sort == sort;
    let (arrow, direction) = if home.descending {
        (&DESCENDING, t("Descending"))
    } else {
        (&ASCENDING, t("Ascending"))
    };
    let label = t(label);
    let name = if active {
        format!("{label}, {direction}")
    } else {
        label.to_owned()
    };
    interactive(
        row()
            .key(if sort == Sort::Name {
                "home-by-name"
            } else {
                "home-direction"
            })
            .gap(8.)
            .h(32.)
            .pr(8.)
            .radius(k.radius.sm)
            .items_center()
            .shrink()
            .role("button")
            .label(name),
        2.,
    )
    .on_press(move |s: &mut Ink| sort_by(s, sort))
    .child(
        text(label)
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .truncate()
            .shrink(),
    )
    .children(active.then(|| icon(arrow, 12.).color(k.c.icon_muted)))
}

fn headers(home: &Home) -> El {
    let k = &*kit();
    let (label, sort) = SORTS
        .iter()
        .copied()
        .find(|(_, sort)| *sort == home.sort && *sort != Sort::Name)
        .unwrap_or(SORTS[0]);
    row()
        .w_full()
        .h(44.)
        .items_center()
        .pr(MENU_WIDTH)
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(column(51.).child(heading(home, "Design", Sort::Name)))
        .child(
            column(28.).child(
                text(t("Location"))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .truncate(),
            ),
        )
        .child(column(21.).child(heading(home, label, sort)))
}

fn preview(home: &Home, entry: &Entry) -> El {
    let k = &*kit();
    let image = entry
        .thumbnail
        .as_ref()
        .and_then(|path| home.pictures.get(path));
    let picture = row()
        .size(52., 42.)
        .clip_rounded(k.radius.md)
        .center()
        .fill(ink().field);
    let picture = match image {
        Some(image) => picture.child(
            el().size(48., 38.)
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        ),
        None => picture.child(icon(&tabs::FILE, 20.).color(k.c.icon_muted)),
    };
    if entry.missing {
        picture.opacity(0.45)
    } else {
        picture
    }
}

fn metadata(entry: &Entry, sort: Sort) -> String {
    if entry.missing {
        return t("File not found").to_owned();
    }
    let time = match sort {
        Sort::Edited => entry.edited,
        Sort::Created => entry.created,
        Sort::Size => return size(entry.size),
        Sort::Name | Sort::Opened => entry.opened,
    };
    if time == 0 {
        "—".to_owned()
    } else {
        ago(time)
    }
}

fn key(place: &Place) -> String {
    match place {
        Place::File(path) => format!("design/{}", path.display()),
        Place::Draft(id) => format!("design/{id}"),
    }
}

fn design(home: &Home, entry: &Entry) -> El {
    let k = &*kit();
    let (folder, location) = match &entry.place {
        Place::File(path) => {
            let folder = path.parent().unwrap_or(path);
            let name = folder.file_name().map_or_else(
                || files::display(folder),
                |name| name.to_string_lossy().into_owned(),
            );
            (name, files::display(path))
        }
        Place::Draft(_) => (t("Drafts").to_owned(), t("Draft").to_owned()),
    };
    let detail = if entry.pages > 1 {
        format!("{location}, {}", tn(entry.pages, "{0} page", "{0} pages"))
    } else {
        location
    };
    let data = k.ty.ui;
    let pressed = entry.clone();
    let menu = entry.place.clone();
    let body = interactive(
        row()
            .key(key(&entry.place))
            .grow(1.)
            .min_w(0.)
            .mx(-ROW_BLEED)
            .pl(ROW_BLEED)
            .pr(ROW_BLEED + MENU_WIDTH)
            .h_full()
            .items_center()
            .radius(k.radius.md)
            .role("button")
            .label(entry.name.as_str())
            .help(detail),
        -2.,
    )
    .on_press(move |s: &mut Ink| open(s, &pressed))
    .on_secondary_press(move |s: &mut Ink, at, _| {
        s.open = Some(Open::Design([at.x, at.y], menu.clone()));
    })
    .child(
        column(51.).gap(16.).child(preview(home, entry)).child(
            text(entry.name.as_str())
                .font(weighted(ink().reading, 500.))
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        ),
    )
    .child(
        column(28.)
            .gap(8.)
            .child(icon(&FOLDER, 16.).color(k.c.icon_muted))
            .child(
                text(folder)
                    .font(data)
                    .color(k.c.text_muted)
                    .truncate()
                    .shrink(),
            ),
    )
    .child(
        column(21.).child(
            text(metadata(entry, home.sort))
                .font(data)
                .color(if entry.missing {
                    k.c.danger.fg
                } else {
                    k.c.text_muted
                })
                .truncate()
                .shrink(),
        ),
    );
    let place = entry.place.clone();
    let action_key = format!("actions/{}", key(&entry.place));
    let more = IconButton::new(&icons::MORE)
        .variant(IconButtonVariant::Ghost)
        .side(36.)
        .help(t("Design actions"))
        .on_press({
            let key = action_key.clone();
            move |_: &mut Ink, tx: &mut Tx| {
                let place = place.clone();
                tx.read_layout(key.clone(), move |s: &mut Ink, rect, _| {
                    if let Some([x, y, w, h]) = rect {
                        s.open = Some(Open::Design([x + w - DESIGN_MENU_WIDTH, y + h + 6.], place));
                    }
                });
            }
        })
        .build(k)
        .key(action_key)
        .label(format!("{}: {}", t("Design actions"), entry.name));
    row()
        .key(format!("row/{}", key(&entry.place)))
        .w_full()
        .h(ROW_HEIGHT)
        .items_center()
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(body)
        .child(
            row()
                .pin(None, Some(0.), Some(0.), Some(0.))
                .w(MENU_WIDTH)
                .items_center()
                .justify_end()
                .child(more),
        )
}

fn placeholder() -> El {
    let k = &*kit();
    col()
        .key("design-placeholder")
        .w_full()
        .role("status")
        .label(t("Loading…"))
        .busy(true)
        .children((0..3).map(|_| {
            row()
                .w_full()
                .h(ROW_HEIGHT)
                .items_center()
                .pr(MENU_WIDTH)
                .child(
                    column(51.)
                        .gap(16.)
                        .child(Skeleton::new().size(52., 42.).radius(k.radius.md).build(k))
                        .child(Skeleton::new().size(112., 10.).build(k)),
                )
                .child(column(28.).child(Skeleton::new().size(90., 9.).build(k)))
                .child(column(21.).child(Skeleton::new().size(76., 9.).build(k)))
        }))
}

fn nothing(home: &Home) -> El {
    let k = &*kit();
    if !home.query.text.trim().is_empty() {
        return col()
            .w_full()
            .items_center()
            .py(36.)
            .gap(12.)
            .child(
                text(t("No matching designs"))
                    .role("status")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(
                Button::new(t("Clear search"))
                    .on_press(|s: &mut Ink| s.home.query.clear())
                    .build(k)
                    .key("home-clear"),
            );
    }
    let (art, title, detail) = if home.filter == Filter::Drafts {
        (
            brand::Art::NoDrafts,
            t("No drafts"),
            t("A new design stays here until you save it to a file."),
        )
    } else {
        (
            brand::Art::HomeEmpty,
            t("Designs you create or open appear here."),
            t("A new design stays here as a draft until you save it."),
        )
    };
    brand::empty(
        art,
        if home.covers.is_some() { 144. } else { 252. },
        title,
        detail,
    )
    .py(16.)
    .child(
        row()
            .mt(12.)
            .gap(8.)
            .items_center()
            .child(
                super::action("New design", &icons::PLUS, true)
                    .control_size(ControlSize::Large)
                    .on_press(tabs::new)
                    .build(k)
                    .key("empty-new"),
            )
            .child(
                Button::new(t("Open…"))
                    .control_size(ControlSize::Large)
                    .on_press(files::open)
                    .build(k)
                    .key("empty-open"),
            ),
    )
}

pub(super) fn view(s: &Ink, layer: &mut Vec<El>) -> El {
    let home = &s.home;
    let out = col().key("designs").w_full().child(toolbar(s, layer));
    if home.filter == Filter::Checkpoints {
        return out.child(checkpoints::list(s, true).mt(24.));
    }
    let out = out.child(headers(home).mt(16.));
    if !home.loaded {
        return out.children(matches!(home.first_load, FirstLoad::Slow).then(placeholder));
    }
    let mut shown = matches(home).peekable();
    if shown.peek().is_none() {
        return out.child(nothing(home));
    }
    out.child(
        col()
            .key("design-list")
            .w_full()
            .children(shown.map(|entry| design(home, entry))),
    )
}
