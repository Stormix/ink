//! Page navigation and actions in the Layers panel.

use crate::wet::{self, Pours};
use std::borrow::Cow;

use ink_model::{Command, Page};
use rune::{
    El, GrowthSpec, Key, LineCap, ScrollSpec, Shape, TextEdit, Tx, col, el, row, text, text_input,
};
use rune_kit::{Menu, MenuItem, Placement, Popover};

pub use crate::state::pages::Pages;
use crate::state::pages::{Dragged, Naming, PageMap};
use crate::{
    canvas, files, icons,
    icons::icon,
    settings::{Action, Group, ready, show_tab, t, tf},
    state::{Ink, LeftTab, Open, new_id},
    tabs,
    theme::space::EDGE,
    theme::{ink, kit, menu_kit},
    widgets::{mini, mini_action},
};

const NAME: &str = "page-name";

pub const ACTIONS: &[Action] = &[
    Action {
        id: "page-new",
        title: "New page",
        group: Group::Pages,
        keys: "",
        words: "add create",
        ready: ready::document,
        run: create,
    },
    Action {
        id: "page-rename",
        title: "Rename page",
        group: Group::Pages,
        keys: "",
        words: "name title",
        ready: ready::document,
        run: rename_active,
    },
    Action {
        id: "page-duplicate",
        title: "Duplicate page",
        group: Group::Pages,
        keys: "",
        words: "copy clone",
        ready: ready::document,
        run: duplicate_active,
    },
    Action {
        id: "page-export",
        title: "Export page…",
        group: Group::Pages,
        keys: "",
        words: "save separate file split",
        ready: ready::document,
        run: export_active,
    },
    Action {
        id: "page-delete",
        title: "Delete page",
        group: Group::Pages,
        keys: "",
        words: "remove",
        ready: several,
        run: delete_active,
    },
    Action {
        id: "page-next",
        title: "Next page",
        group: Group::Pages,
        keys: "Ctrl+PageDown",
        words: "switch",
        ready: several,
        run: next_page,
    },
    Action {
        id: "page-previous",
        title: "Previous page",
        group: Group::Pages,
        keys: "Ctrl+PageUp",
        words: "switch back",
        ready: several,
        run: previous_page,
    },
];

fn several(s: &Ink) -> Result<(), &'static str> {
    ready::document(s)?;
    if s.full().pages.len() < 2 {
        return Err("This design has one page");
    }
    Ok(())
}

fn index(s: &Ink, id: &str) -> Option<usize> {
    s.full().pages.iter().position(|page| page.id == id)
}

fn current(s: &Ink) -> Option<&Page> {
    index(s, &s.page_id).map(|at| &s.full().pages[at])
}

pub fn show(s: &mut Ink, id: &str) {
    s.show_page(id);
}

pub fn next_page(s: &mut Ink, _: &mut Tx) {
    step(s, 1);
}

pub fn previous_page(s: &mut Ink, _: &mut Tx) {
    step(s, -1);
}

pub fn follow(s: &mut Ink, tx: &mut Tx) -> bool {
    if s.at_home || !s.layers_open || s.left_tab != LeftTab::Layers {
        s.pages.followed = None;
        return false;
    }
    if s.pages
        .followed
        .as_ref()
        .is_some_and(|(tab, id)| *tab == s.tab_id && *id == s.page_id)
    {
        return false;
    }
    s.pages.followed = Some((s.tab_id, s.page_id.clone()));
    reveal(&s.page_id, tx);
    true
}

fn reveal(id: &str, tx: &mut Tx) {
    tx.scroll_into_view_in("page-list", format!("page/{id}"));
}

fn step(s: &mut Ink, by: isize) {
    if let Some(at) = index(s, &s.page_id) {
        let count = s.full().pages.len() as isize;
        let next = (at as isize + by).rem_euclid(count) as usize;
        let id = s.full().pages[next].id.clone();
        s.show_page(&id);
    }
}

pub fn create(s: &mut Ink, _: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let pages = &s.full().pages;
    let name = (pages.len() + 1..)
        .map(|n| tf("Page {0}", &[&n.to_string()]))
        .find(|name| pages.iter().all(|page| page.name != *name))
        .unwrap_or_default();
    let id = new_id("page");
    let command = Command::CreatePage {
        id: id.clone(),
        name,
    };
    if s.apply("Add page", vec![command]) {
        s.show_page(&id);
    }
}

