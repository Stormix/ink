use rune::{El, Icon, Key, Tx, col, row, text};
use rune_kit::{Placement, Popover};

use super::{Action, button, icon, icons, kit, t, wet};
use crate::{
    canvas_tools::PolygonTool,
    edit,
    state::{Ink, Open, Tool, new_id},
    tabs_home,
    wet::Pours,
};

static TRIANGLE: Icon = Icon {
    name: "ink-shape-triangle",
    view: 24.,
    body: r#"<path d="M12 3 21 20H3Z" stroke="currentColor" stroke-width="2" fill="none" stroke-linejoin="round"/>"#,
};
static STAR: Icon = Icon {
    name: "ink-shape-star",
    view: 24.,
    body: r#"<path d="M12 2 15 9 22 9 16.5 14 18 21 12 17 6 21 7.5 14 2 9 9 9Z" stroke="currentColor" stroke-width="2" fill="none" stroke-linejoin="round"/>"#,
};
static LINE: Icon = Icon {
    name: "ink-shape-line",
    view: 24.,
    body: r#"<path d="M4 20 20 4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

const SHAPES: [(&str, &Icon, &str); 5] = [
    ("Rectangle", &icons::RECT, "tool-rectangle"),
    ("Ellipse", &icons::ELLIPSE, "tool-ellipse"),
    ("Triangle", &TRIANGLE, "triangle"),
    ("Star", &STAR, "star"),
    ("Line", &LINE, "tool-line"),
];

pub(super) fn has_shape(s: &Ink) -> bool {
    matches!(s.tool, Tool::Rectangle | Tool::Ellipse | Tool::Polygon)
}

pub(super) fn current(s: &Ink) -> usize {
    match (s.tool, s.ext.canvas_tools.polygon) {
        (Tool::Ellipse, _) => 1,
        (Tool::Polygon, PolygonTool::Triangle) => 2,
        (Tool::Polygon, PolygonTool::Star) => 3,
        (Tool::Polygon, PolygonTool::Line) => 4,
        (Tool::Polygon | Tool::Rectangle, _) => 0,
        _ => s.ext.canvas_tools.last_shape,
    }
}

pub(super) fn current_icon(s: &Ink) -> &'static Icon {
    if s.tool == Tool::Polygon && s.ext.canvas_tools.polygon == PolygonTool::Regular {
        super::POLY.1
    } else {
        SHAPES[current(s)].1
    }
}

pub(super) fn menu(s: &Ink, tile: El, id: &'static str, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(id));
    let sheet = id == "tool-frame";
    let show = move |s: &mut Ink, tx: &mut Tx| {
        if sheet {
            tabs_home::reset_sheet_picker(s);
        }
        s.ext.canvas_tools.shape_preview = None;
        if sheet {
            Action::find(id).unwrap().perform(s, tx);
        } else if !has_shape(s) {
            let index = current(s);
            choose(s, index, tx);
        }
        if !sheet {
            s.ext.canvas_tools.shape_morph =
                Some(Box::new(super::Morph::new(current(s), tx.clock())));
        }
        s.open = Some(Open::Select(id));
        if tx.by_keys() {
            if sheet {
                tx.focus("sheet-picker/Phone", true);
            } else {
                tx.focus(format!("tools/family/{}", SHAPES[current(s)].2), true);
            }
        }
    };
    let trigger = tile
        .child(crate::widgets::dot(k.c.icon_faint, 3.).absolute(26., 25.))
        .on_press(show)
        .on_secondary_press(move |s: &mut Ink, _, tx| show(s, tx))
        .on_long_press(move |s: &mut Ink, _, tx| show(s, tx))
        .on_key_preview(move |s: &mut Ink, e, tx| {
            if e.key != Key::Right {
                return false;
            }
            show(s, tx);
            true
        });
    let mut popup = Popover::new(format!("tools/related/{id}"))
        .label(t(if sheet { "Sheet" } else { "Shape" }))
        .trigger(trigger)
        .open(open)
        .focus_return_key(id)
        .placement(Placement::Right)
        .gutter(8.)
        .width(if sheet { 342. } else { 286. })
        .padding(0.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        popup = popup.child(if sheet {
            tabs_home::sheet_picker(s, add_sheet)
        } else {
            shapes(s)
        });
    }
    popup.pour_right(k, layer).wheel_passes_below()
}

