//! The icon picker and what the inspector says about an icon.

use std::borrow::Cow;

use ink_model::{Kind, Node};
use ink_paths::icons::{Icon, LIBRARIES, search};
use rune::{
    El, Key, LineCap, ScrollSpec, Shape, TextEdit, Tx, col, el, icon, row, text, text_input,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog};
use serde_json::json;

use crate::{
    edit,
    settings::{SEARCH, t, tn},
    state::{Ink, new_id, patch},
    theme::{ink, kit},
    widgets::{CONTROL, section},
};

const INPUT: &str = "icons/query";
const TILE: f32 = 52.;
const WIDTH: f32 = 624.;
const SIZE: f32 = 24.;
const COLOR: &str = "#191918";

#[derive(Default)]
pub struct Picker {
    open: Option<Purpose>,
    query: TextEdit,
    /// Index into `LIBRARIES`, or every library.
    library: Option<usize>,
    found: Vec<&'static Icon>,
    /// Shows the licences instead of the icons.
    licenses: bool,
}

#[derive(Clone, PartialEq)]
enum Purpose {
    Insert,
    /// Draws another icon in a layer that keeps its place, size and colors.
    Replace(String),
}

pub fn open_icons(s: &mut Ink, tx: &mut Tx) {
    open(s, Purpose::Insert, tx);
}

fn open(s: &mut Ink, purpose: Purpose, tx: &mut Tx) {
    s.finish_drafts();
    s.open = None;
    let picker = &mut s.ext.shapes.icons;
    picker.open = Some(purpose);
    picker.licenses = false;
    refresh(s);
    // Windows delivers the shortcut's text after its key event.
    tx.after_presented(|s: &mut Ink, _, tx| {
        if s.ext.shapes.icons.open.is_some() {
            tx.focus(INPUT, true);
        }
    });
}

fn refresh(s: &mut Ink) {
    let picker = &mut s.ext.shapes.icons;
    let library = picker.library.map(|index| LIBRARIES[index].id);
    picker.found = search(&picker.query.text, library, usize::MAX);
}

fn close(s: &mut Ink) {
    s.ext.shapes.icons.open = None;
}

fn choose(s: &mut Ink, icon: &'static Icon, tx: &mut Tx) {
    let Some(purpose) = s.ext.shapes.icons.open.take() else {
        return;
    };
    tx.blur();
    let node = match icon.node(new_id("icon"), SIZE, COLOR) {
        Ok(node) => node,
        Err(reason) => return s.fail(t("That icon couldn’t be read"), reason),
    };
    match purpose {
        Purpose::Insert => {
            // The middle of what the panels leave visible.
            let [left, top, right, bottom] = s.insets();
            let [w, h] = s.view.size;
            let middle = s
                .view
                .to_world([(left + w - right) / 2., (top + h - bottom) / 2.]);
            let node = Node {
                x: (middle.x - SIZE / 2.).round(),
                y: (middle.y - SIZE / 2.).round(),
                ..node
            };
            edit::create(s, node, vec![]);
        }
        Purpose::Replace(id) => replace(s, &id, node),
    }
}

