//! Search and sort the library snapshot. File reads stay on Home's worker.

use crate::wet::Pours;
use crate::widgets::Button;
use ink_owner::{Entry, Place, Sort};
use rune::{El, Icon, Key, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{
    ButtonVariant, IconButton, IconButtonVariant, Menu, MenuItem, Placement, Skeleton, TextInput,
};

use super::{
    DESIGN_MENU_WIDTH, FirstLoad, Home, activity, ago, arrange, chats, checkpoints,
    layout::{self, Layout},
    open, recovery, sample, size,
};
use crate::{
    chat, files, icons,
    icons::icon,
    settings::{t, tf},
    state::{Ink, Open},
    tabs,
    theme::{ink, kit, menu_kit},
};

const WEEK: f32 = 64.;
const SORT_MENU: &str = "home-sort";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Filter {
    Recent,
    Drafts,
    Checkpoints,
    Examples,
}

static LIST: Icon = Icon {
    name: "ink-home-list",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" d="M4 6H20M4 12H20M4 18H20"/>"#,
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
    let trigger = interactive(
        row()
            .key("home-sort")
            .size(68., 28.)
            .center()
            .gap(10.)
            .role("button")
            .label(t("Sort designs")),
        -2.,
    )
    .child(text(t("Sort")).font(k.ty.ui_medium))
    .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.icon_base));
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
    menu.pour(&menu_kit(), layer)
}

fn search(home: &Home) -> El {
    let mut input = TextInput::new(&home.query)
        .leading_icon(&icons::SEARCH)
        .label(t("Find a design"))
        .placeholder(t("Find a design"))
        .text_style(kit().ty.ui)
        .width(None)
        .height(28.)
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
    let field = input
        .build(&kit())
        .key("home-search")
        .fill(ink().field)
        .border(0., kit().c.border_strong);
    if ink().wet.is_some() {
        field.size(210., 28.)
    } else {
        field
    }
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
        layout::matches_query(&query, &entry.name, &location(entry))
    })
}

fn interactive(element: El, focus_offset: f32) -> El {
    let k = &*kit();
    k.interactive(element)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., focus_offset, k.c.border_focus)
}

pub(super) fn toolbar(s: &Ink, layer: &mut Vec<El>, at: Layout) -> El {
    let k = &*kit();
    let wet = ink().wet.is_some();
    let mut bar = row()
        .key("home-filter")
        .w_full()
        .h(28.)
        .items_center()
        .gap(if wet { 0. } else { 2. });
    let filters = [
        (Filter::Recent, "home-recent", "Recent", 62.),
        (Filter::Drafts, "home-drafts", "Drafts", 58.),
        (Filter::Checkpoints, "home-checkpoints", "Checkpoints", 90.),
        (Filter::Examples, "home-examples", "Examples", 76.),
    ];
    let glide = wet && !crate::settings::reduced_motion();
    if glide {
        let mut left = 0.;
        for (choice, _, _, width) in filters {
            if choice == s.home.filter {
                bar = bar.child(
                    el().key("home-filter-highlight")
                        .absolute(left, 0.)
                        .size(width - 1., 28.)
                        .fill(ink().row)
                        .inert()
                        .animated_changes()
                        .animate_layout()
                        .frame_motion(rune::Curve::ease_in_out(0.2)),
                );
                break;
            }
            left += width - 1.;
        }
    }
    for (choice, key, label, width) in filters {
        let active = s.home.filter == choice;
        let mut button = interactive(
            row()
                .key(key)
                .size(
                    if wet { width - 1. } else { width },
                    if wet { 28. } else { 26. },
                )
                .center()
                .role("button")
                .checked(active)
                .label(t(label)),
            -2.,
        );
        if active && !glide {
            button = button.fill(ink().row);
        }
        let button = button
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.home.filter = choice;
                s.home.query.clear();
                if choice == Filter::Checkpoints {
                    checkpoints::refresh(s);
                }
                tx.scroll_into_view("home-top");
            })
            .child(
                text(t(label))
                    .font(if wet { k.ty.ui } else { k.ty.ui_medium })
                    .color(if wet && !active {
                        k.c.text_muted
                    } else {
                        k.c.text_base
                    })
                    .truncate()
                    .shrink(),
            );
        let base = if active { ink().row } else { ink().canvas };
        bar = bar.child(crate::wet::quiet(key, crate::wet::From::Foot, base, button));
    }
    if matches!(s.home.filter, Filter::Checkpoints | Filter::Examples) {
        return bar;
    }
    bar = bar.child(el().grow(1.));
    if !wet {
        bar = bar.child(el().w(180.).child(search(&s.home)));
    }
    bar = bar.child(sorting(s, layer).ml(6.).mr(4.));
    for (list, key, glyph, label) in [
        (false, "home-grid", &icons::LAYOUT_GRID, "Grid view"),
        (true, "home-list", &LIST, "List view"),
    ] {
        let active = s.home.list.unwrap_or(at.latest.is_none()) == list;
        let mut control = interactive(
            row()
                .key(key)
                .size(28., 28.)
                .center()
                .role("button")
                .checked(active)
                .label(t(label))
                .help(t(label)),
            -2.,
        );
        if active {
            control = control.fill(ink().row);
        }
        bar = bar.child(
            control
                .on_press(move |s: &mut Ink| s.home.list = Some(list))
                .child(icon(glyph, 16.).color(k.c.icon_base)),
        );
    }
    if wet {
        bar.child(search(&s.home).ml(8.))
    } else {
        bar
    }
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
            .help_when_truncated(label)
            .truncate()
            .shrink(),
    )
    .children(active.then(|| icon(arrow, 12.).color(k.c.icon_muted)))
}

