//! The left panel: the layer tree and its search, beside components and slides.

mod context;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use ink_model::{Direction, Kind, Node, Presence};
use rune::{
    Curve, El, GrowthSpec, Icon, Key, LineCap, ScrollSpec, Shape, SurfaceFit, TextEdit,
    TextHighlight, Tx, col, el, row, text, text_input,
};
use rune_kit::{Menu, MenuEntry, MenuItem, search::Fold};
use serde_json::json;

pub use crate::state::layers::{Component, Drop, Find, Layer, Listed, Place};
use crate::state::layers::{Found, Hit, Line, Rows};
use crate::{
    chat::place::LEFT,
    edit, geometry, icons,
    icons::icon,
    settings::{self, Action, navigate, t, tf},
    state::{Ink, LeftTab, Open, Renaming, Shown, is_virtual, patch},
    tabs_pages,
    theme::space::{self, EDGE},
    theme::{ink, kit, menu_height, menu_kit},
    wet,
    widgets::{
        CONTROL, PANEL_HEADER, Side, dot, keyboard_button, mini, mini_action, resizable,
        search_frame, search_shell,
    },
};

const FIND: &str = "find-layer";
pub const FIND_HEIGHT: f32 = space::FIELD + CONTROL + space::ROW;
pub const COMPACT_WIDTH: f32 = 232.;

const HEADER: f32 = 44.;
/// The width of each lock and eye target.
const SWITCH: f32 = 21.;
/// From the left edge to the root name, plus the right inset.
const ROW_CHROME: f32 = 54. + ROW_END;
/// Space after a row’s switches.
const ROW_END: f32 = 14.;
/// The least room a name keeps, however deep its layer is.
const NAME_ROOM: f32 = 40.;
/// Space under the last row.
const TREE_END: f32 = 15.;
/// Space kept between a context menu and the window’s edge.
const MENU_MARGIN: f32 = 10.;
/// Seconds a dragged layer rests on a closed one before it opens.
const SPRING: f64 = 0.6;

fn row_height() -> f32 {
    if ink().wet.is_some() {
        space::REGULAR
    } else {
        26.
    }
}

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
    if s.layers_visible() && tx.focused() == Some(FIND) {
        tx.focus_when_shown("toggle-layers", false);
    }
}

/// Opens the layer list with its search ready to type in.
pub fn open_find(s: &mut Ink, tx: &mut Tx) {
    settings::show_tab(s, LeftTab::Layers);
    s.ext.settings.find.open = true;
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
pub fn clear_find(s: &mut Ink) {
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

pub fn section_title(label: &'static str, action: Option<El>) -> El {
    let k = &*kit();
    row()
        .w_full()
        .h(space::REGULAR)
        .shrink_by(0.)
        .pl(EDGE)
        .pr(11.)
        .items_center()
        .child(if ink().wet.is_some() {
            text(t(label))
                .font(ink().title)
                .color(k.c.text_base)
                .grow(1.)
        } else {
            text(t(label)).font(k.ty.ui).color(k.c.text_muted).grow(1.)
        })
        .children(action)
}

/// The search field replaces the heading until dismissed.
fn find_bar(s: &Ink, found: Option<&Found>) -> El {
    let k = &*kit();
    let find = &s.ext.settings.find;
    if !find.open && found.is_none() {
        let trigger = mini(
            "find-trigger".into(),
            &icons::SEARCH,
            "Find a layer",
            open_find,
        )
        .help_keys(Action::find(FIND).into_iter().flat_map(Action::caps));
        return section_title("Layers", Some(trigger)).key("layers-title");
    }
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
                    tx.focus_when_shown("find-trigger", true);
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
                        |s, tx| {
                            clear_find(s);
                            tx.focus_when_shown("find-trigger", tx.by_keys());
                        },
                    )),
            );
    } else {
        field = field.child(mini(
            "find-clear".into(),
            &icons::CLOSE,
            "Close search",
            |s, tx| {
                clear_find(s);
                tx.focus_when_shown("find-trigger", false);
            },
        ));
    }
    row()
        .key("find")
        .h(space::REGULAR)
        .shrink_by(0.)
        .px(space::ROW)
        .items_center()
        .child(field.h(space::REGULAR))
}