fn duplicate(s: &mut Ink, id: &str, _: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let Some(at) = index(s, id) else { return };
    let new = new_id("page");
    let command = Command::DuplicatePage {
        id: id.into(),
        new_id: new.clone(),
        name: tf("{0} copy", &[&s.full().pages[at].name]),
    };
    if s.apply("Duplicate page", vec![command]) {
        s.show_page(&new);
    }
}

pub fn duplicate_active(s: &mut Ink, tx: &mut Tx) {
    let id = s.page_id.clone();
    duplicate(s, &id, tx);
}

fn delete(s: &mut Ink, id: &str) {
    let Some(at) = index(s, id) else { return };
    let pages = &s.full().pages;
    if pages.len() < 2 {
        s.say(t("A design needs at least one page"), "");
        return;
    }
    let beside = pages[if at + 1 < pages.len() { at + 1 } else { at - 1 }]
        .id
        .clone();
    let shown = s.page_id == id;
    if shown && !s.show_page(&beside) {
        return;
    }
    let deleted = s.apply("Delete page", vec![Command::DeletePage { id: id.into() }]);
    if shown && !deleted {
        // Keep the reason on screen while going back.
        let notice = s.notice.take();
        s.show_page(id);
        s.notice = notice;
    }
}

pub fn delete_active(s: &mut Ink, _: &mut Tx) {
    let id = s.page_id.clone();
    delete(s, &id);
}

pub fn export_active(s: &mut Ink, tx: &mut Tx) {
    let id = s.page_id.clone();
    files::export_page(s, &id, "ink", tx);
}

fn reorder(s: &mut Ink, id: &str, index: usize) {
    let id = id.to_owned();
    s.apply("Reorder pages", vec![Command::ReorderPage { id, index }]);
}

fn drop_beside(s: &mut Ink, moved: &str, target: &str, after: bool) {
    let (Some(from), Some(to)) = (index(s, moved), index(s, target)) else {
        return;
    };
    let gap = to + usize::from(after);
    let to = gap - usize::from(from < gap);
    if from != to {
        reorder(s, moved, to);
    }
}

pub fn rename_active(s: &mut Ink, tx: &mut Tx) {
    let id = s.page_id.clone();
    rename(s, &id, tx);
}

fn rename(s: &mut Ink, id: &str, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let Some(at) = index(s, id) else { return };
    let name = s.full().pages[at].name.clone();
    show_tab(s, LeftTab::Layers);
    s.pages.naming = Some(Naming {
        page: id.into(),
        edit: TextEdit::new(name.clone()),
        base: s.revision(),
        name,
    });
    reveal(id, tx);
    tx.focus_when_shown(NAME, false);
}

pub fn finish_naming(s: &mut Ink) -> bool {
    let Some(naming) = s.pages.naming.take() else {
        return true;
    };
    let name = naming.edit.text.trim().to_owned();
    if name.is_empty() || name == naming.name || index(s, &naming.page).is_none() {
        return true;
    }
    let id = naming.page;
    s.apply_from(
        naming.base,
        "Rename page",
        vec![Command::RenamePage { id, name }],
    )
}

pub fn button_width(s: &Ink) -> f32 {
    let name = current(s).map_or("", |page| page.name.as_str());
    let extra = if ink().wet.is_some() { 10. } else { 0. };
    (66. + extra + rune::text::measure(name, &[], ink().tab_label, None).0).clamp(85.88, 186.)
}

