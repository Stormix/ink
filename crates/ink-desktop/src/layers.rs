//! The left panel: the layer tree and its search, beside components and slides.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use ink_model::{Kind, Node};
use rune::{
    El, GrowthSpec, Icon, Key, ScrollSpec, TextEdit, TextHighlight, Tx, col, el, row, text,
    text_input,
};
use rune_kit::{Menu, MenuEntry, MenuItem, search::Fold};
use serde_json::json;

pub use crate::state::layers::{Component, Drop, Find, Layer, Listed, Place};
use crate::state::layers::{Found, Hit, Line, Rows};
use crate::{
    chat::place::{GAP, LEFT},
    edit, geometry, icons,
    icons::icon,
    settings::{self, Action, navigate, t, tf},
    state::{Ink, LeftTab, Open, Renaming, Shown, is_virtual, patch},
    tabs_pages,
    theme::space::{self, EDGE},
    theme::{ink, kit, menu_height, menu_kit},
    widgets::{
        CONTROL, Side, avatar, dot, mini, mini_action, resizable, search_frame, search_shell,
        surface,
    },
};

const FIND: &str = "find-layer";
pub const FIND_HEIGHT: f32 = space::FIELD + CONTROL + space::ROW;
pub const COMPACT_WIDTH: f32 = 232.;

const ROW: f32 = 33.;
const INDENT: f32 = 16.;
/// The side of a row’s lock and eye buttons.
const SWITCH: f32 = 22.;
/// What a row holds beside its indent, name, match, avatars and switches.
const ROW_CHROME: f32 = 74.;
/// Space after a row’s switches.
const ROW_END: f32 = space::ROW;
/// The least room a name keeps, however deep its layer is.
const NAME_ROOM: f32 = 40.;
/// The least room a name keeps when space is set aside for both switches.
const ROOMY_NAME: f32 = 96.;
/// Space under the last row.
const TREE_END: f32 = 15.;
/// Space kept between a context menu and the window’s edge.
const MENU_MARGIN: f32 = 10.;
/// Seconds a dragged layer rests on a closed one before it opens.
const SPRING: f64 = 0.6;

/// The first match in a layer’s text, with a few characters before it.
pub fn excerpt(text: &str, query: &str) -> Option<String> {
    let range = Fold::default().find(text, query).into_iter().next()?;
    let before: Vec<char> = text[..range.start].chars().rev().take(3).collect();
    let excerpt = before.into_iter().rev();
    let excerpt = excerpt.chain(text[range.start..].chars().take(40));
    Some(
        excerpt
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .collect(),
    )
}

fn hit(node: &Node, query: &str) -> Option<Hit> {
    let fold = Fold::default();
    if let Some(range) = fold.find(&node.name, query).into_iter().next() {
        return Some(Hit::Name(range));
    }
    if let Some(excerpt) = excerpt(&node.text, query) {
        return Some(Hit::Text(excerpt));
    }
    fold.contains(&node.id, query).then_some(Hit::Id)
}

/// What the search finds on this page, or `None` when nothing is being searched for.
fn found(s: &Ink) -> Option<Found> {
    let find = &s.ext.settings.find;
    let query = find.edit.text.trim();
    if query.is_empty() {
        return None;
    }
    let shown = s.shown();
    let mut cache = find.cache.borrow_mut();
    if let Some(found) = &*cache
        && found.query == query
        && Arc::ptr_eq(&found.document, &shown.expanded)
    {
        return Some(found.clone());
    }
    let mut order = vec![];
    let mut hits = HashMap::new();
    let mut stack: Vec<&String> = shown.document.roots.iter().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = shown.node(id) else { continue };
        if let Some(hit) = hit(node, query) {
            order.push(id.clone());
            hits.insert(id.clone(), hit);
        }
        stack.extend(&node.children);
    }
    let found = Found {
        query: query.into(),
        document: shown.expanded.clone(),
        order: Rc::new(order),
        hits: Rc::new(hits),
    };
    *cache = Some(found.clone());
    Some(found)
}

pub fn leave_search(s: &Ink, tx: &mut Tx) {
    if s.layers_open && tx.focused() == Some(FIND) {
        tx.focus_when_shown("toggle-layers", false);
    }
}

/// Opens the layer list with its search ready to type in.
pub fn open_find(s: &mut Ink, tx: &mut Tx) {
    settings::show_tab(s, LeftTab::Layers);
    tx.focus_when_shown(FIND, false);
    let edit = &mut s.ext.settings.find.edit;
    edit.set_selection(0, edit.text.len());
}

/// Selects the next or previous match, wrapping around, and brings it into view.
pub fn step_find(s: &mut Ink, by: isize, tx: &mut Tx) {
    let Some(found) = found(s) else {
        return open_find(s, tx);
    };
    let count = found.order.len();
    if count == 0 {
        return;
    }
    let find = &s.ext.settings.find;
    let last = find.at.as_deref().or(s.single());
    let at = last.and_then(|last| found.order.iter().position(|id| id == last));
    let next = match at {
        Some(at) => (at as isize + by).rem_euclid(count as isize) as usize,
        None if by < 0 => count - 1,
        None => 0,
    };
    let id = found.order[next].clone();
    s.select(vec![id.clone()]);
    s.ext.settings.find.at = Some(id);
    s.ext.settings.listed.followed = None;
    bring_into_view(s);
}