pub fn session_mark(s: &Ink, person: &Presence) -> El {
    let stripe = s
        .colors
        .assigned(&person.session)
        .map_or_else(crate::theme::unassigned, crate::theme::stripe);
    row()
        .key(format!("avatar/{}", person.session))
        .size(22., row_height())
        .center()
        .help(person.name.as_str())
        .child(stripe.key("stripe").size(22., 6.))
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
        Kind::Frame => match node.layout.direction {
            Direction::Row => &icons::LAYOUT_ROW,
            Direction::Column => &icons::LAYOUT_COLUMN,
            Direction::Grid => &icons::LAYOUT_GRID,
            Direction::Free => &icons::FRAME,
        },
        Kind::Group => &icons::GROUP,
        Kind::Rectangle if image_asset(node).is_some() => &icons::IMAGE,
        Kind::Rectangle => &icons::RECT,
        Kind::Ellipse => &icons::ELLIPSE,
        Kind::Text => &icons::TEXT,
        Kind::Path => &icons::PATH,
        Kind::Instance => &icons::INSTANCE,
    }
}

fn image_asset(node: &Node) -> Option<&str> {
    for paint in node.appearance.fills.iter().rev() {
        if paint.visible
            && paint.opacity > 0.
            && let ink_model::Source::Image { asset, .. } = &paint.source
        {
            return Some(asset);
        }
    }
    let mix = node.appearance.fill;
    match &node.fill {
        Some(ink_model::Fill::Image { asset, .. }) if mix.visible && mix.opacity > 0. => {
            Some(asset)
        }
        _ => None,
    }
}

pub(super) fn cover_image(s: &Ink) -> Option<rune::Image> {
    let shown = s.shown();
    let mut stack: Vec<_> = shown.document.roots.iter().rev().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = shown.node(id) else { continue };
        if !node.visible {
            continue;
        }
        if let Some(image) = image_asset(node).and_then(|id| s.layer_thumbnail(id))
            && image.error().is_none()
        {
            return Some(image);
        }
        stack.extend(node.children.iter().rev());
    }
    None
}