pub fn button(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let name = current(s).map_or("", |page| page.name.as_str());
    let open = s.open == Some(Open::Select("page-picker"));
    let wet = ink().wet;
    let glyph = if wet.is_some() && current(s).is_some() {
        page_preview(&s.page_map(&s.page_id), 21., 12.)
    } else {
        icon(&tabs::FILE, 16.).color(k.c.icon_muted)
    };
    let trigger = k
        .interactive(row().key("page"))
        .h(if wet.is_some() { 28. } else { 32. })
        .w_full()
        .pl(if wet.is_some() { 10. } else { 8. })
        .pr(8.)
        .gap(if wet.is_some() { 9. } else { 6. })
        .items_center()
        .role("button")
        .label(t("Pages"))
        .help(name)
        .focusable(true)
        .focus_ring(2., -2., k.c.border_focus)
        .keyboard_focus_only()
        .child(glyph)
        .child(
            text(name)
                .font(ink().tab_label)
                .color(k.c.text_base)
                .min_w(0.)
                .grow(1.)
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.icon_muted));
    let trigger = if open && let Some(wet) = wet {
        trigger.fill(wet.blue)
    } else {
        wet::quiet("page-trigger", wet::From::Foot, k.c.layer_01, trigger)
    };
    if wet.is_some() {
        return crate::widgets::pass_wheel(
            crate::widgets::bar("page-bar")
                .px(3.)
                .child(page_picker(s, layer, open, trigger)),
        );
    }
    let mut menu = Menu::new("page-picker")
        .label(t("Pages"))
        .open(open)
        .trigger(trigger)
        .placement(rune_kit::Placement::TopStart)
        .gutter(6.)
        .min_width(212.)
        .max_width(320.)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select("page-picker")))
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        for page in &s.full().pages {
            let id = page.id.clone();
            menu = menu.item(
                MenuItem::new(page.name.clone())
                    .checked(id == s.page_id)
                    .on_select_tx(move |s: &mut Ink, tx| {
                        s.open = None;
                        show(s, &id);
                        tx.blur();
                    }),
            );
        }
        menu = menu.separator().item(
            Action::find("page-new")
                .unwrap()
                .menu_item("New page")
                .icon(&icons::PLUS),
        );
    }
    crate::widgets::pass_wheel(
        crate::widgets::bar("page-bar").child(menu.pour_up(&menu_kit(), layer)),
    )
}

fn page_preview(map: &PageMap, width: f32, height: f32) -> El {
    let mut shape = Shape::new();
    let color = kit().c.icon_muted;
    if let Some(area) = map.area {
        let scale = (width / area.width.max(1.)).min(height / area.height.max(1.));
        for mark in &map.marks {
            let w = (mark.width * scale).clamp(1., width);
            let h = (mark.height * scale).clamp(1., height);
            let x = ((mark.x - area.x) * scale).clamp(0., width - w);
            let y = ((mark.y - area.y) * scale).clamp(0., height - h) + h / 2.;
            shape = shape.line([x, y], [x + w, y], h, LineCap::Butt, color);
        }
    }
    el().key("map")
        .size(width, height)
        .shrink_by(0.)
        .shape(shape)
}