/// Moves the canvas to the selection when it is off screen, keeping the zoom if it fits.
pub fn bring_into_view(s: &mut Ink) {
    let Some(area) = s.bounds(&s.selection) else {
        return;
    };
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let from = s.view.to_world([left, top]);
    let to = s.view.to_world([width - right, height - bottom]);
    if !geometry::intersects(area, geometry::from_corners(from, to)) {
        let zoom = s.view.camera.zoom;
        s.set_camera(s.view.fit(area, s.insets(), zoom));
    }
}

/// Ends the search. The selection is shown again in the full list.
fn clear_find(s: &mut Ink) {
    s.ext.settings.find = Find::default();
    s.ext.settings.listed.followed = None;
}

/// Searches the layer list for what was typed elsewhere.
pub fn find(s: &mut Ink, query: &str, tx: &mut Tx) {
    s.ext.settings.find = Find {
        edit: TextEdit::new(query),
        ..Find::default()
    };
    open_find(s, tx);
}

/// The search field above the layer list.
fn find_bar(s: &Ink, found: Option<&Found>) -> El {
    let k = &*kit();
    let find = &s.ext.settings.find;
    let compact = s.layers_width() < COMPACT_WIDTH;
    let input = text_input(&find.edit, k.ty.ui)
        .key(FIND)
        .single_line()
        .grow(1.)
        .min_w(0.)
        .color(k.c.text_base)
        .placeholder(t("Find a layer"), k.c.text_faint)
        .help(t("Find by name, text or ID"))
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(true)
        .label(t("Find a layer"))
        .on_edit(|s: &mut Ink| &mut s.ext.settings.find.edit)
        .on_input_change(|s: &mut Ink, _| s.ext.settings.find.at = None)
        .on_input_key(|s: &mut Ink, e, tx| {
            match e.key {
                Key::Enter => step_find(s, if e.mods.shift { -1 } else { 1 }, tx),
                Key::Down => step_find(s, 1, tx),
                Key::Up => step_find(s, -1, tx),
                Key::Escape => {
                    clear_find(s);
                    tx.blur();
                }
                _ => return false,
            }
            true
        });
    let mut field = if compact && found.is_some() {
        search_frame().gap(4.).child(input)
    } else {
        search_shell(input)
    };
    if let Some(found) = found {
        let total = found.order.len().to_string();
        let current = find.at.as_deref().or(s.single());
        let at = current.and_then(|id| found.order.iter().position(|other| other == id));
        let count = match at {
            _ if found.order.is_empty() => t("None").to_owned(),
            _ if compact => total,
            Some(at) => tf("{0} of {1}", &[&(at + 1).to_string(), &total]),
            None => total,
        };
        field = field
            .pr(6.)
            .child(
                text(count)
                    .font(k.ty.small.features("'tnum' 1"))
                    .color(k.c.text_muted)
                    .live_region(rune::LiveRegion::Polite),
            )
            .child(
                row()
                    .children(mini_action(&settings::UP, "find-previous"))
                    .children(mini_action(&settings::DOWN, "find-next"))
                    .child(mini(
                        "find-clear".into(),
                        &icons::CLOSE,
                        "Clear search",
                        |s, _| clear_find(s),
                    )),
            );
    } else if !compact && let Some(action) = Action::find(FIND) {
        field = field.child(
            text(action.caps().join(" "))
                .font(k.ty.small)
                .color(k.c.text_faint),
        );
    }
    row()
        .key("find")
        .h(FIND_HEIGHT)
        .shrink_by(0.)
        .px(EDGE)
        .pt(12.)
        .items_start()
        .child(field)
}

pub fn glyph(shown: &Shown, node: &Node) -> &'static Icon {
    if node.component {
        return &icons::COMPONENT;
    }
    if shown.is_instance(&node.id) {
        return &icons::INSTANCE;
    }
    if node.is_mask() {
        return &icons::MASK;
    }
    if let Some(operation) = node.boolean() {
        return crate::shapes::boolean_glyph(operation);
    }
    match node.kind {
        Kind::Frame => &icons::FRAME,
        Kind::Group => &icons::GROUP,
        Kind::Rectangle if matches!(node.fill, Some(ink_model::Fill::Image { .. })) => {
            &icons::IMAGE
        }
        Kind::Rectangle => &icons::RECT,
        Kind::Ellipse => &icons::ELLIPSE,
        Kind::Text => &icons::TEXT,
        Kind::Path => &icons::PATH,
        Kind::Instance => &icons::INSTANCE,
    }
}

fn listed(s: &Ink) -> Rc<Vec<Line>> {
    let document = &s.shown().expanded;
    let query = s.ext.settings.find.edit.text.trim();
    let mut cache = s.ext.settings.listed.rows.borrow_mut();
    if let Some(rows) = &*cache
        && std::ptr::eq(rows.document.as_ptr(), Arc::as_ptr(document))
        && rows.query == query
        && rows.expanded_layers == s.expanded_layers
    {
        return rows.lines.clone();
    }
    let lines = Rc::new(match found(s) {
        Some(found) => matches(s, &found),
        None => lines(s),
    });
    *cache = Some(Rows {
        document: Arc::downgrade(document),
        expanded_layers: s.expanded_layers.clone(),
        query: query.into(),
        lines: lines.clone(),
    });
    lines
}

/// Rows that match a search and the layers they are in, whether or not those are open.
fn matches(s: &Ink, found: &Found) -> Vec<Line> {
    let shown = s.shown();
    let mut out = vec![];
    let mut listed = HashSet::new();
    for id in found.order.iter() {
        let mut above: Vec<&str> = shown.ancestry(id).collect();
        above.reverse();
        for (depth, id) in above.into_iter().enumerate() {
            if listed.insert(id) {
                out.push(Line {
                    id: id.into(),
                    depth,
                    open: None,
                });
            }
        }
    }
    out
}