/// Swaps the drawing. A change between line and solid icons moves the color with it.
fn replace(s: &mut Ink, id: &str, new: Node) {
    let shown = s.committed();
    let (Some(old), Some(size)) = (shown.node(id), shown.local(id)) else {
        return;
    };
    let mut fields = patch([
        ("path", json!(new.path)),
        ("view_box", json!(new.view_box)),
        ("even_odd", json!(new.even_odd)),
        ("shape", json!({ "icon": new.shape.icon })),
    ]);
    let title = |node: &Node| {
        let icon = node.shape.icon.as_ref()?;
        Some(ink_paths::icons::find(&icon.library, &icon.name)?.title())
    };
    // A name the user chose stays.
    if title(old).is_some_and(|title| title == old.name) {
        fields.insert("name".into(), json!(new.name));
    }
    let color = match (&old.stroke, &old.fill) {
        (Some(stroke), _) => Some(stroke.color.clone()),
        (None, Some(ink_model::Fill::Solid { color })) => Some(color.clone()),
        _ => None,
    };
    if old.stroke.is_some() != new.stroke.is_some() {
        let mut stroke = new.stroke.clone();
        let mut fill = new.fill.clone();
        if let Some(color) = color {
            if let Some(stroke) = &mut stroke {
                stroke.color = color.clone();
                stroke.width *= size.width.min(size.height) / SIZE;
            }
            if let Some(ink_model::Fill::Solid { color: fill }) = &mut fill {
                *fill = color;
            }
        }
        fields.insert("stroke".into(), json!(stroke));
        fields.insert("fill".into(), json!(fill));
        fields.insert(
            "appearance".into(),
            json!({ "stroke": new.appearance.stroke }),
        );
    }
    let commands = s.set(id, fields);
    s.apply("Change icon", commands);
}

fn drawing(icon: &Icon, size: f32) -> El {
    let color = kit().c.text_base;
    let view = icon.library.view;
    let Ok(data) = icon.svg() else {
        return el().size(size, size);
    };
    let shape = match icon.library.stroke {
        Some(width) => Shape::new().stroke_svg(&data, width, LineCap::Round, color),
        None => Shape::new().fill_svg(&data, color),
    };
    el().size(size, size).shape(shape.view_box(view, view))
}

pub fn icons_open(s: &Ink) -> bool {
    s.ext.shapes.icons.open.is_some()
}

pub fn dialogs(s: &Ink, layer: &mut Vec<El>) {
    let picker = &s.ext.shapes.icons;
    let Some(purpose) = &picker.open else { return };
    let k = &*kit();
    let title = match purpose {
        Purpose::Insert => t("Insert icon"),
        Purpose::Replace(_) => t("Change icon"),
    };
    let height = (s.view.size[1] - 270.).clamp(128., 340.);
    let body = if picker.licenses {
        licenses(height + 86.)
    } else {
        col()
            .h(height + 86.)
            .gap(10.)
            .child(query(s))
            .child(libraries(picker.library))
            .child(grid(picker, height))
    };
    let licenses = picker.licenses;
    let toggle = Button::new(t(if licenses {
        "Back to icons"
    } else {
        "Licences"
    }))
    .variant(ButtonVariant::Ghost)
    .control_size(ControlSize::Regular)
    .on_press(move |s: &mut Ink| s.ext.shapes.icons.licenses = !licenses)
    .build(k);
    let count = tn(picker.found.len(), "{0} icon", "{0} icons");
    Dialog::new("icons", title)
        .open(true)
        .fit()
        .body_padded(true)
        .width(WIDTH + 32.)
        .child(body)
        .on_close(close)
        .footer(
            row()
                .w_full()
                .items_center()
                .child(text(count).font(k.ty.small).color(k.c.text_muted).grow(1.))
                .child(toggle),
        )
        .build(k, layer);
}