fn page_picker(s: &Ink, layer: &mut Vec<El>, open: bool, trigger: El) -> El {
    const TILE: f32 = 85.6;
    const ADD: f32 = 58.;
    const GAP: f32 = 2.;
    const STRIP: &str = "page-picker-strip";
    let k = &*kit();
    let pages = &s.full().pages;
    let width = (16. + (TILE + GAP) * pages.len() as f32 + ADD).min(s.view.size[0] - 16.);
    let focus = |tx: &mut Tx, at: usize| {
        let key = format!("page-choice/{at}");
        tx.scroll_into_view_in(STRIP, key.clone());
        tx.focus_when_shown(key, tx.by_keys());
    };
    let trigger =
        trigger
            .expanded(open)
            .press_on_return()
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.open = (!open).then_some(Open::Select("page-picker"));
                if !open {
                    focus(tx, index(s, &s.page_id).unwrap_or_default());
                }
            });
    let mut popup = Popover::new("page-picker")
        .label(t("Pages"))
        .open(open)
        .trigger(trigger)
        .focus_return_key("page")
        .content_key("page-picker-menu")
        .placement(Placement::TopStart)
        .gutter(9.)
        .width(width)
        .padding(8.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        let last = pages.len();
        let tile = |i: usize, title: &str, active: bool| {
            k.interactive(
                col()
                    .key(format!("page-choice/{i}"))
                    .h(88.)
                    .shrink_by(0.)
                    .role("button")
                    .label(title)
                    .help(title)
                    .focusable(true)
                    .focus_selected(active)
                    .press_on_return()
                    .focus_ring(1.5, -1.5, k.c.border_focus)
                    .keyboard_focus_only()
                    .on_key(move |_: &mut Ink, e, tx| {
                        let at = match e.key {
                            Key::Home => 0,
                            Key::End => last,
                            Key::Left | Key::Up => i.checked_sub(1).unwrap_or(last),
                            Key::Right | Key::Down => (i + 1) % (last + 1),
                            _ => return false,
                        };
                        focus(tx, at);
                        true
                    }),
            )
        };
        let mut choices = row().gap(GAP).shrink_by(0.);
        for (i, page) in pages.iter().enumerate() {
            let id = page.id.clone();
            let active = id == s.page_id;
            let base = if active {
                ink().wet.unwrap().chosen
            } else {
                k.c.layer_01
            };
            let choice = tile(i, &page.name, active)
                .w(TILE)
                .px(14.)
                .pt(16.)
                .gap(11.)
                .fill(base)
                .a11y_selected(active)
                .child(page_preview(&s.page_map(&id), TILE - 28., 32.))
                .child(
                    text(&page.name)
                        .font(ink().tab_label)
                        .color(k.c.text_muted)
                        .truncate(),
                )
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    s.open = None;
                    show(s, &id);
                    tx.focus("page", tx.by_keys());
                });
            choices = choices.child(wet::quiet(
                format!("page-picker/{}", page.id),
                wet::From::Foot,
                base,
                choice,
            ));
        }
        let add = tile(last, t("New page"), false)
            .w(ADD)
            .center()
            .child(icon(&icons::PLUS, 16.).color(k.c.icon_muted))
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                s.open = None;
                create(s, tx);
                tx.focus("page", tx.by_keys());
            });
        popup = popup.child(
            row()
                .key(STRIP)
                .w_full()
                .h(88.)
                .scroll_x()
                .focus_group()
                .child(choices.child(wet::quiet(
                    "page-picker/new",
                    wet::From::Foot,
                    k.c.layer_01,
                    add,
                ))),
        );
    }
    popup.pour_up(k, layer)
}

const ROW: f32 = 28.;
const BOTTOM: f32 = 12.;
const MAX_ROWS: usize = 6;

fn rows_height(s: &Ink) -> f32 {
    let available = (s.left_body() / 3. / ROW).floor().max(1.) as usize;
    let count = s.full().pages.len().min(MAX_ROWS).min(available);
    ROW * count as f32
}

pub fn height(s: &Ink) -> f32 {
    ROW + rows_height(s) + BOTTOM
}

pub fn list(s: &Ink) -> El {
    let k = &*kit();
    let rows = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        s.full().pages.len(),
        ROW,
        |s: &Ink, i| Cow::Owned(format!("page/{}", s.full().pages[i].id)),
        |s: &Ink, i| line(s, &s.full().pages[i]),
    );
    let add = mini_action(&icons::PLUS, "page-new").map(|button| {
        if ink().wet.is_some() {
            button.size(24., 24.)
        } else {
            button
        }
    });
    col()
        .key("pages")
        .w_full()
        .h(height(s))
        .shrink_by(0.)
        .pb(BOTTOM)
        .child(crate::layers::section_title("Pages", add))
        .child(
            k.scroll_bar(
                col()
                    .key("page-list")
                    .w_full()
                    .h(rows_height(s))
                    .scroll(ScrollSpec::default())
                    .role("listbox")
                    .label(t("Pages"))
                    .focus_group()
                    .child(rows),
            ),
        )
}

fn small_map(map: &PageMap, shown: bool) -> El {
    let k = &*kit();
    let color = if shown { ink().on_row } else { k.c.text_faint };
    let mut shape = Shape::new();
    if let Some(area) = map.area {
        let scale = (18. / area.width.max(1.)).min(12. / area.height.max(1.));
        for mark in &map.marks {
            let w = (mark.width * scale).round().clamp(1., 18.);
            let h = (mark.height * scale).round().clamp(1., 12.);
            let x = (13. + (mark.x - area.x - area.width / 2.) * scale)
                .round()
                .clamp(4., 22. - w);
            let y = (9. + (mark.y - area.y - area.height / 2.) * scale)
                .round()
                .clamp(3., 15. - h)
                + h / 2.;
            shape = shape.line([x, y], [x + w, y], h, LineCap::Butt, color);
        }
    }
    el().key("map")
        .size(26., 18.)
        .shrink_by(0.)
        .fill(if shown {
            k.c.layer_02
        } else {
            ink().context.cell
        })
        .shape(shape)
}