/// Visible rows, front layers first.
fn lines(s: &Ink) -> Vec<Line> {
    let shown = s.shown();
    let mut out = vec![];
    let mut stack: Vec<(&String, usize)> = shown.document.roots.iter().map(|id| (id, 0)).collect();
    while let Some((id, depth)) = stack.pop() {
        let Some(node) = shown.node(id) else { continue };
        let open = (!node.children.is_empty()).then(|| s.expanded_layers.contains(id));
        if open == Some(true) {
            stack.extend(node.children.iter().map(|child| (child, depth + 1)));
        }
        out.push(Line {
            id: id.clone(),
            depth,
            open,
        });
    }
    out
}

/// Runs before every frame. Shows the selection in the tree when it changes, whatever changed it,
/// and opens what a dragged layer rests on. True when either did something.
///
/// Only a new selection moves the list, so scrolling away from it or closing its parent lasts.
pub fn follow(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let followed = tabs_pages::follow(s, tx);
    let opened = spring(s, now, tx) || followed;
    // A selection box changes the selection as it is dragged. The list waits for the result.
    if s.at_home
        || !s.layers_open
        || s.left_tab != LeftTab::Layers
        || !matches!(s.gesture, crate::canvas::Gesture::Idle)
    {
        return opened;
    }
    let listed = &mut s.ext.settings.listed;
    let before = listed.followed.as_ref();
    if before.is_some_and(|(tab, ids)| *tab == s.tab_id && *ids == s.selection) {
        return opened;
    }
    // Coming back to a tab shows its list as it was left.
    let returning = before.is_some_and(|(tab, _)| *tab != s.tab_id);
    listed.followed = Some((s.tab_id, s.selection.clone()));
    let Some(last) = s.selection.last() else {
        return opened;
    };
    tx.scroll_into_view_in("tree", format!("layer/{last}"));
    if !returning {
        open_around(s);
    }
    true
}

/// Opens everything the selection is in.
fn open_around(s: &mut Ink) {
    let shown = s.shown();
    let closed: HashSet<String> = s
        .selection
        .iter()
        .flat_map(|id| shown.ancestry(id).skip(1))
        .filter(|id| !s.expanded_layers.contains(*id))
        .map(str::to_owned)
        .collect();
    s.expanded_layers.extend(closed);
}

fn spring(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let Some((id, due)) = s.ext.settings.listed.resting.clone() else {
        return false;
    };
    let inside = |drop: &Drop| drop.id == id && drop.place == Place::Inside;
    if !s.drop.as_ref().is_some_and(inside) {
        s.ext.settings.listed.resting = None;
        return false;
    }
    if now < due {
        tx.wake_at(due);
        return false;
    }
    s.ext.settings.listed.resting = None;
    set_open(s, &id, true);
    true
}

fn set_open(s: &mut Ink, id: &str, open: bool) {
    if open {
        s.expanded_layers.insert(id.into());
    } else {
        s.expanded_layers.remove(id);
    }
}

/// Opens or closes a layer and everything inside it.
fn set_open_within(s: &mut Ink, id: &str, open: bool) {
    let shown = s.shown();
    let mut inside = vec![id.to_owned()];
    let mut at = 0;
    while let Some(node) = inside.get(at).and_then(|id| shown.node(id)) {
        let holds = |id: &&String| shown.node(id).is_some_and(|n| !n.children.is_empty());
        inside.extend(node.children.iter().filter(holds).cloned());
        at += 1;
    }
    for id in inside {
        set_open(s, &id, open);
    }
}

pub fn collapse_all(s: &mut Ink) {
    for id in s.shown().document.roots.clone() {
        set_open_within(s, &id, false);
    }
}

/// What the open tab is, with a dot on Chat when a reply waits there.
fn header(s: &Ink, width: f32) -> El {
    const TABS: [(LeftTab, &str, &Icon, &str); 4] = [
        (LeftTab::Chat, "Chat", &icons::MESSAGE, "show-chat"),
        (LeftTab::Layers, "Layers", &icons::LAYERS, "show-layers"),
        (
            LeftTab::Components,
            "Components",
            &icons::COMPONENT,
            "show-components",
        ),
        (LeftTab::Slides, "Slides", &icons::SLIDES, "show-slides"),
    ];
    const INSET: f32 = space::ROW;
    const GAP: f32 = space::HAIR;
    let k = &*kit();
    let words: f32 = TABS
        .iter()
        .map(|(_, label, ..)| rune::text::measure(t(label), &[], ink().tab_active, None).0)
        .sum();
    let count = TABS.len() as f32;
    // The header's own insets and the button that hides the panel.
    let room = width - EDGE + INSET - space::BAR - EDGE - (count - 1.) * GAP;
    let named = width >= 304. && words + count * 2. * INSET <= room;
    let tab = |(tab, label, glyph, action): (LeftTab, &'static str, &'static Icon, &str)| {
        let on = s.left_tab == tab;
        let label = t(label);
        let color = if on { k.c.text_base } else { k.c.text_muted };
        let mut el = row()
            .key(format!("tab/{tab:?}"))
            .h(32.)
            .px(INSET)
            .gap(6.)
            .center()
            .radius(k.radius.sm)
            .role("tab")
            .label(label)
            .a11y_selected(on)
            .focus_selected(on)
            .help(label)
            .help_keys(Action::find(action).into_iter().flat_map(Action::caps));
        if on {
            el = el.fill(k.c.layer_02);
        }
        if !named {
            el = el.child(icon(glyph, 16.).color(if on { k.c.icon_base } else { k.c.icon_muted }));
        }
        if named || on {
            let font = if on {
                ink().tab_active
            } else {
                ink().tab_label
            };
            el = el.child(text(label).font(font).color(color));
        }
        if tab == LeftTab::Chat && !on && s.chat.has_unread() {
            let [right, top] = if named { [2., 7.] } else { [2., 5.] };
            el = el
                .label(format!("{label} · {}", t("New reply")))
                .child(dot(k.c.bg_accent, 6.).pin(None, Some(top), Some(right), None));
        }
        // A message being written stays under the keyboard.
        k.interactive(el)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut Ink, tx: &mut Tx| match tab {
                LeftTab::Chat => crate::chat::open(s, tx),
                _ => settings::show_tab(s, tab),
            })
    };
    crate::widgets::panel_header(
        row().gap(GAP).children(TABS.map(tab)),
        mini_action(&icons::PANEL_LEFT, "toggle-layers")
            .map(|button| button.preserve_focus_on_press(true)),
        false,
    )
}