fn headers(home: &Home, width: f32) -> El {
    let k = &*kit();
    let (label, sort) = SORTS
        .iter()
        .copied()
        .find(|(_, sort)| *sort == home.sort && *sort != Sort::Name)
        .unwrap_or(SORTS[0]);
    row()
        .key("home-list-headers")
        .w_full()
        .h(32.)
        .mb(4.)
        .items_center()
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(heading(home, "Design", Sort::Name).pl(8.).w(115.))
        .child(
            text(t("Location"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .absolute((width * 0.44).floor(), 7.),
        )
        .child(
            heading(home, label, sort)
                .w(125.)
                .absolute((width * 0.69).floor(), 0.),
        )
}

pub(super) fn picture(home: &Home, entry: &Entry, w: f32, h: f32) -> El {
    let k = &*kit();
    let area = row().size(w, h).center().clip_rounded(0.);
    match entry
        .thumbnail
        .as_ref()
        .and_then(|path| home.pictures.get(path))
    {
        Some(image) => area.child(el().size(w, h).pixels_fit(image.pixels(), SurfaceFit::Fit)),
        None => area
            .fill(ink().field)
            .child(icon(&tabs::FILE, 20.).color(k.c.icon_muted)),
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
        timestamp(time, false)
    }
}

pub(super) fn key(place: &Place) -> String {
    match place {
        Place::File(path) => format!("design/{}", path.display()),
        Place::Draft(id) => format!("design/{id}"),
    }
}

fn location(entry: &Entry) -> String {
    match &entry.place {
        Place::File(path) => files::display(path),
        Place::Draft(_) => t("Drafts").to_owned(),
    }
}

fn folder(entry: &Entry) -> String {
    match &entry.place {
        Place::File(path) => {
            let folder = path.parent().unwrap_or(path);
            folder.file_name().map_or_else(
                || files::display(folder),
                |name| name.to_string_lossy().into_owned(),
            )
        }
        Place::Draft(_) => t("Drafts").to_owned(),
    }
}

fn short_path(entry: &Entry) -> String {
    if let Place::File(path) = &entry.place
        && let Some(file) = path.file_name()
    {
        return format!("{} / {}", folder(entry), file.to_string_lossy());
    }
    location(entry)
}

pub(super) fn more(entry: &Entry) -> El {
    let place = entry.place.clone();
    let action_key = format!("actions/{}", key(&entry.place));
    IconButton::new(&icons::MORE)
        .variant(IconButtonVariant::Ghost)
        .side(28.)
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
        .build(&kit())
        .key(action_key)
        .label(format!("{}: {}", t("Design actions"), entry.name))
}

pub(super) fn open_target(body: El, entry: &Entry) -> El {
    let pressed = entry.clone();
    let menu = entry.place.clone();
    let mut target = interactive(
        body.key(key(&entry.place))
            .role("button")
            .label(entry.name.as_str())
            .help(location(entry)),
        -2.,
    );
    if entry.missing {
        target = target.description(t("File not found"));
    }
    target
        .on_press(move |s: &mut Ink| open(s, &pressed))
        .on_secondary_press(move |s: &mut Ink, at, _| {
            s.open = Some(Open::Design([at.x, at.y], menu.clone()))
        })
}

fn list_row(home: &Home, entry: &Entry, width: f32) -> El {
    let k = &*kit();
    let split = (width * 0.44).floor();
    let date = (width * 0.69).floor();
    let body = row()
        .w_full()
        .h(56.)
        .items_center()
        .pl(8.)
        .gap(16.)
        .child(picture(home, entry, 72., 36.))
        .child(
            text(entry.name.as_str())
                .font(k.ty.ui_medium)
                .w(split - 108.)
                .truncate(),
        )
        .child(
            text(folder(entry))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .absolute(split, 19.)
                .w(date - split - 12.)
                .truncate(),
        )
        .child(
            text(metadata(entry, home.sort))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .absolute(date, 19.)
                .w(width - date - WEEK - 40.)
                .truncate(),
        );
    row()
        .key(format!("row/{}", key(&entry.place)))
        .w_full()
        .h(56.)
        .child(open_target(body, entry).hover(k.c.hover))
        .child(activity::week(home, entry).absolute(width - 100., 14.))
        .child(more(entry).pin(None, Some(14.), Some(0.), None))
}

fn card(home: &Home, entry: &Entry, width: f32, active: Option<&chats::Activity>) -> El {
    let k = &*kit();
    let wet = ink().wet.is_some();
    let height = if wet { 174. } else { 176. };
    let agent = active
        .and_then(|a| a.waiting.as_ref().or(a.working.as_ref()))
        .map(|(_, conversation)| conversation);
    let subtitle = match agent {
        Some(agent) if agent.waiting => tf("{0} waits for you", &[&agent.name]),
        Some(agent) => format!("{}, {}", agent.name, agent.status.unwrap_or(t("Working"))),
        None => metadata(entry, home.sort),
    };
    let image = if entry.missing {
        row()
            .size(width, 132.)
            .fill(ink().field)
            .center()
            .child(icon(&icons::ALERT, 20.).color(k.c.icon_muted))
    } else {
        picture(home, entry, width, 132.)
    };
    let body = col()
        .size(width, height)
        .child(crate::wet::edged(key(&entry.place), |edge| {
            image.children(edge)
        }))
        .child(
            text(entry.name.as_str())
                .absolute(0., if wet { 140. } else { 138. })
                .w(width - WEEK)
                .font(k.ty.ui_medium)
                .truncate(),
        )
        .child(
            text(subtitle)
                .absolute(0., if wet { 158. } else { 156. })
                .w(width - WEEK)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate(),
        )
        .child(
            row()
                .absolute(6., 100.)
                .size(182., 26.)
                .px(8.)
                .items_center()
                .fill(k.c.bg_base)
                .group_opacity(0., 1.)
                .child(text(short_path(entry)).font(k.ty.ui).truncate().shrink()),
        );
    let fade = rune::Curve::tween(0.18, rune::Easing::EASE_OUT);
    let edge = el()
        .absolute(0., 0.)
        .size(width, 132.)
        .border(2., rune::Color::srgb(0x0a2bff))
        .group_opacity(0., 1.)
        .group_motion(fade, fade);
    col()
        .key(format!("card/{}", key(&entry.place)))
        .size(width, height)
        .hover_group_focus()
        .child(open_target(body, entry))
        .children(ink().wet.is_none().then_some(edge))
        .child(if let (Some(agent), Some(wet)) = (agent, ink().wet) {
            chat::agent_drop(agent.pair.unwrap_or_else(|| wet.agent(&agent.name)), 22.)
                .absolute(width - 19., 137.)
                .inert()
        } else {
            activity::week(home, entry).absolute(width - WEEK, 144.)
        })
        .child(
            more(entry)
                .absolute(width - 34., 6.)
                .fill(ink().row)
                .group_opacity(0., 1.),
        )
}

fn timestamp(ms: u64, clock: bool) -> String {
    let Ok(value) = i64::try_from(ms) else {
        return "—".into();
    };
    if ms == 0 {
        return "—".into();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let date = rune::LocalTime::at(value);
    let today = rune::LocalTime::at(now);
    if (date.year, date.month, date.day) == (today.year, today.month, today.day) {
        if !clock && value <= now {
            return ago(ms);
        }
        return format!("{:02}:{:02}", date.hour, date.minute);
    }
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

fn latest(home: &Home, entry: &Entry, width: f32, height: f32) -> El {
    let k = &*kit();
    let preview = layout::preview_width(width);
    let pressed = entry.clone();
    let menu = entry.place.clone();
    let mut details = col()
        .size(width - preview, height)
        .px(24.)
        .pt(24.)
        .border_sides([0., 0., 0., 1.], k.c.border_base)
        .child(
            text(entry.name.as_str())
                .font(ink().display)
                .w_full()
                .truncate()
                .help(entry.name.as_str()),
        )
        .child(
            text(short_path(entry))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .w_full()
                .mt(6.)
                .help(location(entry)),
        );
    for (i, (label, value)) in [
        ("Last opened", timestamp(entry.opened, false)),
        ("Last edited", timestamp(entry.edited, true)),
        ("Pages", entry.pages.to_string()),
        ("Layers", entry.layers.to_string()),
    ]
    .into_iter()
    .enumerate()
    {
        details = details.child(
            row()
                .absolute(24., 98. + 24. * i as f32)
                .w(width - preview - 48.)
                .items_center()
                .child(
                    text(t(label))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .child(
                    text(value)
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .truncate()
                        .shrink(),
                ),
        );
    }
    let buttons = row()
        .pin(
            Some(24.),
            None,
            Some(24.),
            Some(if height >= 320. { 28. } else { 20. }),
        )
        .gap(10.)
        .items_center()
        .child(
            Button::new(t("Open design"))
                .variant(ButtonVariant::Contrast)
                .on_press(move |s: &mut Ink| open(s, &pressed))
                .build(k)
                .key("home-open-latest")
                .grow(1.)
                .min_w(0.),
        )
        .child(more(entry));
    row()
        .key("home-latest")
        .size(width, height)
        .border(1., k.c.border_base)
        .on_secondary_press(move |s: &mut Ink, at, _| {
            s.open = Some(Open::Design([at.x, at.y], menu.clone()))
        })
        .child(open_target(picture(home, entry, preview, height), entry))
        .child(details.child(buttons))
}

fn placeholder(at: Layout, list: bool) -> El {
    let k = &*kit();
    let body = col()
        .key("design-placeholder")
        .w_full()
        .role("status")
        .label(t("Loading…"))
        .busy(true);
    if list {
        return body.children((0..3).map(|_| {
            row()
                .h(56.)
                .gap(16.)
                .items_center()
                .child(Skeleton::new().size(72., 36.).build(k))
                .child(Skeleton::new().size(140., 12.).build(k))
        }));
    }
    body.child(row().gap(at.gap).children((0..at.columns).map(|_| {
        col()
            .gap(10.)
            .child(Skeleton::new().size(at.card, 132.).build(k))
            .child(Skeleton::new().size(140., 12.).build(k))
    })))
}

pub(super) fn empty(title: &str, detail: &str) -> El {
    let k = &*kit();
    col()
        .w_full()
        .pt(34.)
        .items_center()
        .gap(10.)
        .child(
            text(title)
                .role("status")
                .font(ink().panel_title)
                .color(k.c.text_base),
        )
        .child(
            text(detail)
                .font(ink().reading)
                .color(k.c.text_muted)
                .wrap(),
        )
}

fn nothing(home: &Home, width: f32) -> El {
    let k = &*kit();
    if !home.query.text.trim().is_empty() {
        let clear = Button::new(t("Clear search"))
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                s.home.query.clear();
                tx.focus("home-search", true);
            })
            .build(k)
            .key("home-clear")
            .w(116.);
        if ink().wet.is_some() {
            return empty(
                t("No matching designs"),
                t("Try another name or start a new design."),
            )
            .child(
                row().mt(9.).gap(8.).child(clear).child(
                    Button::new(t("Create phone sheet"))
                        .variant(ButtonVariant::Contrast)
                        .on_press(super::start::from_search)
                        .build(k)
                        .key("home-make-search"),
                ),
            );
        }
        return empty(t("No matching designs"), t("Try another name or location."))
            .child(clear.mt(9.));
    }
    let drafts = home.filter == Filter::Drafts;
    let (title, detail) = if drafts {
        (
            "No drafts",
            "A new design stays here until you save it to a file.",
        )
    } else if ink().wet.is_some() {
        (
            "Draw a box or ask for something",
            "Choose a size in New sheet or start a conversation in Chats.",
        )
    } else {
        (
            "No recent designs",
            "Designs you create or open appear here.",
        )
    };
    empty(t(title), t(detail))
        .child(
            row()
                .mt(9.)
                .gap(8.)
                .child(
                    Button::new(t("New design"))
                        .variant(ButtonVariant::Contrast)
                        .on_press(tabs::new)
                        .build(k)
                        .key("empty-new")
                        .w(108.),
                )
                .child(
                    Button::new(t("Open file"))
                        .on_press(files::open)
                        .build(k)
                        .key("empty-open")
                        .w(108.),
                ),
        )
        .children(
            (!drafts && !home.dismissed && ink().wet.is_none())
                .then(|| sample::view(&home.covers, width, home.scale, true).mt(34.)),
        )
}

pub(super) fn view(s: &Ink, at: Layout) -> El {
    let home = &s.home;
    let mut out = col().key("home-top").w_full();
    if home.filter == Filter::Examples {
        return out.child(sample::view(&home.covers, at.width, home.scale, false).mt(20.));
    }
    if let Err(error) = &s.library {
        return out.child(
            empty(
                t("Drafts, recent designs and recovery are unavailable"),
                error,
            )
            .role("alert")
            .child(
                Button::new(t("Open file"))
                    .variant(ButtonVariant::Contrast)
                    .on_press(files::open)
                    .build(&kit())
                    .key("empty-open")
                    .mt(8.)
                    .w(112.),
            ),
        );
    }
    if home.filter == Filter::Checkpoints {
        return out.child(checkpoints::home(s));
    }
    let list = home.list.unwrap_or(at.latest.is_none());
    let recent = home.filter == Filter::Recent && home.query.text.trim().is_empty();
    let recovered: Vec<_> = home
        .recoveries
        .iter()
        .filter(|work| recent && home.is_listed(work))
        .collect();
    if !recovered.is_empty() {
        out = out.child(recovery::view(s, &recovered, at.width));
    }
    if let Some(error) = &home.entry_error {
        return out.child(empty(t("Your designs couldn’t be listed"), error).role("alert"));
    }
    if !home.loaded || !home.settled() {
        return out
            .children(matches!(home.first_load, FirstLoad::Slow).then(|| placeholder(at, list)));
    }
    let mut shown: Vec<_> = matches(home).collect();
    let active = chats::activity(s);
    if !recovered.is_empty() {
        if shown.is_empty() {
            return out;
        }
        if recovered.len() > 1 {
            out = out.child(text(t("Recent")).font(kit().ty.ui_medium).mt(22.).mb(16.));
        } else {
            out = out.gap(24.);
        }
    } else if shown.is_empty() {
        return out.child(nothing(home, at.width));
    } else if recent
        && let Some(height) = at.latest
        && let Some(index) = shown
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.missing && e.opened != 0)
            .max_by_key(|(_, e)| e.opened)
            .map(|(i, _)| i)
    {
        let first = shown.remove(index);
        let gap = if at.docked { 24. } else { 16. };
        out = if ink().wet.is_some() {
            out.child(
                activity::featured(s, first, at.width, height, active.get(&first.place)).mb(gap),
            )
        } else {
            out.child(latest(home, first, at.width, height))
                .child(activity::today(home, first, at.width).mb(gap))
        };
    }
    if shown.is_empty() {
        return out;
    }
    let designs = col().key("design-list").w_full();
    out.child(if list {
        designs.child(headers(home, at.width)).children(
            shown
                .into_iter()
                .map(|entry| list_row(home, entry, at.width)),
        )
    } else {
        designs
            .gap(if ink().wet.is_some() { 20. } else { 16. })
            .children(shown.chunks(at.columns).map(|entries| {
                row()
                    .key(format!("grid/{}", key(&entries[0].place)))
                    .gap(at.gap)
                    .children(
                        entries
                            .iter()
                            .map(|entry| card(home, entry, at.card, active.get(&entry.place))),
                    )
            }))
    })
}