fn line(s: &Ink, page: &Page) -> El {
    let k = &*kit();
    let shown = page.id == s.page_id;
    let color = if shown { ink().on_row } else { k.c.text_weak };
    let map = s.page_map(&page.id);
    let id = || page.id.clone();
    let name = match &s.pages.naming {
        Some(naming) if naming.page == page.id => name_field(&naming.edit),
        _ => text(page.name.as_str())
            .font(if shown { k.ty.ui_medium } else { k.ty.ui })
            .min_w(0.)
            .color(color)
            .truncate()
            .grow(1.),
    };
    let wet = ink().wet.is_some();
    let mut out = row()
        .key(format!("page/{}", page.id))
        .h(ROW)
        .px(if wet { EDGE / 2. } else { EDGE })
        .gap(10.)
        .items_center()
        .hover_group_focus()
        .role("option")
        .a11y_selected(shown)
        .label(page.name.as_str())
        .focusable(true)
        .focus_selected(shown)
        .focus_ring(1., -1., k.c.border_focus)
        .keyboard_focus_only()
        .press_on_return()
        .on_key_any(|e, tx| match e.key {
            Key::Escape => {
                tx.blur();
                true
            }
            Key::Left | Key::Right => true,
            _ => false,
        })
        .on_press({
            let id = id();
            move |s: &mut Ink, tx: &mut Tx| {
                if s.pages.naming.as_ref().is_some_and(|n| n.page == id) {
                    return;
                }
                finish_naming(s);
                if tx.press_clicks() == 2 {
                    rename(s, &id, tx);
                } else {
                    s.show_page(&id);
                }
            }
        })
        .on_secondary_press({
            let id = id();
            move |s: &mut Ink, at, _| {
                finish_naming(s);
                s.open = Some(Open::Page([at.x, at.y], id.clone()));
            }
        })
        .drag_payload(Dragged(id()))
        .drag_preview_label(page.name.as_str())
        .accepts_payload(|_: &Ink, payload| payload.is::<Dragged>())
        .on_payload_hover({
            let id = id();
            move |s: &mut Ink, hover, _| {
                s.pages.drop = hover.point().map(|p| (id.clone(), p.y > p.h / 2.));
            }
        })
        .on_payload_drop({
            let id = id();
            move |s: &mut Ink, payload, e, _| {
                s.pages.drop = None;
                if let Some(Dragged(moved)) = payload.downcast_ref() {
                    drop_beside(s, moved, &id, e.y > e.h / 2.);
                }
            }
        })
        .child(small_map(&map, shown))
        .child(name);
    out = if wet {
        let base = if shown { ink().row } else { k.c.bg_base };
        let control = out.grow(1.).min_w(0.).fill(base);
        if s.pages.naming.as_ref().is_some_and(|n| n.page == page.id) {
            control
        } else {
            wet::row(
                format!("page/{}/{}", s.tab_id, page.id),
                base,
                color,
                control,
            )
        }
    } else if shown {
        out.w_full().fill(ink().row)
    } else {
        out.w_full().hover(k.c.hover)
    };
    for other in canvas::others(s)
        .filter(|other| other.page_id == page.id)
        .take(3)
    {
        out = out.child(crate::layers::session_mark(s, other));
    }
    let mut digits = map.count.to_string();
    for at in (1..digits.len()).rev().skip(2).step_by(3) {
        digits.insert(at, ',');
    }
    let count = text(digits).key("count").font(k.ty.mono).color(if shown {
        k.c.text_weak
    } else {
        k.c.text_faint
    });
    if shown {
        out = out.child(count.group_opacity(1., 0.)).child(
            mini(
                "page-actions".into(),
                &icons::MORE,
                "Page actions",
                |s, tx| {
                    finish_naming(s);
                    tx.read_layout("page-actions", |s: &mut Ink, rect, _| {
                        if let Some([x, y, w, h]) = rect {
                            s.open = Some(Open::Page(
                                [x + w - MENU_WIDTH, y + h + 4.],
                                s.page_id.clone(),
                            ));
                        }
                    });
                },
            )
            .size(if wet { 24. } else { 22. }, if wet { 24. } else { 22. })
            .pin(
                None,
                Some(if wet { 2. } else { 3. }),
                Some(if wet { 4. } else { EDGE - 4. }),
                None,
            )
            .group_opacity(0., 1.),
        );
    } else {
        out = out.child(count);
    }
    if let Some((_, after)) = s.pages.drop.as_ref().filter(|(id, _)| *id == page.id) {
        let [top, bottom] = if *after {
            [None, Some(0.)]
        } else {
            [Some(0.), None]
        };
        out = out.child(
            el().key("drop")
                .pin(Some(6.), top, Some(6.), bottom)
                .h(2.)
                .fill(ink().selection),
        );
    }
    if wet {
        row().w_full().h(ROW).px(EDGE / 2.).child(out)
    } else {
        out
    }
}

