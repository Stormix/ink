//! The selection's properties. Fields show what every selected layer shares and edit all of them.

mod page;
mod place;
pub mod spacing;
pub mod tidy;

use crate::widgets::Button;
use ink_model::{
    Align, ColumnTrack, Command, Direction, Kind, Node, Patch, PathEdit, Point, Sizing,
};
use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::ButtonVariant;
use serde_json::{Value, json};

use crate::{
    icons,
    icons::icon,
    layers::glyph,
    overlay::number,
    path,
    requests::variations,
    settings::{self, t, tf, tn},
    shapes,
    state::{Draft, Grab, HUMAN, Ink, Shown, patch},
    theme::space::{self, EDGE},
    theme::{ink, kit},
    typography,
    widgets::{
        CONTROL, PANEL_HEADER, action_choices, choices, field, linked_field, right_panel, select,
        surface, word_pair,
    },
};

const OWN: &[&str] = &[
    "name",
    "x",
    "y",
    "width",
    "height",
    "rotation",
    "opacity",
    "radius",
    "padding",
    "tracks",
    "font_family",
    "font_size",
    "anchor_x",
    "anchor_y",
];

/// Every field with an editor, including those `shapes` and `typography` read and write.
pub fn fields() -> impl Iterator<Item = &'static str> {
    let modules = [
        OWN,
        shapes::FIELDS,
        typography::FIELDS,
        spacing::FIELDS,
        tidy::FIELDS,
    ];
    modules.into_iter().flatten().copied()
}

pub fn is_numeric(key: &str) -> bool {
    if typography::FIELDS.contains(&key) {
        return typography::is_numeric(key);
    }
    !matches!(key, "name" | "padding" | "tracks" | "font_family")
}

pub fn step(key: &str) -> f32 {
    if typography::FIELDS.contains(&key) {
        return typography::step(key);
    }
    1.
}

/// How far an arrow key moves a value. Positions and sizes follow the nudge preferences.
pub fn key_step(key: &str, large: bool) -> f32 {
    if matches!(key, "x" | "y" | "width" | "height") {
        return settings::nudge_step(large);
    }
    step(key) * if large { 10. } else { 1. }
}

fn label(key: &str) -> &'static str {
    if let Some(label) = shapes::label(key) {
        return label;
    }
    match key {
        "link" => "Change link",
        "line_height" | "letter_spacing" | "paragraph_spacing" => "Change type",
        "name" => "Rename",
        "x" | "y" => "Move",
        "width" | "height" => "Resize",
        "rotation" => "Rotate",
        "opacity" => "Change strength",
        "radius" => "Round corners",
        "padding" | "tracks" => "Change layout",
        "font_family" | "font_size" => "Change type",
        "anchor_x" | "anchor_y" => "Move anchor",
        _ => "Edit",
    }
}

// Reading