/// The left panel, and the message box under it in every tab.
pub fn panel(s: &Ink, layer: &mut Vec<El>) -> El {
    let place = s.place();
    let (width, height) = (place.left_width, place.column());
    let panel = surface(col().key("layers"))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .clip_rounded(kit().radius.xl)
        .child(header(s, width));
    let panel = match s.left_tab {
        LeftTab::Chat => {
            let room = s.left_body();
            panel.child(crate::chat::conversation(s, layer, width, room))
        }
        LeftTab::Layers => panel
            .child(tabs_pages::list(s))
            .child(find_bar(s, found(s).as_ref()))
            .child(tree(s)),
        LeftTab::Components => panel.child(crate::design::components_panel(s, layer)),
        LeftTab::Slides => panel.child(crate::slides::panel(s)),
    };
    let column = col()
        .key(format!("left-column/{}", s.tab_id))
        .h(height)
        .gap(GAP)
        .child(panel)
        .child(crate::chat::message_box(s, layer, width, height));
    resizable(column, Side::Left, width, [LEFT[0], place.left_most])
}

fn empty(message: &str) -> El {
    let k = &*kit();
    col()
        .key("empty-layers")
        .px(EDGE)
        .pt(2.)
        .pb(16.)
        .child(text(t(message)).font(k.ty.ui).color(k.c.text_muted).wrap())
}

/// The rows, which redraw without the rest of the window when only the hovered layer changes.
fn tree(s: &Ink) -> El {
    let count = listed(s).len();
    if count == 0 {
        return empty(if found(s).is_some() {
            "No layer on this page matches"
        } else {
            "Draw a frame or a shape, or ask a connected agent to start."
        });
    }
    let region = &s.ext.settings.regions.layers;
    region
        .view("layers-region", |s: &Ink, _: &mut rune::Cx<Ink>| rows(s))
        .w_full()
        .grow(1.)
        .min_h(0.)
}

fn rows(s: &Ink) -> El {
    let lines = listed(s);
    let found = found(s);
    let keys = lines.clone();
    let hits = found.map(|found| found.hits.clone());
    let list = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        lines.len(),
        ROW,
        move |_: &Ink, i| Cow::Owned(format!("layer/{}", keys[i].id)),
        move |s: &Ink, i| line(s, &lines[i], hits.as_deref()),
    );
    kit().scroll_bar(
        col()
            .key("tree")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .pb(TREE_END)
            .scroll(ScrollSpec::default())
            .role("tree")
            .focus_group()
            .child(list),
    )
}