fn name_field(edit: &TextEdit) -> El {
    let k = &*kit();
    text_input(edit, k.ty.ui)
        .key(NAME)
        .single_line()
        .grow(1.)
        .min_w(0.)
        .color(k.c.text_base)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(true)
        .label(t("Page name"))
        .on_edit(|s: &mut Ink| {
            let naming = s.pages.naming.get_or_insert_with(|| Naming {
                page: String::new(),
                name: String::new(),
                base: 0,
                edit: TextEdit::new(""),
            });
            &mut naming.edit
        })
        .on_submit(|s: &mut Ink, tx| {
            finish_naming(s);
            tx.blur();
        })
        .on_focus_change(|s: &mut Ink, focused, _| {
            if !focused {
                finish_naming(s);
            }
        })
        .on_input_key(|s: &mut Ink, e, tx| {
            let cancel = e.key == Key::Escape;
            if cancel {
                s.pages.naming = None;
                tx.blur();
            }
            cancel
        })
}

const MENU_WIDTH: f32 = 190.;

pub fn overlays(s: &Ink, layer: &mut Vec<El>) {
    let Some(Open::Page([x, y], id)) = &s.open else {
        return;
    };
    let Some(at) = index(s, id) else { return };
    let last = s.full().pages.len() - 1;
    let item = |label: &str, run: fn(&mut Ink, &str, &mut Tx)| {
        let id = id.clone();
        MenuItem::new(t(label)).on_select_tx(move |s: &mut Ink, tx| {
            s.open = None;
            run(s, &id, tx);
        })
    };
    let shift = |label: &str, to: Option<usize>| {
        let id = id.clone();
        MenuItem::new(t(label))
            .aria_disabled(to.is_none())
            .on_select_tx(move |s: &mut Ink, tx| {
                s.open = None;
                reveal(&id, tx);
                if let Some(to) = to {
                    reorder(s, &id, to);
                }
            })
    };
    let menu = Menu::new("page-menu")
        .label(t("Page actions"))
        .open(true)
        .at(*x, *y)
        .min_width(MENU_WIDTH)
        .on_close(|s: &mut Ink| s.open = None)
        .item(item("Rename…", rename))
        .item(item("Duplicate", duplicate))
        .item(shift("Move up", at.checked_sub(1)))
        .item(shift("Move down", (at < last).then_some(at + 1)))
        .separator()
        .item(item("Export as design…", |s, id, tx| {
            files::export_page(s, id, "ink", tx)
        }))
        .item(item("Export as PNG…", |s, id, tx| {
            files::export_page(s, id, "png", tx)
        }))
        .item(item("Export as SVG…", |s, id, tx| {
            files::export_page(s, id, "svg", tx)
        }))
        .separator()
        .item(
            item("Delete", |s, id, _| delete(s, id))
                .danger(true)
                .aria_disabled(last == 0),
        );
    crate::wet::pour_overlay(menu, &menu_kit(), layer);
}
