//! Undo and redo check the whole result, whatever they skip because an edit was small.

use crate::board::batch;
use ink_engine::Engine;
use ink_model::{Command, DEFAULT_PAGE, Document, Kind, Node, Patch};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

fn update(id: &str, patch: Value) -> Command {
    let patch: Patch = serde_json::from_value(patch).unwrap();
    Command::Update {
        id: id.into(),
        patch,
    }
}

fn move_to(id: &str, parent: Option<&str>) -> Command {
    Command::Reparent {
        id: id.into(),
        parent: parent.map(str::to_owned),
        index: None,
    }
}

/// `outer` holds `inner`, and `shapes` is a boolean group with one box in it.
fn document() -> Document {
    let mut document = Document {
        id: "undo".into(),
        roots: ["outer", "shapes", "words"].map(String::from).into(),
        ..Document::default()
    };
    let layers: [(&str, Kind, &[&str]); 5] = [
        ("outer", Kind::Frame, &["inner"]),
        ("inner", Kind::Frame, &[]),
        ("shapes", Kind::Group, &["box"]),
        ("box", Kind::Rectangle, &[]),
        ("words", Kind::Text, &[]),
    ];
    for (id, kind, children) in layers {
        let node = Node {
            id: id.into(),
            name: id.into(),
            kind,
            children: children.iter().map(|id| (*id).into()).collect(),
            ..Node::default()
        };
        document.nodes.insert(id.into(), node);
    }
    let combined = json!({ "shape": { "boolean": "union" } });
    let shapes = document.nodes["shapes"].patched(combined.as_object().unwrap());
    document.nodes.insert("shapes".into(), shapes.unwrap());
    document.validate().unwrap();
    document
}

fn apply(engine: &mut Engine, request: &str, command: Command) {
    let edit = batch(request.into(), engine.document().revision, vec![command]);
    engine.apply_on(DEFAULT_PAGE, edit).unwrap();
}

/// The same design, whichever commit it came from.
fn at(document: &Document, revision: u64) -> Document {
    Document {
        revision,
        ..document.clone()
    }
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Small {
    Font,
    Words,
    Opacity,
    Place,
    Move,
}

impl Small {
    fn command(self, value: u8) -> Command {
        match self {
            Self::Font => update("words", json!({ "font_family": format!("Font {value}") })),
            Self::Words => update("words", json!({ "text": "a".repeat(value.into()) })),
            Self::Opacity => update("box", json!({ "opacity": f32::from(value) / 255. })),
            Self::Place => update("inner", json!({ "x": f32::from(value) + 1. })),
            Self::Move => move_to(
                "words",
                Some(if value % 2 == 0 { "outer" } else { "inner" }),
            ),
        }
    }
}

#[tear_pbt::test]
fn undo_and_redo_restore_the_exact_design(edit: Small, value: u8) {
    let start = document();
    let mut engine = Engine::new(start.clone()).unwrap();
    apply(&mut engine, "edit", edit.command(value));
    let edited = engine.document().clone();
    // Nothing is left to undo when the edit repeated what was there.
    if edited.revision != start.revision {
        engine.undo("editor", "undo", None, false).unwrap();
        prop_assert_eq!(engine.document(), &at(&start, 2));
        engine.redo("editor", "redo", None, false).unwrap();
        prop_assert_eq!(engine.document(), &at(&edited, 3));
        prop_assert_eq!(engine.document().validate(), Ok(()));
    }
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Later {
    /// An instance of the component that the first edit made.
    Instance,
    /// The old parent, moved into the layer that the first edit took out of it.
    Cycle,
    /// Text in a group that the first edit stopped combining.
    Text,
}

/// Later work can make an undo impossible. It is refused with the reason and changes nothing.
#[tear_pbt::test]
fn an_impossible_undo_changes_nothing(later: Later, value: u8) {
    let mut engine = Engine::new(document()).unwrap();
    let (first, second, conflict) = match later {
        Later::Instance => (
            Command::MakeComponent { id: "inner".into() },
            Command::Instantiate {
                master: "inner".into(),
                id: "copy".into(),
                parent: None,
                x: f32::from(value),
                y: 0.,
            },
            Some(("copy", "master")),
        ),
        Later::Cycle => (
            move_to("inner", None),
            move_to("outer", Some("inner")),
            Some(("inner", "parent")),
        ),
        Later::Text => (
            update("shapes", json!({ "shape": { "boolean": null } })),
            move_to("words", Some("shapes")),
            None,
        ),
    };
    apply(&mut engine, "first", first);
    apply(&mut engine, "second", second);
    let before = engine.document().clone();
    let failure = engine.undo("editor", "undo", Some(1), false).unwrap_err();
    let conflicts: Vec<_> = failure
        .conflicts
        .iter()
        .map(|conflict| (conflict.id.as_str(), conflict.field.as_str()))
        .collect();
    prop_assert_eq!(conflicts, conflict.into_iter().collect::<Vec<_>>());
    prop_assert!(
        failure.message.starts_with("Cannot undo"),
        "{}",
        failure.message
    );
    prop_assert_eq!(engine.document(), &before);

    // Without the later work it goes through.
    engine.undo("editor", "undo-later", Some(2), false).unwrap();
    engine.undo("editor", "undo-first", Some(1), false).unwrap();
    prop_assert_eq!(engine.document(), &at(&document(), 4));
}