fn add_sheet(s: &mut Ink, _: &mut Tx, name: &str, [width, height]: [f32; 2]) {
    let name = t(name);
    let roots = &s.shown().document.roots;
    let x = s.bounds(roots).map_or(0., |r| r.x + r.width + 40.);
    let mut label = name.to_owned();
    let mut number = 1;
    while roots
        .iter()
        .any(|id| s.shown().node(id).is_some_and(|node| node.name == label))
    {
        number += 1;
        label = format!("{name} {number}");
    }
    let node = ink_model::Node {
        id: new_id("frame"),
        name: label,
        x,
        width,
        height,
        kind: ink_model::Kind::Frame,
        clip: true,
        fill: edit::solid("#FFFFFF"),
        ..Default::default()
    };
    s.open = None;
    if let Some(id) = edit::create(s, node, vec![]) {
        crate::canvas::set_tool(s, Tool::Select);
        s.zoom_to(Some(&[id]), 1.);
    }
}

fn choose(s: &mut Ink, index: usize, tx: &mut Tx) {
    s.open = None;
    s.ext.canvas_tools.last_shape = index;
    match index {
        2 | 3 => {
            crate::canvas::set_tool(s, Tool::Polygon);
            s.ext.canvas_tools.polygon = if index == 2 {
                PolygonTool::Triangle
            } else {
                PolygonTool::Star
            };
        }
        _ => Action::find(SHAPES[index].2).unwrap().perform(s, tx),
    }
}

fn shapes(s: &Ink) -> El {
    let k = &*kit();
    let selected = current(s);
    let preview = s.ext.canvas_tools.shape_preview.unwrap_or(selected);
    let mut strip = row().size(188., 34.).gap(2.).focus_group().role("toolbar");
    for (i, (name, glyph, id)) in SHAPES.into_iter().enumerate() {
        let item = button()
            .key(format!("tools/family/{id}"))
            .size(36., 34.)
            .label(t(name))
            .center()
            .a11y_selected(i == selected)
            .child(icon(glyph, 16.).color(if preview == i {
                k.c.text_base
            } else {
                k.c.icon_base
            }))
            .on_hover_change(move |s: &mut Ink, on, _| {
                if on || s.ext.canvas_tools.shape_preview == Some(i) {
                    s.ext.canvas_tools.shape_preview = on.then_some(i);
                }
            })
            .on_focus_change(move |s: &mut Ink, on, tx| {
                if on && tx.by_keys() {
                    s.ext.canvas_tools.shape_preview = Some(i);
                }
            })
            .on_press(move |s: &mut Ink, tx: &mut Tx| choose(s, i, tx));
        strip = strip.child(item);
    }
    let (label, _, id) = SHAPES[preview];
    let mut caption = row()
        .w_full()
        .h(20.)
        .items_center()
        .pl(11.)
        .gap(8.)
        .child(text(t(label)).font(k.ty.ui).color(k.c.text_muted));
    if let Some(action) = Action::find(id) {
        caption = caption.child(
            text(action.caps().join(" "))
                .font(k.ty.mono)
                .color(k.c.text_muted),
        );
    }
    let top = row()
        .h(74.)
        .gap(8.)
        .items_center()
        .child(super::morph::preview(s, preview))
        .child(
            col()
                .gap(5.)
                .child(wet::segments("shape-picker", false, Some(selected), strip))
                .child(caption),
        );
    let mut panel = col().w_full().px(8.).py(8.).gap(6.).child(top);
    if let Some(action) = Action::find("tool-button") {
        let add = button()
            .key("tools/family/tool-button")
            .w_full()
            .h(32.)
            .items_center()
            .px(10.)
            .label(t(action.title))
            .child(text(t(action.title)).font(k.ty.ui).grow(1.))
            .child(
                text(action.caps().join(" "))
                    .font(k.ty.mono)
                    .color(k.c.text_muted),
            )
            .on_press(move |s: &mut Ink, tx: &mut Tx| action.perform(s, tx));
        panel = panel.child(k.interactive(add));
    }
    panel
}
