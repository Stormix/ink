//! Sticky notes: colored frames with a text, which can be handed to a connected harness.

use crate::widgets::Button;
use ink_model::{Command, Direction, Fill, Kind, Layout, Node, Note, NoteStatus, Rect, Sizing};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize};
use serde_json::json;

use super::shape_patch;
use crate::{
    canvas, edit,
    settings::{self, t},
    state::{Ink, is_virtual, new_id, patch},
    theme::{ink, kit},
    widgets::{is_tight, section, select_names},
};

/// Document colors for notes, light enough for the dark text on them.
const COLORS: [(&str, &str); 6] = [
    ("Yellow", "#FFE58A"),
    ("Orange", "#FFCB9A"),
    ("Pink", "#FFC2D4"),
    ("Purple", "#DCCBFF"),
    ("Blue", "#BFDFFF"),
    ("Green", "#C5EBC3"),
];
const SIZE: (f32, f32) = (220., 180.);
const TEXT: &str = "#2B2A26";

pub fn is_note(node: &Node) -> bool {
    node.shape.note.is_some()
}

pub fn ready(s: &Ink) -> Result<(), &'static str> {
    settings::ready::selection(s)?;
    let shown = s.shown();
    if s.selection
        .iter()
        .any(|id| !is_virtual(id) && shown.node(id).is_some_and(is_note))
    {
        Ok(())
    } else {
        Err("Select a sticky note first")
    }
}

/// Puts a note on the page itself, so it stays out of the frames it talks about.
pub fn create(s: &mut Ink, area: Rect, clicked: bool, tx: &mut Tx) {
    let wet = ink().wet.is_some();
    let (width, height) = if wet && clicked {
        (168., 60.)
    } else if clicked {
        SIZE
    } else {
        (area.width.max(80.), area.height.max(60.))
    };
    let mut note = Node {
        id: new_id("note"),
        name: "Note".into(),
        page_id: s.page_id.clone(),
        kind: Kind::Frame,
        x: area.x,
        y: area.y,
        width,
        height,
        radius: if wet { 0. } else { 4. },
        clip: true,
        fill: edit::solid(COLORS[s.ext.shapes.note_color % COLORS.len()].1),
        layout: Layout {
            direction: Direction::Column,
            padding: [16.; 4],
            ..Layout::default()
        },
        ..Node::default()
    };
    if wet {
        note.height_mode = Sizing::Fit;
        note.flow.min_height = Some(height);
    }
    note.shape.note = Some(Note::default());
    let label = label_node();
    let (id, inside) = (note.id.clone(), label.id.clone());
    let commands = vec![
        Command::Create {
            node: note,
            parent: None,
            index: None,
        },
        Command::Create {
            node: label,
            parent: Some(id),
            index: None,
        },
    ];
    if s.apply("Add note", commands) {
        canvas::write(s, &inside, tx);
    }
}

fn label_node() -> Node {
    Node {
        name: "Message".into(),
        fill: edit::solid(TEXT),
        width_mode: Sizing::Fill,
        ..edit::text_node()
    }
}

/// Types into a note. One that was left empty gets its text back.
pub fn write(s: &mut Ink, tx: &mut Tx) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    let shown = s.shown();
    let message = shown.node(&id).and_then(|note| {
        let mut children = note.children.iter();
        children
            .find(|id| shown.node(id).is_some_and(|n| n.kind == Kind::Text))
            .cloned()
    });
    let message = message.or_else(|| {
        let node = label_node();
        let child = node.id.clone();
        let commands = vec![Command::Create {
            node,
            parent: Some(id),
            index: None,
        }];
        s.apply("Write note", commands).then_some(child)
    });
    if let Some(message) = message {
        canvas::write(s, &message, tx);
    }
}

fn update(s: &mut Ink, label: &str, note: impl Fn(&Note) -> Note) {
    super::change(s, label, |node| {
        let mut shape = node.shape.clone();
        shape.note = Some(note(shape.note.as_ref()?));
        Some(shape_patch(node, &shape))
    });
}

/// Hands the selected notes to a harness: the one named, or the one each is already meant for.
pub fn send(s: &mut Ink, to: Option<String>) {
    s.finish_drafts();
    let shown = s.shown();
    let blank = s
        .selection
        .iter()
        .filter_map(|id| shown.node(id))
        .filter(|node| is_note(node))
        .any(|node| {
            !node.children.iter().any(|id| {
                shown
                    .node(id)
                    .is_some_and(|child| !child.text.trim().is_empty())
            })
        });
    if blank {
        s.say(
            t("This note is empty"),
            t("Write what the agent should do first"),
        );
        return;
    }
    update(s, "Send note", |note| Note {
        status: NoteStatus::Sent,
        to: to.clone().unwrap_or_else(|| note.to.clone()),
    });
    if !canvas::others(s).any(|other| !other.human) {
        s.say(
            t("Note is waiting"),
            t("An agent will see it once it connects to this design"),
        );
    }
}

pub fn set_status(s: &mut Ink, status: NoteStatus) {
    let label = match status {
        NoteStatus::Open => "Take note back",
        NoteStatus::Sent => "Send note",
        NoteStatus::Done => "Finish note",
    };
    update(s, label, |note| Note {
        status,
        ..note.clone()
    });
}