fn layer_icon(s: &Ink, node: &Node, tint: rune::Color, faded: bool) -> El {
    let glyph = glyph(s.shown(), node);
    if std::ptr::eq(glyph, &icons::IMAGE)
        && let Some(image) = image_asset(node).and_then(|id| s.layer_thumbnail(id))
        && image.error().is_none()
    {
        return el()
            .size(16., 16.)
            .pixels_fit(image.pixels(), SurfaceFit::Fill)
            .opacity(if faded { 0.5 } else { 1. });
    }
    icon(glyph, 16.).color(if faded { tint.alpha(0.5) } else { tint })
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
    let dried = crate::chat::dry(s, now, tx);
    let followed = tabs_pages::follow(s, tx);
    let opened = spring(s, now, tx) || followed || dried;
    // A selection box changes the selection as it is dragged. The list waits for the result.
    if s.at_home
        || !s.layers_visible()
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

static CHATS: Icon = Icon {
    name: "ink-chats",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" d="M3 4H15V13H8L4 16V13H3ZM18 8H21V18H20V21L16 18H9V16"/>"#,
};

fn header(s: &Ink, width: f32) -> El {
    const TABS: [(Option<LeftTab>, &str, &Icon, &str); 5] = [
        (None, "Chats", &CHATS, ""),
        (Some(LeftTab::Chat), "Chat", &icons::MESSAGE, "show-chat"),
        (
            Some(LeftTab::Layers),
            "Layers",
            &icons::LAYERS,
            "show-layers",
        ),
        (
            Some(LeftTab::Components),
            "Components",
            &icons::PANELS,
            "show-components",
        ),
        (
            Some(LeftTab::Slides),
            "Slides",
            &icons::SLIDES,
            "show-slides",
        ),
    ];
    const SLOT: f32 = 36.;
    let k = &*kit();
    let active = (!crate::chat::chats_shown(s)).then_some(s.left_tab);
    let at = TABS.iter().position(|tab| tab.0 == active).unwrap();
    let label = t(TABS[at].1);
    let measured = rune::text::measure(label, &[], ink().tab_active, None).0;
    let selected_width = (42. + measured).min(width - 2. * space::ROW - 4. * SLOT);
    let reduced = settings::reduced_motion();
    let active_fill = ink().wet.map_or(k.c.layer_02, |wet| wet.chosen);
    let mut tabs = row()
        .key("layers-header")
        .role("tablist")
        .focus_group()
        .w_full()
        .h(HEADER)
        .shrink_by(0.)
        .pt(2.)
        .px(space::ROW)
        .gap(space::TIGHT)
        .items_start();
    if !reduced {
        tabs = tabs.child(
            el().key("indicator")
                .absolute(space::ROW + at as f32 * SLOT, 2.)
                .size(selected_width, space::REGULAR)
                .fill(active_fill)
                .animated_changes()
                .animate_layout()
                .frame_motion(Curve::ease_in_out(0.2)),
        );
    }
    for (tab, name, glyph, action) in TABS {
        let on = tab == active;
        let label = t(name);
        let mut button = row()
            .key(format!("tab/{name}"))
            .size(if on { selected_width } else { space::BAR }, space::REGULAR)
            .gap(space::LABEL)
            .center()
            .role("tab")
            .label(label)
            .a11y_selected(on)
            .focus_selected(on)
            .help(label)
            .help_keys(Action::find(action).into_iter().flat_map(Action::caps));
        if reduced && ink().wet.is_some() {
            if on {
                button = button.fill(active_fill);
            }
        } else if reduced {
            button = button.child(
                el().key("indicator")
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .fill(k.c.layer_02)
                    .animated_changes()
                    .opacity(if on { 1. } else { 0. })
                    .opacity_motion(Curve::ease_in_out(0.16)),
            );
        }
        button =
            button.child(icon(glyph, 16.).color(if on { k.c.text_base } else { k.c.icon_muted }));
        if on {
            button = button.child(
                text(label)
                    .font(ink().tab_active)
                    .color(k.c.text_base)
                    .max_w(selected_width - 26.)
                    .truncate(),
            );
        } else {
            button = k.interactive(button);
        }
        if tab == Some(LeftTab::Chat) && !on && s.chat.has_unread() {
            button = button
                .label(format!("{label}, {}", t("New reply")))
                .child(dot(k.c.bg_accent, 6.).pin(None, Some(4.), Some(2.), None));
        }
        let button = wet::quiet(
            format!("left-tab/{name}"),
            wet::From::Foot,
            if on { active_fill } else { k.c.bg_base },
            button,
        );
        tabs = tabs.child(
            keyboard_button(button)
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    crate::chat::select_chats(s, tab.is_none());
                    match tab {
                        Some(LeftTab::Chat) => crate::chat::open(s, tx),
                        Some(other) => settings::show_tab(s, other),
                        None if tx.by_keys() => tx.focus_when_shown("chat/threads", true),
                        None => {}
                    }
                }),
        );
    }
    tabs
}

/// The left panel, and the message box under it in every tab.
pub fn panel(s: &Ink, layer: &mut Vec<El>) -> El {
    let place = s.place();
    let (width, height) = (place.left_width, place.column());
    let panel = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .clip_rounded(kit().radius.xl)
        .child(header(s, width));
    let panel = match s.left_tab {
        LeftTab::Chat => {
            let room = s.left_body() + (PANEL_HEADER - HEADER);
            panel.child(if crate::chat::chats_shown(s) {
                crate::chat::chats(s, width, room)
            } else {
                crate::chat::conversation(s, layer, width, room)
            })
        }
        LeftTab::Layers => panel
            .child(tabs_pages::list(s))
            .child(find_bar(s, found(s).as_ref()))
            .child(tree(s)),
        LeftTab::Components => panel.child(crate::design::components_panel(s, layer)),
        LeftTab::Slides => panel.child(crate::slides::panel(s)),
    };
    let column = col()
        .key("layers")
        .h(height)
        .pt(48.)
        .fill(kit().c.bg_base)
        .hit()
        .on_background_press(|_: &mut Ink| {})
        .child(
            col()
                .key(format!("left-column/{}", s.tab_id))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .child(panel)
                .children(crate::chat::working(s))
                .children(
                    (!crate::settings::with_composer(s))
                        .then(|| crate::chat::message_box(s, layer, width, height)),
                ),
        );
    resizable(column, Side::Left, width, [LEFT[0], place.left_most])
}