fn line(s: &Ink, line: &Line, hits: Option<&HashMap<String, Hit>>) -> El {
    let k = &*kit();
    let shown = s.shown();
    let Some(node) = shown.node(&line.id) else {
        return el().h(ROW);
    };
    let id = line.id.clone();
    let selected = s.selection.contains(&id);
    let reusable = node.component || shown.is_instance(&id) || is_virtual(&id);
    let tint = match (selected, reusable) {
        (_, true) => ink().component,
        (true, _) => ink().on_row,
        _ => k.c.icon_muted,
    };
    let ink_color = if selected {
        ink().on_row
    } else {
        k.c.text_base
    };
    let hit = hits.and_then(|hits| hits.get(&line.id));
    // While searching, layers that only hold a match are there to say where it is.
    let hidden = shown
        .ancestry(&id)
        .any(|id| shown.node(id).is_some_and(|n| !n.visible));
    let faded = hidden || (hits.is_some() && hit.is_none());

    let arrow = match line.open {
        Some(open) => {
            let id = id.clone();
            row()
                .key("arrow")
                .size(16., 28.)
                .center()
                .role("button")
                .expanded(open)
                .label(t(if open { "Collapse" } else { "Expand" }))
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if tx.mods().alt {
                        set_open_within(s, &id, !open);
                    } else {
                        set_open(s, &id, !open);
                    }
                })
                .child(
                    icon(
                        if open {
                            &icons::CHEVRON_DOWN
                        } else {
                            &icons::CHEVRON_RIGHT
                        },
                        12.,
                    )
                    .color(k.c.icon_muted),
                )
        }
        None => el().size(16., 28.),
    };

    let name = match &s.renaming {
        Some(Renaming {
            id: renaming, edit, ..
        }) if *renaming == id => text_input(edit, k.ty.ui)
            .key("rename")
            .single_line()
            .grow(1.)
            .min_w(0.)
            .color(k.c.text_base)
            .caret(k.c.text_base, ink().selection.alpha(0.4))
            .no_focus_ring()
            .select_all_on_focus(true)
            .label(t("Layer name"))
            .on_edit(|s: &mut Ink| &mut s.renaming.get_or_insert_default().edit)
            .on_submit(|s: &mut Ink, tx| {
                finish_rename(s);
                tx.blur();
            })
            .on_focus_change({
                let id = id.clone();
                move |s: &mut Ink, focused, _| {
                    // The next row may already be taking over.
                    if !focused && s.renaming.as_ref().is_some_and(|r| r.id == id) {
                        finish_rename(s);
                    }
                }
            })
            .on_input_key({
                let id = id.clone();
                move |s: &mut Ink, e, tx| {
                    match e.key {
                        Key::Escape => {
                            s.renaming = None;
                            tx.blur();
                        }
                        Key::Tab => rename_beside(s, &id, e.mods.shift, tx),
                        _ => return false,
                    }
                    true
                }
            }),
        _ => text(node.name.as_str())
            .font(if selected || line.depth == 0 {
                ink().layer_active
            } else {
                ink().layer_label
            })
            .color(if faded {
                ink_color.alpha(0.5)
            } else {
                ink_color
            })
            .truncate()
            .text_highlights(match hit {
                Some(Hit::Name(range)) => Some(TextHighlight::new(range.clone(), ink().found)),
                _ => None,
            })
            .grow(1.)
            .min_w(0.),
    };
    let others: Vec<_> = crate::canvas::others(s)
        .filter(|p| p.page_id == s.page_id && p.selection.contains(&id))
        .take(3)
        .collect();
    let avatars = if others.is_empty() {
        0.
    } else {
        others.len() as f32 * 23. + 5.
    };
    let available = s.layers_width() - ROW_CHROME - avatars;
    let indent = (line.depth as f32 * INDENT).min((available - NAME_ROOM).max(0.));
    let room = available - indent;
    // Matches outside the name say what matched.
    let reason = match hit {
        Some(Hit::Text(excerpt)) => Some(format!("“{excerpt}”")),
        Some(Hit::Id) => Some(line.id.clone()),
        _ => None,
    };
    let roomy = room >= 2. * SWITCH + ROOMY_NAME;
    // Narrow matches and rename fields need the whole row. Their actions stay in the context menu.
    let renaming = s.renaming.as_ref().is_some_and(|r| r.id == id);
    let covers = !roomy && (reason.is_some() || renaming);
    let switches = s.hover.id.as_ref() == Some(&id) && !covers;
    // Locks and avatars keep their place, so they don’t move when the switches appear.
    let reserved = if covers {
        0.
    } else if node.locked
        || (roomy && !others.is_empty())
        || (switches && room >= 2. * SWITCH + NAME_ROOM)
    {
        2. * SWITCH
    } else if !node.visible {
        SWITCH
    } else {
        0.
    };
    let reason = reason.map(|reason| {
        text(reason.as_str())
            .help(reason)
            .font(k.ty.small)
            .color(ink_color)
            .fill(ink().found)
            .radius(k.radius.xs)
            .px(4.)
            .max_w(((room - reserved) * 0.6).clamp(0., 110.))
            .truncate()
    });

    let leading = row()
        .items_center()
        .gap(2.)
        .child(arrow)
        .child(icon(glyph(shown, node), 16.).color(if faded { tint.alpha(0.5) } else { tint }));
    let mut content = row()
        .key("row")
        .grow(1.)
        .min_w(0.)
        .h(ROW - 1.)
        .pl(space::ROW + indent)
        .pr(ROW_END + reserved + avatars)
        .gap(8.)
        .items_center()
        .radius(k.radius.sm)
        .role("treeitem")
        .a11y_selected(selected)
        .label(node.name.as_str())
        .focusable(true)
        .focus_selected(selected)
        .focus_ring(1., -1., k.c.border_focus)
        .keyboard_focus_only()
        .press_on_return()
        .on_key({
            let id = id.clone();
            let branch = line.open.is_some();
            move |s: &mut Ink, e, tx| {
                match e.key {
                    Key::Escape => tx.blur(),
                    Key::Left | Key::Right => {
                        if branch {
                            set_open(s, &id, e.key == Key::Right);
                        }
                    }
                    _ => return false,
                }
                true
            }
        })
        .hover_group()
        .on_press({
            let id = id.clone();
            move |s: &mut Ink, tx: &mut Tx| {
                if s.renaming.as_ref().is_none_or(|renaming| renaming.id != id) {
                    s.finish_drafts();
                    pick(s, &id, tx);
                }
            }
        })
        .on_secondary_press({
            let id = id.clone();
            move |s: &mut Ink, at, _| {
                if !s.selection.contains(&id) {
                    s.select(vec![id.clone()]);
                }
                s.open = Some(Open::Context([at.x, at.y]));
            }
        })
        .on_hover_change({
            let id = id.clone();
            move |s: &mut Ink, over, tx| {
                if over {
                    s.hover.id = Some(id.clone());
                } else {
                    s.hover.id.take_if(|hovered| *hovered == id);
                }
                navigate::hovered(s, tx);
            }
        })
        .child(leading)
        .child(name)
        .children(reason);
    content = if selected {
        content.fill(ink().row)
    } else {
        content.hover(k.c.hover)
    };

    let lock = (!covers && (node.locked || switches)).then(|| {
        let (id, locked) = (id.clone(), node.locked);
        let (glyph, label) = if locked {
            (&icons::LOCK, "Unlock")
        } else {
            (&icons::UNLOCK, "Lock")
        };
        mini("lock".into(), glyph, label, move |s, _| {
            switch(s, &id, label, "locked", !locked);
        })
    });
    let eye = (!covers && (!node.visible || switches)).then(|| {
        let (id, visible) = (id.clone(), node.visible);
        let (glyph, label) = if visible {
            (&icons::EYE, "Hide")
        } else {
            (&icons::EYE_OFF, "Show")
        };
        mini("eye".into(), glyph, label, move |s, _| {
            switch(s, &id, label, "visible", !visible);
        })
    });
    let mut buttons = row()
        .key("switches")
        .pin(None, Some(0.), Some(ROW_END), Some(0.))
        .pl(if others.is_empty() { 0. } else { 5. })
        .items_center();
    if switches && !roomy {
        buttons = buttons.radius(k.radius.sm).fill(if selected {
            ink().row
        } else {
            rune_kit::over(k.c.hover, k.c.bg_base)
        });
    }
    for other in others {
        buttons = buttons.child(
            avatar(s, &other.session, &other.name)
                .size(18., 18.)
                .radius(9.)
                .mr(5.),
        );
    }
    let blank = || el().size(SWITCH, SWITCH);
    buttons = buttons
        .children(lock.or_else(|| (reserved > SWITCH).then(blank)))
        .children(eye.or_else(|| (reserved > 0.).then(blank)));
    content = content.child(buttons);

    if !is_virtual(&id) {
        let (over, dropped) = (id.clone(), id.clone());
        content = content
            .drag_payload(Layer(id.clone()))
            .drag_preview_label(node.name.as_str())
            .accepts_payload(|_: &Ink, payload| payload.is::<Layer>())
            .on_payload_hover({
                move |s: &mut Ink, hover, tx| {
                    let next = hover
                        .point()
                        .and_then(|p| place(s, &over, p.y / p.h.max(1.)));
                    if next.is_some() {
                        rest(s, next.as_ref(), tx);
                        s.drop = next;
                    } else {
                        // Another row may already have it.
                        s.drop.take_if(|drop| drop.id == over);
                    }
                    navigate::hovered(s, tx);
                }
            })
            .on_payload_drop(move |s: &mut Ink, payload, e, _| {
                s.drop = None;
                if let (Some(Layer(moved)), Some(target)) = (
                    payload.downcast_ref(),
                    place(s, &dropped, e.y / e.h.max(1.)),
                ) {
                    drop_layer(s, moved.clone(), target);
                }
            });
        if let Some(drop) = s.drop.as_ref().filter(|drop| drop.id == id) {
            let color = ink().selection;
            let left = 24. + indent;
            content = match drop.place {
                Place::Inside => content.border(1.5, color),
                Place::Above => content.child(
                    el().key("drop")
                        .pin(Some(left), Some(-2.), Some(4.), None)
                        .h(2.)
                        .fill(color),
                ),
                Place::Below => content.child(
                    el().key("drop")
                        .pin(Some(left), None, Some(4.), Some(-2.))
                        .h(2.)
                        .fill(color),
                ),
            };
        }
    }
    row().w_full().h(ROW).px(8.).items_start().child(content)
}