fn set_color(s: &mut Ink, index: usize) {
    s.ext.shapes.note_color = index;
    super::change(s, "Change note colour", |node| {
        let color = COLORS[index].1.into();
        is_note(node).then(|| patch([("fill", json!(Fill::Solid { color }))]))
    });
}

pub fn inspector(s: &Ink, first: &Node, layer: &mut Vec<El>) -> Option<El> {
    let note = first.shape.note.as_ref()?;
    let k = &*kit();
    let current = match &first.fill {
        Some(Fill::Solid { color }) => COLORS.iter().position(|(_, hex)| hex == color),
        _ => None,
    };
    let all = |same: &dyn Fn(&Node, &Note) -> bool| {
        let mut nodes = s.selection.iter().filter_map(|id| s.shown().node(id));
        nodes.all(|node| {
            node.shape
                .note
                .as_ref()
                .is_some_and(|other| same(node, other))
        })
    };
    let current = current.filter(|_| all(&|node, _| node.fill == first.fill));
    let mut swatches = row().gap(6.).h(28.).items_center();
    for (index, (name, hex)) in COLORS.into_iter().enumerate() {
        let ring = if current == Some(index) {
            k.c.border_focus
        } else {
            k.c.border_strong
        };
        swatches = swatches.child(
            el().key(format!("note-color/{index}"))
                .size(20., 20.)
                .fill(rune::color::hex(hex).unwrap_or(k.c.white))
                .border(if current == Some(index) { 2. } else { 1. }, ring)
                .hover_border(k.c.border_focus)
                .role("button")
                .label(t(name))
                .help(t(name))
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink| set_color(s, index)),
        );
    }

    let agents: Vec<(&str, &str)> = canvas::others(s)
        .filter(|other| !other.human)
        .map(|other| (other.session.as_str(), other.name.as_str()))
        .collect();
    let mut options = vec![("", t("Any agent"))];
    options.extend(&agents);
    // Someone who left is still named, or the note would look unaddressed.
    if !note.to.is_empty() && !agents.iter().any(|(id, _)| *id == note.to) {
        let name = s
            .names
            .get(&note.to)
            .map_or(note.to.as_str(), String::as_str);
        options.push((note.to.as_str(), name));
    }
    let to = select_names(
        s,
        layer,
        "note-to",
        "To",
        &options,
        all(&|_, other| other.to == note.to).then_some(note.to.as_str()),
        |s, to, _| {
            let to = to.to_owned();
            update(s, "Address note", move |note| Note {
                to: to.clone(),
                ..note.clone()
            });
        },
    );

    let state = match note.status {
        _ if !all(&|_, other| other.status == note.status) => "Mixed",
        NoteStatus::Open => "Only on the canvas",
        NoteStatus::Sent => "Waiting for an agent",
        NoteStatus::Done => "Done",
    };
    use ButtonVariant::{Contrast, Ghost, Neutral};
    let main = match note.status {
        NoteStatus::Open => button("note-send", "Send to agent", Contrast, |s, _| {
            send(s, None);
        }),
        NoteStatus::Sent => button("note-done", "Mark done", Neutral, |s, _| {
            set_status(s, NoteStatus::Done);
        }),
        NoteStatus::Done => button("note-again", "Send again", Neutral, |s, _| {
            send(s, None);
        }),
    };
    let mut others = vec![];
    if note.status == NoteStatus::Sent {
        others.push(button("note-back", "Take back", Ghost, |s, _| {
            set_status(s, NoteStatus::Open);
        }));
    }
    if s.selection.len() == 1 {
        others.push(button("note-write", "Write", Ghost, write));
    }
    let actions = if others.len() > 1 && (is_tight() || ink().wet.is_some()) {
        let others = others.into_iter().map(|other| other.grow(1.).min_w(0.));
        col()
            .gap(8.)
            .child(main.w_full())
            .child(row().gap(8.).children(others))
    } else {
        row().gap(8.).child(main).children(others)
    };
    let mut body = vec![];
    let state = text(t(state)).font(k.ty.small).color(k.c.text_muted);
    if ink().wet.is_some() {
        if s.selection.len() == 1 {
            let message = first
                .children
                .iter()
                .filter_map(|id| s.shown().node(id))
                .find(|child| child.kind == Kind::Text)
                .map(|child| child.text.as_str())
                .unwrap_or_default();
            let label = if message.is_empty() {
                t("Write a note")
            } else {
                message
            };
            let preview = el()
                .key("note-message")
                .w_full()
                .h(64.)
                .padding(10.)
                .fill(ink().field)
                .clip_rounded(0.)
                .role("button")
                .label(t("Edit note"))
                .keyboard_focus_only()
                .on_press(write)
                .child(
                    text(label)
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .wrap_anywhere()
                        .max_lines(2),
                );
            body.push(k.focus_ring(preview, 1., 2.));
        }
        body.push(swatches);
        body.push(to);
        body.push(row().child(state.padding(4.).fill(k.c.layer_01)));
    } else {
        body.extend([swatches, to, state]);
    }
    body.push(actions);
    Some(section("Sticky note", vec![], body))
}

fn button(
    key: &'static str,
    label: &str,
    variant: ButtonVariant,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    Button::new(t(label))
        .variant(variant)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(&kit())
        .key(key)
}