fn empty(s: &Ink) -> El {
    let k = &*kit();
    let query = s.ext.settings.find.edit.text.trim();
    let wet = ink().wet.is_some();
    let (glyph, title, detail, action) = if query.is_empty() {
        let frame = crate::settings::shortcut_label(Action::binding("tool-frame"));
        (
            &icons::LAYERS,
            t(if wet {
                "Nothing on this page yet"
            } else {
                "Draw a frame or ask for one"
            })
            .to_owned(),
            if frame.is_empty() {
                t(if wet {
                    "Draw a sheet or ask an agent to make one."
                } else {
                    "Choose Frame in the toolbar, or tell an agent what you need."
                })
                .to_owned()
            } else {
                tf(
                    if wet {
                        "Press {0} to draw a sheet, or tell an agent what you need."
                    } else {
                        "Press {0} to draw a frame, or tell an agent what you need."
                    },
                    &[&frame],
                )
            },
            crate::widgets::soft_button(t(if wet { "Draw a sheet" } else { "Draw a frame" }))
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    if let Some(action) = Action::find("tool-frame") {
                        action.perform(s, tx);
                    }
                })
                .build(k)
                .key("layers/draw-frame"),
        )
    } else {
        let (detail, action) = if s.full().pages.len() > 1 {
            (
                t("Search the whole design for a matching layer."),
                crate::widgets::soft_button(t("Search all pages"))
                    .on_press(|s: &mut Ink, tx: &mut Tx| {
                        let query = s.ext.settings.find.edit.text.trim().to_owned();
                        s.search_design(query, tx);
                    })
                    .build(k)
                    .key("find-all-pages"),
            )
        } else {
            (
                t("Try another name, text or layer ID."),
                crate::widgets::soft_button(t("Clear search"))
                    .on_press(|s: &mut Ink, tx: &mut Tx| {
                        clear_find(s);
                        open_find(s, tx);
                    })
                    .build(k)
                    .key("find-again"),
            )
        };
        (
            &icons::SEARCH,
            if wet {
                t("No layer has that name").to_owned()
            } else {
                tf("Nothing called “{0}”", &[query])
            },
            detail.to_owned(),
            action,
        )
    };
    let width = s.layers_width().min(232.) - 40.;
    col()
        .key("empty-layers")
        .w_full()
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default())
        .py(space::REGULAR)
        .gap(EDGE)
        .items_center()
        .child(icon(glyph, 20.).color(k.c.icon_muted))
        .child(
            text(&title)
                .font(ink().title)
                .color(k.c.text_base)
                .max_w(width)
                .align(rune::Align::Center)
                .truncate()
                .help_when_truncated(title),
        )
        .child(
            text(detail)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .max_w(width)
                .align(rune::Align::Center)
                .wrap(),
        )
        .child(action.h(space::REGULAR))
}