/// Sets a switch on a layer, or on the whole selection when the layer is part of it.
fn switch(s: &mut Ink, id: &str, label: &str, key: &str, on: bool) {
    if s.selection.iter().any(|selected| selected == id) {
        return crate::chrome::toggle(s, label, key, on);
    }
    let commands = s.set(id, patch([(key, json!(on))]));
    s.apply(label, commands);
}

/// Opens a name for typing.
fn start_rename(s: &mut Ink, id: &str, tx: &mut Tx) {
    let Some(name) = s.shown().node(id).map(|n| n.name.clone()) else {
        return;
    };
    s.renaming = Some(Renaming {
        id: id.into(),
        edit: TextEdit::new(name.clone()),
        base: s.revision(),
        name,
    });
    tx.focus_when_shown("rename", false);
}

/// Renames the selected layer in the list, showing it first.
pub fn rename(s: &mut Ink, tx: &mut Tx) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    s.finish_drafts();
    settings::show_tab(s, LeftTab::Layers);
    s.ext.settings.listed.followed = None;
    start_rename(s, &id, tx);
}

/// Keeps a typed name and goes on to the row below or above.
fn rename_beside(s: &mut Ink, id: &str, up: bool, tx: &mut Tx) {
    if !finish_rename(s) {
        return tx.blur();
    }
    let lines = listed(s);
    let at = lines.iter().position(|line| line.id == id);
    let next = at.and_then(|at| if up { at.checked_sub(1) } else { Some(at + 1) });
    let Some(line) = next.and_then(|next| lines.get(next)) else {
        return tx.blur();
    };
    s.select(vec![line.id.clone()]);
    start_rename(s, &line.id, tx);
}

fn pick(s: &mut Ink, id: &str, tx: &mut Tx) {
    if crate::appearance::pick_pattern_layer(s, id) {
        return;
    }
    if tx.press_clicks() == 2 {
        return start_rename(s, id, tx);
    }
    if tx.press_clicks() > 0 {
        tx.blur();
    }
    let mods = tx.mods();
    if mods.shift && !s.selection.is_empty() {
        let lines = listed(s);
        let at = |id: &str| lines.iter().position(|line| line.id == id);
        if let (Some(from), Some(to)) = (s.selection.first().and_then(|id| at(id)), at(id)) {
            let mut ids: Vec<String> = lines[from.min(to)..=from.max(to)]
                .iter()
                .map(|line| line.id.clone())
                .collect();
            if from > to {
                ids.reverse();
            }
            s.select(ids);
        }
    } else if mods.cmd {
        let mut ids = s.selection.clone();
        match ids.iter().position(|other| other == id) {
            Some(at) => {
                ids.remove(at);
            }
            None => ids.push(id.into()),
        }
        s.select(ids);
    } else {
        s.select(vec![id.into()]);
    }
}