fn read(s: &Ink, shown: &Shown, id: &str, key: &str) -> Option<String> {
    let node = shown.node(id)?;
    let local = shown.local(id)?;
    if let Some(words) = typography::read_words(s, shown, id, key) {
        return words;
    }
    if typography::FIELDS.contains(&key) {
        return typography::read(node, key);
    }
    if let Some(value) = shapes::read(node, key) {
        return Some(number(value));
    }
    Some(number(match key {
        "name" => return Some(node.name.clone()),
        "font_family" => return Some(node.font_family.clone()),
        "tracks" => {
            let tracks = node.layout.tracks.as_ref()?;
            return Some(
                tracks
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        "padding" => {
            let [top, right, bottom, left] = node.layout.padding.map(number);
            return Some(match (top == bottom, right == left, top == right) {
                (true, true, true) => top,
                (true, true, false) => format!("{top} {right}"),
                _ => format!("{top} {right} {bottom} {left}"),
            });
        }
        "x" => local.x,
        "y" => local.y,
        "width" => local.width,
        "height" => local.height,
        "rotation" => node.rotation,
        "opacity" if crate::prototype::posing::sets(s, node, "opacity") => node.opacity * 100.,
        "opacity" => shown.document.nodes.get(id).unwrap_or(node).opacity * 100.,
        "radius" => match node.shape.corners {
            // Corners that differ show as Mixed.
            Some([first, rest @ ..]) => rest.iter().all(|r| *r == first).then_some(first)?,
            None => node.radius,
        },
        "font_size" => node.font_size,
        "anchor_x" | "anchor_y" => {
            let (.., anchor, _) = path::anchor_in(s, shown)?;
            if key == "anchor_x" {
                anchor.position.x
            } else {
                anchor.position.y
            }
        }
        _ => return None,
    }))
}

/// What a field shows: the shared value, or nothing when the layers differ.
fn shared(s: &Ink, key: &str) -> Option<String> {
    if let Some(axis) = spacing::axis(key) {
        return spacing::value(s, axis);
    }
    if tidy::FIELDS.contains(&key) {
        return tidy::value(s, key).map(number);
    }
    let mut values = s.selection.iter().map(|id| read(s, s.shown(), id, key));
    let first = values.next()??;
    values
        .all(|value| value.as_ref() == Some(&first))
        .then_some(first)
}

/// Whether the selected layers differ, so an empty field isn’t taken for an empty value.
pub fn is_mixed(s: &Ink, key: &str) -> bool {
    shared(s, key).is_none()
}

/// One layer's own number, without the edit in progress.
fn value(s: &Ink, id: &str, key: &str) -> Option<f32> {
    let shown = s.committed();
    let text = read(s, shown, id, key)?;
    // A field can show a word, such as Auto, that still stands for a number.
    let natural = || typography::natural(shown.node(id)?, key);
    text.parse().ok().or_else(natural)
}

/// Brings the fields up to date, except one being typed in.
pub fn refresh(s: &mut Ink) {
    spacing::refresh(s);
    s.tidy = tidy::measure(s.shown(), &s.selection);
    // Keep the focused control alive when a preview pushes a card outside its clipping frame.
    if s.is_previewing()
        && matches!(s.tidy, Some(Err(_)))
        && (s.drafts.keys().any(|key| tidy::FIELDS.contains(key))
            || s.grab.as_ref().is_some_and(|g| g.spacing))
    {
        s.tidy = tidy::measure(s.committed(), &s.selection);
    }
    for key in fields() {
        if !s.drafts.contains_key(key) {
            rewrite(s, key);
        }
    }
}

fn rewrite(s: &mut Ink, key: &'static str) {
    let text = shared(s, key).unwrap_or_default();
    let field = s.fields.get_mut(key).expect("every field has an editor");
    if field.text != text {
        field.replace_text(text);
    }
}

pub fn revert(s: &mut Ink, key: &'static str) {
    s.cancel_preview();
    s.drafts.remove(key);
    rewrite(s, key);
}

// Writing

fn write(s: &Ink, id: &str, key: &str, text: &str) -> Option<Vec<Command>> {
    let shown = s.committed();
    let node = shown.node(id)?;
    let text = text.trim();
    if let Some(words) = typography::write_words(s, id, key, text) {
        return words;
    }
    if typography::FIELDS.contains(&key) {
        return Some(s.set(id, typography::write(node, key, text)?));
    }
    let fields = match key {
        "name" | "font_family" => {
            if text.is_empty() {
                return None;
            }
            patch([(key, json!(text))])
        }
        "tracks" => {
            let mut layout = node.layout.clone();
            layout.tracks.as_ref()?;
            layout.tracks = Some(ColumnTrack::parse_list(text)?);
            patch([("layout", json!(layout))])
        }
        "padding" => {
            let sides = settings::expr::list(text)?;
            if sides.iter().any(|side| *side < 0.) {
                return None;
            }
            let padding = match sides[..] {
                [all] => [all; 4],
                [block, inline] => [block, inline, block, inline],
                [top, right, bottom, left] => [top, right, bottom, left],
                _ => return None,
            };
            patch([(
                "layout",
                json!(ink_model::Layout {
                    padding,
                    ..node.layout.clone()
                }),
            )])
        }
        _ => {
            let text = if key == "rotation" && ink().wet.is_some() {
                text.strip_suffix('°').unwrap_or(text).trim_end()
            } else {
                text
            };
            return write_number(s, id, node, key, settings::number(text)?);
        }
    };
    Some(s.set(id, fields))
}

fn write_number(s: &Ink, id: &str, node: &Node, key: &str, value: f32) -> Option<Vec<Command>> {
    if let Some(fields) = shapes::write(node, key, value) {
        return Some(s.set(id, fields));
    }
    let positive = value.max(0.);
    let fields = match key {
        "x" | "y" => patch([(key, json!(value))]),
        "width" => patch([
            ("width", json!(positive.max(1.))),
            ("width_mode", json!(Sizing::Fixed)),
        ]),
        "height" => patch([
            ("height", json!(positive.max(1.))),
            ("height_mode", json!(Sizing::Fixed)),
        ]),
        "rotation" => patch([("rotation", json!(value.rem_euclid(360.)))]),
        "opacity" => patch([("opacity", json!((value / 100.).clamp(0., 1.)))]),
        "radius" => shapes::set_radius(node, positive),
        "font_size" => patch([("font_size", json!(value.max(1.)))]),
        "anchor_x" | "anchor_y" => {
            let (contour, index, anchor, _) = path::anchor_in(s, s.committed())?;
            let position = if key == "anchor_x" {
                Point {
                    x: value,
                    ..anchor.position
                }
            } else {
                Point {
                    y: value,
                    ..anchor.position
                }
            };
            let edit = PathEdit::Move {
                contour,
                index,
                position,
            };
            if position == anchor.position {
                return Some(vec![]);
            }
            let commands = vec![Command::EditPath {
                id: id.into(),
                edit,
            }];
            return Some(crate::path::editing_commands(s, id, commands));
        }
        _ => return None,
    };
    Some(s.set(id, fields))
}

// Typing and dragging

/// Remembers what a field edits and the revision it was read at.
fn capture(s: &mut Ink, key: &'static str) {
    let text = shared(s, key).unwrap_or_default();
    s.drafts.insert(
        key,
        Draft {
            base: s.revision(),
            text,
            ids: s.selection.clone(),
        },
    );
}

/// Starts editing a field. Fields can share a property, so any other one commits first.
pub fn begin(s: &mut Ink, key: &'static str) {
    s.finish_drafts();
    rewrite(s, key);
    capture(s, key);
}

/// Covers typing that arrives without a focus change before it.
pub fn typing(s: &mut Ink, key: &'static str) {
    if !s.drafts.contains_key(key) {
        capture(s, key);
    }
    // Arrow keys already put this field's value on the canvas, so typing keeps it current.
    if s.is_previewing() || spacing::axis(key).is_some() || tidy::FIELDS.contains(&key) {
        preview_typed(s, key);
    }
}

/// Shows what a field says on the canvas, until it is committed.
fn preview_typed(s: &mut Ink, key: &'static str) {
    let (Some(draft), text) = (s.drafts.get(key), &s.fields[key].text) else {
        return;
    };
    if let Some(axis) = spacing::axis(key) {
        if let Some(gap) = settings::number(text).filter(|n| *n >= 0.) {
            spacing::edit(s, draft.base, &draft.ids.clone(), axis, Some(gap), false);
        } else {
            s.cancel_preview();
        }
        return;
    }
    if tidy::FIELDS.contains(&key) {
        let commands = tidy::typed(s, draft.base, &draft.ids, key, text).unwrap_or_default();
        s.preview(commands);
        return;
    }
    let commands: Vec<Vec<Command>> = draft
        .ids
        .iter()
        .filter_map(|id| write(s, id, key, text))
        .collect();
    s.preview(commands.concat());
}

/// What a field can hold, so arrow keys stop where the layers do.
fn limits(key: &str) -> [f32; 2] {
    if spacing::axis(key).is_some() {
        return [0., f32::MAX];
    }
    match key {
        "width" | "height" | "font_size" => [1., f32::MAX],
        "radius" => [0., f32::MAX],
        "opacity" => [0., 100.],
        _ => [f32::MIN, f32::MAX],
    }
}

/// Changes a number with the arrow keys. The steps become one edit when the field is left.
pub fn step_by(s: &mut Ink, key: &'static str, by: f32) {
    let typed = s.fields[key].text.clone();
    if typed.trim().is_empty() && spacing::axis(key).is_none() && is_mixed(s, key) {
        // There is no one number to type over, so each layer moves from its own.
        if key == "gap" {
            tidy::nudge_gap(s, by);
        } else {
            offset(s, key, by, true);
        }
        return;
    }
    let shown = || match spacing::axis(key) {
        Some(axis) => spacing::start(s, axis),
        None => tidy::value(s, key).or_else(|| value(s, s.selection.first()?, key)),
    };
    let Some(now) = settings::number(&typed).or_else(shown) else {
        return;
    };
    if !s.drafts.contains_key(key) {
        capture(s, key);
    }
    let [low, high] = tidy::limits(s, key).unwrap_or_else(|| limits(key));
    let next = number((now + by).clamp(low, high));
    let field = s.fields.get_mut(key).expect("every field has an editor");
    field.replace_text_recorded(next);
    let end = field.text.len();
    field.set_selection(0, end);
    preview_typed(s, key);
}

/// Commits a field to the layers it was opened on. False when it lost to a newer edit.
pub fn commit(s: &mut Ink, key: &'static str) -> bool {
    let mut kept = true;
    if let Some(Draft {
        base,
        text: before,
        ids,
    }) = s.drafts.remove(key)
    {
        let typed = s.fields[key].text.clone();
        if typed == before {
            // Arrow keys that ended where they began leave nothing to commit.
            s.cancel_preview();
        } else if let Some(axis) = spacing::axis(key) {
            if let Some(gap) = settings::number(&typed).filter(|n| *n >= 0.) {
                kept = spacing::edit(s, base, &ids, axis, Some(gap), true);
            } else {
                s.cancel_preview();
                s.fail(
                    t("Spacing didn’t change"),
                    t("Enter a gap of zero or more."),
                );
                kept = false;
            }
        } else if tidy::FIELDS.contains(&key) {
            kept = tidy::commit(s, base, &ids, key, &typed);
        } else {
            if ids.iter().any(|id| s.committed().node(id).is_none()) {
                s.fail(
                    t("A layer was deleted while you were editing it"),
                    tf("You typed: {0}", &[&typed]),
                );
                kept = false;
            } else {
                let commands: Option<Vec<Vec<Command>>> =
                    ids.iter().map(|id| write(s, id, key, &typed)).collect();
                if let Some(commands) = commands {
                    kept = s.apply_from(base, label(key), commands.concat());
                } else if shared(s, key).unwrap_or_default() != before {
                    // Someone removed or changed what the field was editing.
                    s.fail(
                        t("That property changed while you were editing it"),
                        tf("You typed: {0}", &[&typed]),
                    );
                    kept = false;
                } else if key == "tracks" {
                    s.fail(
                        t("Check the column widths"),
                        t("Enter 1 to 100 widths separated by spaces, such as 240px 1fr. Use positive fractions and zero or more pixels."),
                    );
                    kept = false;
                } else if is_numeric(key) || key == "padding" {
                    s.fail(
                        tf("“{0}” isn’t a number", &[&typed]),
                        t("Type a number or a sum, such as (100-8)/2"),
                    );
                }
            }
        }
    }
    rewrite(s, key);
    if s.fields[key].focused {
        capture(s, key);
    }
    kept
}

/// Commits a field that lost focus.
pub fn leave(s: &mut Ink, key: &'static str) {
    commit(s, key);
    s.drafts.remove(key);
}

/// Commits every field being typed in.
pub fn commit_drafts(s: &mut Ink) -> bool {
    let keys: Vec<&'static str> = s.drafts.keys().copied().collect();
    keys.into_iter()
        .fold(true, |kept, key| commit(s, key) && kept)
}

/// Remembers what a drag edits and the revision it began at.
pub fn grab(s: &mut Ink) -> Grab {
    let grab = Grab {
        base: s.revision(),
        ids: s.selection.clone(),
        spacing: false,
    };
    s.grab.get_or_insert(grab).clone()
}

/// Moves a number by the same amount on every layer while a label is dragged, and commits it when
/// the drag ends. Layers that differ keep their differences.
pub fn offset(s: &mut Ink, key: &'static str, by: f32, done: bool) {
    if let Some(axis) = spacing::axis(key) {
        if let Some(Grab { base, ids, .. }) = s.grab.clone()
            && let Some(start) = spacing::start(s, axis)
        {
            spacing::edit(s, base, &ids, axis, Some((start + by).max(0.)), done);
        }
        return;
    }
    if tidy::FIELDS.contains(&key) {
        tidy::scrub(s, key, by, done);
        return;
    }
    let Grab { base, ids, .. } = grab(s);
    let commands: Vec<Command> = ids
        .iter()
        .filter_map(|id| write(s, id, key, &number(value(s, id, key)? + by)))
        .flatten()
        .collect();
    if done {
        s.apply_from(base, label(key), commands);
        s.drafts.remove(key);
        rewrite(s, key);
        if s.fields[key].focused {
            capture(s, key);
        }
    } else {
        s.preview(commands);
    }
}

/// Changes every selected layer with a function of its current properties.
fn change(s: &mut Ink, label: &str, fields: impl Fn(&Node) -> Option<Patch>) {
    s.finish_drafts();
    let commands = s
        .selection
        .iter()
        .filter_map(|id| Some(s.set(id, fields(s.committed().node(id)?)?)))
        .flatten()
        .collect();
    s.apply(label, commands);
}

fn set_all(s: &mut Ink, label: &str, key: &'static str, value: Value) {
    change(s, label, |_| Some(patch([(key, value.clone())])));
}

// Sections

pub fn note(message: &str) -> El {
    let k = &*kit();
    text(t(message))
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
}

fn every<T: PartialEq>(s: &Ink, read: impl Fn(&Node) -> T) -> Option<T> {
    let mut values = s
        .selection
        .iter()
        .filter_map(|id| s.shown().node(id))
        .map(read);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

pub fn panel(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let header = PANEL_HEADER + crate::chrome::right_header_space(s);
    let room = s.right_panel_room();
    let selected = s.selection.first().and_then(|id| s.shown().node(id));
    let body = if let Some(first) = selected {
        let compact = settings::prefs().compact;
        let head = selection_header(s, first, options(s, layer, compact));
        let mut sections = vec![head];
        sections.extend(tidy::section(s, layer));
        sections.extend(place::sections(s, layer, compact));
        if compact {
            sections.extend(essentials(s, layer));
        } else {
            sections.extend(self::sections(s, first, layer));
        }
        col()
            .key("selection")
            .w_full()
            .pb(space::ROW)
            .children(sections)
    } else {
        page::properties(s, layer)
    };
    let ready = variation_progress(s);
    let ready_height = if ready.is_some() { space::SMALL } else { 0. };
    let footer = (selected.is_some() || crate::exports::running(s))
        .then(|| crate::exports::footer(s, layer, room - ready_height));
    let fixed = ready_height + footer.as_ref().map_or(0., |(_, height)| *height);
    let content = surface(col().key("inspector"))
        .clip_rounded(k.radius.xl)
        .h(header + room.max(fixed + CONTROL))
        .child(crate::chrome::panel_tabs(s))
        .child(
            k.scroll_bar(
                col()
                    .key("properties")
                    .grow(1.)
                    .min_h(0.)
                    .scroll(ScrollSpec::default())
                    .child(body),
            ),
        )
        .children(ready.map(|button| button.h(space::SMALL)))
        .children(footer.map(|(view, _)| view));
    right_panel(s, content)
}

fn options(s: &Ink, layer: &mut Vec<El>, compact: bool) -> El {
    use crate::design::{item, menu, small};
    let label = t("Property options");
    let toggle = if compact {
        "Show every property"
    } else {
        "Show only the essentials"
    };
    menu(
        s,
        layer,
        "property-options".into(),
        label,
        small(&icons::MORE, label),
        |menu| {
            let mut menu = menu.item(item(t(toggle), |s, _| settings::toggle_compact(s)));
            for action in crate::compare::ACTIONS {
                if (action.ready)(s).is_ok() {
                    menu = menu.item(item(t(action.title), move |s, tx| action.perform(s, tx)));
                }
            }
            for id in ["ask-agent", "explore-variations"] {
                if let Some(action) = settings::Action::find(id)
                    && (action.ready)(s).is_ok()
                {
                    menu = menu.item(item(t(action.title), move |s, tx| action.perform(s, tx)));
                }
            }
            menu
        },
    )
}

fn selection_header(s: &Ink, first: &Node, options: El) -> El {
    let k = &*kit();
    let wet = ink().wet.is_some() && !settings::prefs().compact;
    let head = col().px(EDGE).pb(if wet { 12. } else { space::ROW });
    let gap = if ink().wet.is_some() {
        9.
    } else {
        space::LABEL
    };
    let title = row().h(space::REGULAR).items_center().gap(gap);
    let detail = |label: String| {
        text(label)
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .ml(16. + gap)
            .min_w(0.)
            .truncate()
    };
    let shown = s.shown();
    let Some(id) = s.single() else {
        let names = s
            .selection
            .iter()
            .take(3)
            .filter_map(|id| shown.node(id))
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return head
            .child(
                title
                    .child(icon(&icons::LAYERS, 16.).color(k.c.icon_muted))
                    .child(
                        text(tn(s.selection.len(), "{0} layer", "{0} layers"))
                            .font(selection_title())
                            .color(k.c.text_base)
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(options),
            )
            .children((!wet).then(|| {
                detail(if s.selection.len() > 3 {
                    tf("{0}…", &[&names])
                } else {
                    names
                })
            }));
    };
    let parent = shown
        .parent(id)
        .and_then(|id| shown.node(id))
        .map(|n| &n.name)
        .or_else(|| {
            s.full()
                .pages
                .iter()
                .find(|p| p.id == s.page_id)
                .map(|p| &p.name)
        });
    let kind = match first.kind {
        _ if first.component => "Component",
        _ if shown.is_instance(id) => "Instance",
        Kind::Frame if first.layout.direction == Direction::Grid => "Grid",
        Kind::Frame if first.layout.direction == Direction::Row => "Row",
        Kind::Frame if first.layout.direction == Direction::Column => "Column",
        Kind::Frame => "Frame",
        Kind::Group if first.is_boolean() => "Boolean group",
        Kind::Group => "Layer group",
        Kind::Rectangle if matches!(first.fill, Some(ink_model::Fill::Image { .. })) => "Image",
        Kind::Rectangle => "Rectangle",
        Kind::Ellipse => "Ellipse",
        Kind::Text => "Text",
        Kind::Path => "Path",
        Kind::Instance => "Instance",
    };
    let caption = parent.map_or_else(
        || t(kind).to_owned(),
        |name| tf("{0} in {1}", &[t(kind), name]),
    );
    head.child(
        title
            .child(icon(glyph(shown, first), 16.).color(k.c.icon_muted))
            .child(name_field(s))
            .child(options),
    )
    .children((!wet).then(|| detail(caption)))
    .children(recent_edit(s, id))
}

fn recent_edit(s: &Ink, id: &str) -> Option<El> {
    let k = &*kit();
    let recent = s.changes.iter().rev().find(|change| {
        change.author != HUMAN
            && change.page_id == s.page_id
            && change.affected.iter().any(|affected| affected == id)
    });
    let entry = s.history.iter().rev().find(|entry| {
        !entry.undone
            && entry.author != HUMAN
            && (entry.target.as_deref() == Some(id)
                || recent.is_some_and(|change| change.revision == entry.revision))
    })?;
    let revision = entry.revision;
    let who = crate::chrome::name(s, &entry.author);
    let caption = if entry.fill_change.is_some() && entry.target.as_deref() == Some(id) {
        tf("{0} changed the fill", &[who])
    } else if entry.label.is_empty()
        || entry
            .label
            .split_once('(')
            .is_some_and(|(call, _)| !call.contains(' '))
    {
        tf("{0} edited this layer", &[who])
    } else {
        format!("{who}: {}", t(&entry.label))
    };
    let button = k.interactive(
        row()
            .key("inspect-edit")
            .mt(space::FIELD)
            .h(space::BAR)
            .px(8.)
            .gap(8.)
            .items_center()
            .radius(k.radius.sm)
            .fill(ink().row)
            .role("button")
            .label(format!("{}: {caption}", t("History")))
            .help(tf("{0}, revision {1}", &[&caption, &revision.to_string()]))
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink, tx: &mut Tx| crate::extensions::show_edit(s, tx, revision))
            .child(crate::theme::stripe(s.colors.pair(&entry.author)))
            .child(
                text(caption)
                    .font(k.ty.ui_medium)
                    .color(ink().on_row)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(icon(&icons::CHEVRON_RIGHT, 12.).color(ink().on_row)),
    );
    Some(crate::wet::row(
        format!("inspect-edit/{}/{revision}", s.tab_id),
        ink().row,
        ink().on_row,
        button,
    ))
}

fn variation_progress(s: &Ink) -> Option<El> {
    let id = s.single()?;
    let doc = s.full();
    if doc.nodes.get(id)?.kind != Kind::Frame {
        return None;
    }
    let source = s.committed().ancestry(id).last()?;
    let mut total = 0;
    let mut ready = 0;
    for comment in doc
        .comments
        .iter()
        .filter(|c| !c.resolved && c.variation.as_ref().is_some_and(|v| v.source == source))
    {
        total += 1;
        if variations::is_ready(s, comment) {
            ready += 1;
        }
    }
    if total == 0 {
        return None;
    }
    let label = tf(
        "Review ({0} of {1} ready)",
        &[&ready.to_string(), &total.to_string()],
    );
    Some(
        Button::new(label)
            .variant(ButtonVariant::Ghost)
            .on_press(crate::chrome::show_requests)
            .build(&kit())
            .key("inspector-review-variations")
            .w_full(),
    )
}

/// The compact view: where the selection is, how big, and what fills it.
fn essentials(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    let mut out = vec![crate::appearance::strength(s, layer)];
    if every(s, |n| n.kind) == Some(Kind::Frame) {
        out.push(clip_toggle(s, "Clip content").px(EDGE));
    }
    out.extend(crate::appearance::compact(s, layer));
    if let Some(node) = s.single().and_then(|id| s.shown().node(id))
        && (crate::prototype::links_shown(s)
            || crate::prototype::has_states(s)
            || !node.design.interactions.is_empty())
    {
        out.extend(crate::prototype::section(s, layer, node));
    }
    out
}

fn selection_title() -> rune::TextStyle {
    if ink().wet.is_some() {
        ink().title.lh(16.)
    } else {
        kit().ty.ui_medium
    }
}

fn name_field(s: &Ink) -> El {
    let k = &*kit();
    let input = field(s, "name", "", "Layer name")
        .fill(k.c.bg_base.alpha(0.))
        .grow(1.)
        .min_w(0.);
    let edit = &s.fields["name"];
    if edit.focused {
        return input;
    }
    // An input can’t end in an ellipsis, so a label covers it until it has focus.
    input.child(
        row()
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .pr(6.)
            .items_center()
            .fill(k.c.bg_base)
            .a11y_hidden()
            .child(
                text(edit.text.as_str())
                    .font(selection_title())
                    .color(k.c.text_base)
                    .truncate(),
            ),
    )
}

fn sections(s: &Ink, first: &Node, layer: &mut Vec<El>) -> Vec<El> {
    let wet = ink().wet.is_some();
    let mut out = Vec::new();
    if !wet {
        out.extend(crate::design::sections(s, layer));
        out.extend(auto_layout(s, layer));
    }
    if s.editing.is_some() {
        out.push(path::section(s));
    } else {
        out.extend(shapes::sections(s, first, layer));
        out.extend(shapes::combine(s, first));
    }
    if wet {
        out.extend(auto_layout(s, layer));
    }
    if every(s, |n| n.kind) == Some(Kind::Text) {
        out.push(typography::section(s, layer));
        out.push(typography::details(s));
    }
    if s.editing.is_none() {
        out.extend(shapes::text_path_section(s));
    }
    out.push(crate::appearance::strength(s, layer));
    out.extend(crate::appearance::sections(s, layer));
    out.push(crate::design::selection_colors::section(s));
    if wet {
        out.extend(crate::design::sections(s, layer));
    }
    out.extend(crate::design::other_sections(s, layer));
    if s.editing.is_none() {
        out.extend(crate::prototype::section(s, layer, first));
    }
    if s.single().is_some() {
        out.extend(crate::scripts::section(s));
    }
    out
}

fn align_controls(s: &Ink) -> El {
    action_choices(
        s,
        "align",
        &[
            (&icons::ALIGN_LEFT, "align-left"),
            (&icons::ALIGN_CENTER_X, "align-center-x"),
            (&icons::ALIGN_RIGHT, "align-right"),
            (&icons::ALIGN_TOP, "align-top"),
            (&icons::ALIGN_CENTER_Y, "align-center-y"),
            (&icons::ALIGN_BOTTOM, "align-bottom"),
        ],
    )
}

fn clip_toggle(s: &Ink, label: &'static str) -> El {
    let clip = every(s, |n| n.clip).unwrap_or(false);
    row().h(24.).items_center().child(
        rune_kit::Checkbox::new(clip)
            .label(t(label))
            .on_toggle(move |s: &mut Ink| {
                set_all(s, "Change clipping", "clip", json!(!clip));
            })
            .build(&kit()),
    )
}

static ALIGNMENTS: [(&str, &str); 5] = [
    ("start", "Start"),
    ("center", "Center"),
    ("end", "End"),
    ("space_between", "Between"),
    ("space_around", "Around"),
];

fn align_name(align: Align) -> &'static str {
    match align {
        Align::Start => "start",
        Align::Center => "center",
        Align::End => "end",
        Align::SpaceBetween => "space_between",
        Align::SpaceAround => "space_around",
    }
}

/// How frames and groups place what is in them, and how the selection sits in a row or column.
fn auto_layout(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let kind = every(s, |n| n.kind);
    let holds = matches!(kind, Some(Kind::Frame | Kind::Group))
        && every(s, Node::is_boolean) == Some(false);
    if !holds {
        return None;
    }
    let (mut trailing, mut body) = directions(s, layer);
    let (actions, rest) = crate::canvas_tools::flow(s);
    trailing.extend(actions);
    body.extend(rest);
    if kind == Some(Kind::Frame) {
        body.push(clip_toggle(s, "Clip content"));
    }
    Some(crate::widgets::block(
        "Auto layout",
        "Layout",
        false,
        trailing,
        body,
    ))
}

fn directions(s: &Ink, layer: &mut Vec<El>) -> (Vec<El>, Vec<El>) {
    let direction = every(s, |n| n.layout.direction);
    let current = direction.map(|d| match d {
        Direction::Free => 0,
        Direction::Row => 1,
        Direction::Column => 2,
        Direction::Grid => 3,
    });
    let set = |s: &mut Ink, change_layout: &dyn Fn(&mut ink_model::Layout)| {
        change(s, "Change layout", |node| {
            let mut layout = node.layout.clone();
            change_layout(&mut layout);
            Some(patch([("layout", json!(layout))]))
        });
    };
    let trailing = vec![
        choices(
            "direction",
            &[
                (&icons::LAYOUT_NONE, "Free"),
                (&icons::LAYOUT_ROW, "Row"),
                (&icons::LAYOUT_COLUMN, "Column"),
                (&icons::LAYOUT_GRID, "Grid"),
            ],
            current,
            move |s, index| {
                let direction = [
                    Direction::Free,
                    Direction::Row,
                    Direction::Column,
                    Direction::Grid,
                ][index];
                set(s, &|layout| {
                    layout.direction = direction;
                    if direction != Direction::Grid {
                        layout.tracks = None;
                    } else if layout.min_column.is_none() && layout.tracks.is_none() {
                        layout.columns = layout.columns.or(Some(2));
                    }
                });
            },
        )
        .w(104.)
        .h(space::SMALL),
    ];
    let mut body = Vec::new();
    if direction.is_some_and(|d| d != Direction::Free) {
        body.push(spacing::diagram(s));
        let wide = crate::extensions::right_width(s) >= 272.;
        let pair = if wide {
            crate::widgets::pair
        } else {
            word_pair
        };
        body.push(pair(
            linked_field(s, layer, "gap", "layout.gap", "Gap", "Space between layers"),
            linked_field(
                s,
                layer,
                "padding",
                "layout.padding",
                "Pad",
                "Padding: all, vertical and horizontal, or each side",
            ),
        ));
        let grid = direction == Some(Direction::Grid);
        let wraps = every(s, |n| n.layout.wrap);
        if grid {
            if direction == Some(Direction::Grid) {
                let mode = every(s, |node| {
                    if node.layout.tracks.is_some() {
                        "custom"
                    } else if node.layout.min_column.is_some() {
                        "auto"
                    } else {
                        "equal"
                    }
                });
                body.push(select(
                    s,
                    layer,
                    "grid-columns",
                    "Columns",
                    &[
                        ("equal", "Equal"),
                        ("auto", "Auto-fit"),
                        ("custom", "Custom"),
                    ],
                    mode,
                    move |s, value, _| {
                        set(s, &|layout| {
                            let count = layout
                                .tracks
                                .as_ref()
                                .map(|t| t.len() as u16)
                                .or(layout.columns)
                                .unwrap_or(1);
                            match value {
                                "custom" => {
                                    layout.tracks.get_or_insert_with(|| {
                                        vec![ColumnTrack::Fr(1.); count.into()]
                                    });
                                    layout.columns = None;
                                    layout.min_column = None;
                                }
                                "auto" => {
                                    if layout.min_column.is_none() {
                                        layout.tracks = None;
                                        layout.columns = None;
                                        layout.min_column = Some(120.);
                                    }
                                }
                                _ => {
                                    layout.tracks = None;
                                    layout.min_column = None;
                                    layout.columns = Some(count);
                                }
                            }
                        });
                    },
                ));
                match mode {
                    Some("custom") => body.push(field(
                        s,
                        "tracks",
                        "Widths",
                        "Column widths in order, such as 240px 1fr",
                    )),
                    Some(mode) => body.push(crate::canvas_tools::columns(s, layer, mode == "auto")),
                    None => {}
                }
            }
            body.push(crate::canvas_tools::line_gap(s, layer, "Row gap"));
        }
        let parse = |value: &str| serde_json::from_value::<Align>(json!(value)).unwrap_or_default();
        // Layers are only spread along a row or column, and lines across one that wraps.
        // Elsewhere those values act like the start.
        let spreads = [!grid, !grid && wraps == Some(true)];
        let options = spreads.map(|spreads| &ALIGNMENTS[..if spreads { 5 } else { 3 }]);
        let shown = |align: Align, spreads: bool| match align {
            Align::SpaceBetween | Align::SpaceAround if !spreads => "start",
            align => align_name(align),
        };
        let justify = every(s, |n| shown(n.layout.justify, spreads[0]));
        let align = every(s, |n| shown(n.layout.align, spreads[1]));
        let [along, across] = if grid { ["X", "Y"] } else { ["Main", "Cross"] };
        body.push(pair(
            select(
                s,
                layer,
                "justify",
                along,
                options[0],
                justify,
                move |s, value, _| {
                    set(s, &|layout| layout.justify = parse(value));
                },
            ),
            select(
                s,
                layer,
                "cross",
                across,
                options[1],
                align,
                move |s, value, _| {
                    set(s, &|layout| layout.align = parse(value));
                },
            ),
        ));
        if !grid {
            let on = wraps.unwrap_or(false);
            body.push(crate::canvas_tools::toggle(
                t("Wrap to new lines"),
                on,
                move |s| set(s, &|layout| layout.wrap = !on),
            ));
            if on {
                body.push(crate::canvas_tools::line_gap(s, layer, "Line gap"));
            }
        }
    }
    (trailing, body)
}