fn query(s: &Ink) -> El {
    let k = &*kit();
    row()
        .h(34.)
        .px(10.)
        .gap(8.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .focus_within_ring(1., 0., k.c.border_focus)
        .child(icon(&SEARCH, 14.).color(k.c.icon_muted))
        .child(
            text_input(&s.ext.shapes.icons.query, k.ty.ui)
                .key(INPUT)
                .single_line()
                .grow(1.)
                .min_w(0.)
                .color(k.c.text_base)
                .placeholder(t("Search by name or meaning"), k.c.text_faint)
                .caret(k.c.text_base, ink().selection.alpha(0.4))
                .no_focus_ring()
                .label(t("Search icons"))
                .on_edit(|s: &mut Ink| &mut s.ext.shapes.icons.query)
                .on_input_change(|s: &mut Ink, _| refresh(s))
                .on_input_key(|s: &mut Ink, e, tx| match e.key {
                    Key::Enter => {
                        if let Some(first) = s.ext.shapes.icons.found.first().copied() {
                            choose(s, first, tx);
                        }
                        true
                    }
                    Key::Escape => {
                        close(s);
                        tx.blur();
                        true
                    }
                    _ => false,
                }),
        )
}

fn libraries(current: Option<usize>) -> El {
    let k = &*kit();
    let names = [None]
        .into_iter()
        .chain((0..LIBRARIES.len()).map(Some))
        .map(|library| {
            let name = library.map_or(t("All"), |index: usize| LIBRARIES[index].name);
            let on = library == current;
            let tab = row()
                .key(format!("icon-library/{name}"))
                .h(32.)
                .px(10.)
                .center()
                .radius(k.radius.sm)
                .role("button")
                .label(name)
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink| {
                    s.ext.shapes.icons.library = library;
                    refresh(s);
                })
                .child(text(name).font(k.ty.small_medium).color(if on {
                    ink().on_row
                } else {
                    k.c.text_muted
                }));
            if on {
                tab.fill(ink().row)
            } else {
                k.interactive(tab)
            }
        });
    row().gap(4.).children(names)
}

fn grid(picker: &Picker, height: f32) -> El {
    let k = &*kit();
    if picker.found.is_empty() {
        return col().h(height).center().child(
            text(t("No icon matches"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    let tiles = col().key("icon-tiles").w_full().virtual_grid(
        picker.found.len(),
        (TILE, TILE),
        tile_key,
        tile,
    );
    k.scroll_bar(
        col()
            .key("icon-scroll")
            .w(WIDTH)
            .h(height)
            .scroll(ScrollSpec::default())
            .child(tiles),
    )
}

fn tile_key(s: &Ink, index: usize) -> Cow<'_, str> {
    let icon = s.ext.shapes.icons.found.get(index);
    icon.map_or_else(
        || format!("icon/{index}").into(),
        |icon| format!("icon/{}/{}", icon.library.id, icon.name).into(),
    )
}

fn tile(s: &Ink, index: usize) -> El {
    let Some(icon) = s.ext.shapes.icons.found.get(index).copied() else {
        return el().size(TILE, TILE);
    };
    let k = &*kit();
    let label = format!("{}, {}", icon.title(), icon.library.name);
    k.interactive(
        row()
            .size(TILE, TILE)
            .center()
            .radius(k.radius.md)
            .role("button")
            .label(label.clone())
            .help(label),
    )
    .keyboard_focus_only()
    .on_press(move |s: &mut Ink, tx: &mut Tx| choose(s, icon, tx))
    .child(drawing(icon, 22.))
}

fn licenses(height: f32) -> El {
    let k = &*kit();
    let notices = LIBRARIES.iter().map(|library| {
        col()
            .gap(6.)
            .pb(18.)
            .child(
                text(format!(
                    "{}, {}, {}",
                    library.name, library.license, library.url
                ))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .selectable(true),
            )
            .child(
                text(library.notice)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .selectable(true)
                    .wrap(),
            )
    });
    k.scroll_bar(
        col()
            .key("icon-licenses")
            .w(WIDTH)
            .h(height)
            .scroll(ScrollSpec::default())
            .children(notices),
    )
}

/// Where an icon came from, and a way to pick another.
pub fn inspector(node: &Node) -> Option<El> {
    let source = node.shape.icon.as_ref()?;
    let k = &*kit();
    let library = LIBRARIES
        .iter()
        .find(|library| library.id == source.library)
        .map_or(source.library.as_str(), |library| library.name);
    let mut body = vec![
        text(format!("{library}, {}, {}", source.name, source.license))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .selectable(true)
            .truncate(),
    ];
    if node.kind == Kind::Path {
        let id = node.id.clone();
        body.push(
            Button::new(t("Change icon"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    open(s, Purpose::Replace(id.clone()), tx);
                })
                .build(k)
                .key("change-icon")
                .h(CONTROL),
        );
    }
    Some(section("Icon", vec![], body))
}