/// Commits a typed name. False when it lost to a newer edit.
pub fn finish_rename(s: &mut Ink) -> bool {
    let Some(Renaming {
        id,
        edit,
        base,
        name: before,
    }) = s.renaming.take()
    else {
        return true;
    };
    let name = edit.text.trim();
    if name.is_empty() || name == before || s.committed().node(&id).is_none() {
        return true;
    }
    let commands = s.set(&id, patch([("name", json!(name))]));
    s.apply_from(base, "Rename", commands)
}

fn place(s: &Ink, id: &str, at: f32) -> Option<Drop> {
    let shown = s.shown();
    let node = shown.node(id)?;
    let holds = matches!(node.kind, Kind::Frame | Kind::Group)
        && !crate::shapes::is_note(node)
        && !shown.is_instance(id);
    // Just under an open layer is where its own front layer goes.
    let below = if !node.children.is_empty() && s.expanded_layers.contains(id) {
        1.
    } else {
        0.72
    };
    let place = match at {
        a if holds && (0.28..=below).contains(&a) => Place::Inside,
        a if a < 0.5 => Place::Above,
        _ => Place::Below,
    };
    Some(Drop {
        id: id.into(),
        place,
    })
}

/// Starts the wait before a closed layer opens under a dragged one.
fn rest(s: &mut Ink, over: Option<&Drop>, tx: &mut Tx) {
    let closed = over.filter(|drop| {
        let node = s.shown().node(&drop.id);
        drop.place == Place::Inside
            && node.is_some_and(|node| !node.children.is_empty())
            && !s.expanded_layers.contains(&drop.id)
    });
    let resting = &mut s.ext.settings.listed.resting;
    match closed {
        None => *resting = None,
        Some(drop) if resting.as_ref().is_some_and(|(id, _)| *id == drop.id) => {}
        Some(drop) => {
            let due = tx.clock() + SPRING;
            *resting = Some((drop.id.clone(), due));
            tx.wake_at(due);
        }
    }
}

/// Rows run front to back and children run back to front, so above a row means after it.
fn drop_layer(s: &mut Ink, moved: String, target: Drop) {
    let ids = if s.selection.contains(&moved) {
        s.selection.clone()
    } else {
        vec![moved]
    };
    let shown = s.shown();
    let mut ids = edit::outermost(shown, &ids);
    ids.retain(|id| !is_virtual(id) && !shown.ancestry(&target.id).any(|above| above == id));
    let (parent, mut index) = match target.place {
        Place::Inside => (
            Some(target.id.as_str()),
            shown.node(&target.id).map_or(0, |n| n.children.len()),
        ),
        place => {
            let at = shown
                .siblings(&target.id)
                .iter()
                .position(|id| *id == target.id)
                .unwrap_or(0);
            (
                shown.parent(&target.id),
                at + usize::from(place == Place::Above),
            )
        }
    };
    let siblings: &[String] = match parent {
        Some(parent) => shown.node(parent).map_or(&[], |n| &n.children),
        None => &shown.document.roots,
    };
    index -= siblings
        .iter()
        .take(index)
        .filter(|id| ids.contains(id))
        .count();
    let commands = ids
        .iter()
        .rev()
        .enumerate()
        .flat_map(|(offset, id)| {
            if shown.parent(id) == parent {
                vec![ink_model::Command::Reorder {
                    id: id.clone(),
                    index: index + offset,
                }]
            } else {
                edit::reparent(s, id, parent, Some(index + offset))
            }
        })
        .collect();
    s.apply("Move layers", commands);
}

// The context menu

/// Commands under one name in the context menu.
const COPY_AS: (&str, &[&str]) = (
    "Copy as",
    &[
        "copy-png",
        "copy-svg",
        "copy-html",
        "copy-code-css",
        "copy-code-tailwind",
        "export",
    ],
);
const ORDER: (&str, &[&str]) = ("Order", &["front", "forward", "backward", "back"]);
const LAYOUT: (&str, &[&str]) = (
    "Layout",
    &[
        "group",
        "ungroup",
        "wrap-frame",
        "auto-layout",
        "remove-layout",
    ],
);
const COMBINE: (&str, &[&str]) = ("Combine", &["union", "subtract", "intersect", "exclude", "text-on-path"]);
const SELECT: (&str, &[&str]) = (
    "Select",
    &[
        "select-parents",
        "enter-children",
        "previous-sibling",
        "next-sibling",
        "fit-selection",
    ],
);

/// A command as the menu for the selection names it, or `None` when it can’t run.
fn entry(s: &Ink, id: &str) -> Option<MenuItem> {
    let action = Action::find(id)?;
    if id == "explore-variations" {
        return Some(action.menu_item(&crate::requests::variations::target_title(s)?));
    }
    (action.ready)(s).ok()?;
    let first = s.selection.first().and_then(|id| s.shown().node(id));
    let title = match (id, first) {
        ("edit-content", Some(node)) => match node.kind {
            Kind::Text => "Edit text",
            Kind::Path => "Edit anchors",
            _ => "Edit note",
        },
        ("rename-layer", _) => "Rename",
        ("toggle-visible", Some(node)) if node.visible => "Hide",
        ("toggle-visible", _) => "Show",
        ("toggle-locked", Some(node)) if node.locked => "Unlock",
        ("toggle-locked", _) => "Lock",
        ("show-directions", _) if !crate::requests::directions::hidden(s) => "Hide directions",
        ("auto-layout", _) if !crate::settings::MAC => "Add or remove auto layout",
        _ => action.title,
    };
    Some(action.menu_item(title).danger(id == "delete"))
}