/// The rows, which redraw without the rest of the window when only the hovered layer changes.
fn tree(s: &Ink) -> El {
    let count = listed(s).len();
    if count == 0 {
        return empty(s);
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
        row_height(),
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
    let wet = ink().wet.is_some();
    let height = row_height();
    let inset = if wet { space::ROW } else { 0. };
    let shown = s.shown();
    let Some(node) = shown.node(&line.id) else {
        return el().h(height);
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
        k.c.text_weak
    };
    let hit = hits.and_then(|hits| hits.get(&line.id));
    // While searching, layers that only hold a match are there to say where it is.
    let hidden = shown.item(&id).is_some_and(|item| !item.visible);
    let inside = !selected
        && shown
            .ancestry(&id)
            .skip(1)
            .any(|parent| s.selection.iter().any(|id| id == parent));
    let faded = hidden || (hits.is_some() && hit.is_none());

    let arrow = match line.open {
        Some(open) => {
            let id = id.clone();
            row()
                .key("arrow")
                .size(16., height)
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
        None => el().size(16., height),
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
            .font(if selected {
                ink().layer_active
            } else {
                ink().layer_label
            })
            .color(if faded && !wet {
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
    let people = others.len() as f32 * 26.;
    let branch = wet && line.open.is_some();
    let arrow_space = if branch { 16. } else { 0. };
    let width = s.layers_width();
    let available = width - ROW_CHROME - people - arrow_space;
    let step = if wet { 23. } else { 16. };
    let depth = line
        .depth
        .min(((available - NAME_ROOM - 2. * SWITCH) / step) as usize);
    let indent = depth as f32 * step;
    let mut guides = Shape::new();
    if !wet {
        for level in 0..depth {
            let x = 17.5 + level as f32 * step;
            guides = guides.line([x, 0.], [x, height], 1., LineCap::Butt, k.c.border_base);
        }
    }

    let renaming = s.renaming.as_ref().is_some_and(|r| r.id == id);
    let switches = !renaming
        && (s.hover.id.as_ref() == Some(&id)
            || s.ext.settings.listed.focused.as_ref() == Some(&id));
    let reserved = if switches || node.locked {
        2. * SWITCH
    } else if !node.visible {
        SWITCH
    } else {
        0.
    };
    let room = available - indent - reserved;
    // A search hit takes precedence over the layer's usual detail.
    let detail = match hit {
        Some(Hit::Text(excerpt)) => Some(format!("“{excerpt}”")),
        Some(Hit::Id) => Some(line.id.clone()),
        _ if !others.is_empty() || reserved > 0. || faded => None,
        _ if node.kind == Kind::Text && node.name != node.text => node
            .text
            .lines()
            .next()
            .filter(|text| !text.is_empty())
            .map(|text| text.chars().take(80).collect()),
        _ if node.kind == Kind::Frame => match node.layout.direction {
            Direction::Row => Some(t("Row").to_owned()),
            Direction::Column => Some(t("Column").to_owned()),
            Direction::Grid => Some(t("Grid").to_owned()),
            Direction::Free => None,
        },
        _ => None,
    };
    let detail = detail
        .filter(|_| !renaming && room >= NAME_ROOM + 28.)
        .map(|value| {
            let matched = matches!(hit, Some(Hit::Text(_) | Hit::Id));
            let label = text(value.as_str())
                .help(value)
                .font(k.ty.mono)
                .max_w((room - NAME_ROOM - space::ROW).min(108.))
                .truncate();
            if matched {
                label.fill(ink().found).color(ink_color).px(4.)
            } else {
                label.color(if selected {
                    k.c.text_weak
                } else {
                    k.c.text_faint
                })
            }
        });
    let mut leading = row().items_center().gap(5.);
    let mut buttons = row()
        .key("switches")
        .pin(
            None,
            Some(0.),
            Some(if wet { space::ROW } else { ROW_END - 4. }),
            Some(0.),
        )
        .items_center();
    let trailing = if !wet {
        leading = leading.child(arrow);
        None
    } else {
        branch.then_some(arrow)
    };
    let leading = leading.child(layer_icon(s, node, tint, faded && !wet));
    let mut content = row()
        .key("row")
        .grow(1.)
        .min_w(0.)
        .h(height)
        .pl(9. + indent)
        .pr(ROW_END + reserved + people + arrow_space)
        .gap(if wet { 9. } else { space::ROW })
        .items_center()
        .shape(guides)
        .role("treeitem")
        .a11y_selected(selected)
        .label(node.name.as_str())
        .description(layer_description(shown, node, line, hidden))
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
        .on_focus_within_change({
            let id = id.clone();
            move |s: &mut Ink, focused, tx| {
                let active = &mut s.ext.settings.listed.focused;
                if focused && tx.focus_visible() {
                    *active = Some(id.clone());
                } else {
                    active.take_if(|previous| *previous == id);
                }
            }
        })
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
        .children(s.ext.activity.row(&id, width - 2. * inset, height))
        .child(leading)
        .child(name)
        .children(detail);
    content = if wet && !renaming {
        let base = if selected {
            ink().row
        } else if inside {
            ink().context.ask
        } else {
            k.c.bg_base
        };
        wet::row(
            format!("layer/{}/{id}", s.tab_id),
            base,
            ink_color,
            content.fill(base),
        )
    } else if selected {
        content.fill(ink().row)
    } else if inside {
        content.fill(ink().context.ask).hover_fill(k.c.hover)
    } else {
        content.hover(k.c.hover)
    };

    for other in others {
        buttons = buttons.child(session_mark(s, other).mr(4.));
    }
    let toggle =
        |key: &'static str, glyph, label: &'static str, property: &'static str, on: bool| {
            let id = id.clone();
            keyboard_button(
                k.interactive(
                    row()
                        .key(key)
                        .size(SWITCH, height - 2.)
                        .center()
                        .role("button")
                        .label(t(label))
                        .help(t(label))
                        .child(icon(glyph, 12.).color(k.c.icon_muted)),
                ),
            )
            .on_press(move |s: &mut Ink| switch(s, &id, label, property, on))
        };
    if switches || node.locked {
        let (glyph, label) = if node.locked {
            (&icons::LOCK, "Unlock")
        } else {
            (&icons::UNLOCK, "Lock")
        };
        buttons = buttons.child(toggle("lock", glyph, label, "locked", !node.locked));
    }
    if switches || !node.visible {
        let (glyph, label) = if node.visible {
            (&icons::EYE, "Hide")
        } else {
            (&icons::EYE_OFF, "Show")
        };
        buttons = buttons.child(toggle("eye", glyph, label, "visible", !node.visible));
    } else if node.locked {
        buttons = buttons.child(el().w(SWITCH));
    }
    content = content.child(buttons.children(trailing));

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
            let color = ink().wet.map_or(ink().selection, |wet| wet.blue);
            let left = if wet { 9. } else { 30. } + indent;
            content = match drop.place {
                Place::Inside => content.border(1.5, color),
                Place::Above => content.child(
                    el().key("drop")
                        .pin(Some(left), Some(0.), Some(4.), None)
                        .h(2.)
                        .fill(color),
                ),
                Place::Below => content.child(
                    el().key("drop")
                        .pin(Some(left), None, Some(4.), Some(0.))
                        .h(2.)
                        .fill(color),
                ),
            };
        }
    }
    if wet && faded && !renaming && !switches {
        content = content.opacity(0.45);
    }
    row()
        .w_full()
        .h(height)
        .px(inset)
        .items_start()
        .child(content)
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

fn layer_description(shown: &Shown, node: &Node, line: &Line, hidden: bool) -> String {
    let kind = match node.kind {
        _ if node.component => "Component",
        _ if shown.is_instance(&node.id) => "Instance",
        Kind::Frame if crate::shapes::is_note(node) => "Sticky note",
        Kind::Frame if ink().wet.is_some() => "Sheet",
        Kind::Frame => "Frame",
        Kind::Group => "Group",
        Kind::Rectangle if image_asset(node).is_some() => "Image",
        Kind::Rectangle => "Rectangle",
        Kind::Ellipse => "Ellipse",
        Kind::Text => "Text",
        Kind::Path => "Path",
        Kind::Instance => "Instance",
    };
    let mut description = tf("{0}, level {1}", &[t(kind), &(line.depth + 1).to_string()]);
    if let Some(parent) = shown.parent(&line.id).and_then(|id| shown.node(id)) {
        description.push_str(&tf(", in {0}", &[&parent.name]));
    }
    if let Some(expanded) = line.open {
        description.push_str(t(if expanded {
            ", expanded"
        } else {
            ", collapsed"
        }));
    }
    if shown.is_locked(&line.id) {
        description.push_str(t(", locked"));
    }
    if hidden {
        description.push_str(t(", hidden"));
    }
    description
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
const COMBINE: (&str, &[&str]) = (
    "Combine",
    &["union", "subtract", "intersect", "exclude", "text-on-path"],
);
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

pub(super) fn submenu(s: &Ink, (title, ids): (&'static str, &[&str])) -> Option<MenuItem> {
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
    let [x, y] = match s.open {
        Some(Open::Context(at)) if ink().wet.is_some() => {
            context::show(s, layer, at);
            return;
        }
        Some(Open::Context(at) | Open::LayerActions(at)) => at,
        _ => return,
    };
    let some =
        |ids: &[&str]| -> Vec<MenuItem> { ids.iter().filter_map(|id| entry(s, id)).collect() };
    let mut sections: Vec<Vec<MenuItem>> = if s.selection.is_empty() {
        vec![
            some(&["paste", "select-all", "find-layer"]),
            some(&[
                "fit-all",
                "show-directions",
                "rulers",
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
    wet::pour_overlay(menu, &menu_kit(), layer);
}