fn submenu(s: &Ink, (title, ids): (&'static str, &[&str])) -> Option<MenuItem> {
    let items: Vec<MenuEntry> = ids
        .iter()
        .filter_map(|id| entry(s, id))
        .map(MenuEntry::item)
        .collect();
    if items.is_empty() {
        return None;
    }
    let open = s.ext.settings.listed.submenu == Some(title);
    let item = MenuItem::new(t(title)).key(title).submenu(items, open);
    Some(item.on_submenu(move |s: &mut Ink, open| {
        let submenu = &mut s.ext.settings.listed.submenu;
        if open {
            *submenu = Some(title);
        } else {
            submenu.take_if(|other| *other == title);
        }
    }))
}

/// Copies what names one layer to agents and scripts, also inside an instance.
fn copy_references(s: &Ink) -> Vec<MenuItem> {
    let [id] = s.selection.as_slice() else {
        return Vec::new();
    };
    let mut items = vec![copy_item(
        "copy-layer-id",
        "Copy layer ID",
        "Layer ID copied",
        id.clone(),
    )];
    let shown = s.shown();
    if let Some(node) = shown.node(id) {
        let name = node.name.replace(['\n', '\r'], " ");
        let reference = format!("{name}\nink://document/{}/layer/{id}", shown.document.id);
        items.push(copy_item(
            "copy-for-agent",
            "Copy for agent",
            "Layer reference copied",
            reference,
        ));
    }
    items
}

fn copy_item(key: &'static str, label: &'static str, done: &'static str, text: String) -> MenuItem {
    MenuItem::new(t(label))
        .key(key)
        .on_select_tx(move |s: &mut Ink, tx| {
            s.open = None;
            tx.copy_then(text.clone(), move |s: &mut Ink, result, _| match result {
                Ok(()) => s.say(t(done), ""),
                Err(rune::CopyError::Superseded) => {}
                Err(error) => s.fail(t("The selection couldn’t be copied"), error.to_string()),
            });
        })
}

/// What can be done with the selection, or with the page when nothing is selected. Commands that
/// can’t run are left out. The palette lists them with the reason.
pub fn context_menu(s: &Ink, layer: &mut Vec<El>) {
    let Some(Open::Context([x, y])) = s.open else {
        return;
    };
    let some =
        |ids: &[&str]| -> Vec<MenuItem> { ids.iter().filter_map(|id| entry(s, id)).collect() };
    let mut sections: Vec<Vec<MenuItem>> = if s.selection.is_empty() {
        vec![
            some(&["paste", "select-all", "find-layer"]),
            some(&[
                "fit-all",
                "show-directions",
                "collapse-layers",
                "toggle-panels",
            ]),
        ]
    } else {
        // Copying needs whole layers, which the inside of an instance doesn’t have.
        let whole = !s.selection.iter().any(|id| is_virtual(id));
        let copies = if whole { &["copy", "cut"][..] } else { &[] };
        let mut clipboard = some(copies);
        clipboard.extend(some(&["paste", "duplicate"]));
        clipboard.extend(submenu(s, COPY_AS));
        clipboard.extend(copy_references(s));
        let mut arrange: Vec<MenuItem> = whole
            .then(|| submenu(s, ORDER))
            .flatten()
            .into_iter()
            .collect();
        arrange.extend(submenu(s, LAYOUT));
        arrange.extend(submenu(s, COMBINE));
        arrange.extend(some(&["use-as-mask"]));
        if !crate::shapes::open_booleans(s).is_empty() {
            arrange.extend(entry(s, "outline"));
        }
        let mut rest: Vec<MenuItem> = submenu(s, SELECT).into_iter().collect();
        rest.extend(some(&["toggle-visible", "toggle-locked", "delete"]));
        vec![
            some(&[
                "edit-content",
                "rename-layer",
                "ask-agent",
                "explore-variations",
                "browser-beside",
                "compare-sizes",
                "ready-to-build",
                "compare-with-build",
            ]),
            clipboard,
            arrange,
            some(&[
                "make-component",
                "go-to-component",
                "reset-overrides",
                "detach",
                "unmake-component",
            ]),
            rest,
        ]
    };
    sections.retain(|items| !items.is_empty());
    let count: usize = sections.iter().map(Vec::len).sum();
    let height = menu_height(count, sections.len().saturating_sub(1));
    // The menu opens above or below the pointer. With room for neither it slides instead of scrolling.
    let lowest = s.view.size[1] - height - MENU_MARGIN;
    let y = if y > lowest && y < height + MENU_MARGIN {
        lowest.max(MENU_MARGIN)
    } else {
        y
    };
    let mut menu = Menu::new("context")
        .label(t("Layer actions"))
        .open(true)
        .at(x, y)
        .min_width(264.)
        .on_close(|s: &mut Ink| s.open = None);
    for (index, section) in sections.into_iter().enumerate() {
        if index > 0 {
            menu = menu.separator();
        }
        for item in section {
            menu = menu.item(item);
        }
    }
    menu.build_overlay(&menu_kit(), layer);
}
