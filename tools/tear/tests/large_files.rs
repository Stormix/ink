//! Shortcuts that keep large designs fast give the same result as doing all of the work.

#[path = "large_files/board.rs"]
mod board;
#[path = "large_files/saved.rs"]
mod saved;
#[path = "large_files/undo.rs"]
mod undo;

use board::{FRAMES, SECOND, batch, board};
use ink_engine::Engine;
use ink_model::{Command, DEFAULT_PAGE, Document, Kind, Node, Patch, Presence};
use ink_owner::{Owner, Snapshot};
use ink_scene::{Scene, resolve_for_editor};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

#[test]
fn checkpoints_cover_every_page_and_reject_oversized_snapshots() {
    let folder = tempfile::tempdir().unwrap();
    let library = ink_owner::Library::at(folder.path()).unwrap();
    let owner = library.create(board()).unwrap();
    owner.present(Presence {
        session: "designer".into(),
        human: true,
        page_id: SECOND.into(),
        ..Presence::default()
    });
    let entry = owner
        .freeze_checkpoint()
        .unwrap()
        .save("All pages", "")
        .unwrap();
    let restored = library.restore_checkpoint(&entry.id).unwrap();
    let snapshot = restored.snapshot();
    assert_current(&snapshot);
    assert_eq!(snapshot.document.nodes, board().nodes);
    let path = folder
        .path()
        .join("checkpoints")
        .join(format!("{}.snapshot", entry.id));
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(256 * 1024 * 1024 + 1)
        .unwrap();
    assert!(library.restore_checkpoint(&entry.id).is_err());
    assert_eq!(library.checkpoints().unwrap(), vec![entry]);
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Act {
    Font,
    Words,
    Place,
    Hide,
    /// Adds a layer, or deletes the one added before.
    Extra,
    /// Moves a layer into another frame on its page.
    Rehome,
    Reorder,
    RenamePage,
    Component,
    Design,
    Undo,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Edit {
    act: Act,
    #[arbitrary(with = gens::u8_range(0..=2))]
    frame: u8,
    #[arbitrary(with = gens::u8_range(0..=40))]
    value: u8,
}

#[derive(Clone, Debug, Arbitrary)]
struct Session {
    #[arbitrary(with = gens::vec(Edit::arbitrary(), 1..=6))]
    edits: Vec<Edit>,
}

fn update(id: String, patch: Value) -> Command {
    let patch: Patch = serde_json::from_value(patch).unwrap();
    Command::Update { id, patch }
}

impl Edit {
    /// The page to edit and what to do there. `None` undoes the last edit.
    fn command(self, document: &Document) -> Option<(&'static str, Command)> {
        let (frame, page) = FRAMES[usize::from(self.frame)];
        let value = self.value;
        let command = match self.act {
            Act::Font => update(
                format!("{frame}-text"),
                json!({
                    "font_family": if value % 2 == 0 { "serif" } else { "monospace" },
                    "font_size": 8 + value,
                }),
            ),
            Act::Words => update(
                format!("{frame}-text"),
                json!({ "text": "word ".repeat(usize::from(value) + 1) }),
            ),
            Act::Place => update(frame.into(), json!({ "x": value, "rotation": value })),
            Act::Hide => update(format!("{frame}-box"), json!({ "visible": value % 2 == 0 })),
            Act::Extra => {
                let id = format!("{frame}-extra");
                if document.nodes.contains_key(&id) {
                    Command::Delete { id }
                } else {
                    Command::Create {
                        node: Node {
                            id,
                            name: "Extra".into(),
                            kind: Kind::Ellipse,
                            width: f32::from(value) + 1.,
                            height: 10.,
                            ..Node::default()
                        },
                        parent: Some(frame.into()),
                        index: Some(0),
                    }
                }
            }
            Act::Rehome => {
                let parent = if page == SECOND {
                    "c"
                } else if value % 2 == 0 {
                    "a"
                } else {
                    "b"
                };
                Command::Reparent {
                    id: format!("{frame}-box"),
                    parent: Some(parent.into()),
                    index: None,
                }
            }
            Act::Reorder => Command::Reorder {
                id: frame.into(),
                index: usize::from(value % 2),
            },
            Act::RenamePage => Command::RenamePage {
                id: page.into(),
                name: format!("Page {value}"),
            },
            Act::Component => {
                let patch = json!({ "font_size": 8 + value });
                return Some((SECOND, update("card-label".into(), patch)));
            }
            Act::Design => {
                let themes = json!({ "mode": [format!("light-{value}"), "dark"] });
                let patch = json!({ "design": { "themes": themes } });
                let patch = serde_json::from_value(patch).unwrap();
                Command::SetDocument { patch }
            }
            Act::Undo => return None,
        };
        Some((page, command))
    }
}

/// Every resolved value of every layer, including the private ones that drawing uses.
fn assert_same(shown: &Scene, full: &Scene) {
    assert_eq!(shown.items.len(), full.items.len());
    for (a, b) in shown.items.iter().zip(&full.items) {
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
        assert_eq!(shown.get(&a.node.id).unwrap().node.id, a.node.id);
    }
    assert_eq!(shown.expanded(), full.expanded());
    assert_eq!(shown.extent(), full.extent());
    assert_eq!(shown.videos(), full.videos());
    assert_eq!(shown.has_motion(), full.has_motion());
}

fn assert_current(snapshot: &Snapshot) {
    assert_same(&snapshot.scene, &resolve_for_editor(&snapshot.document));
    for page in [DEFAULT_PAGE, SECOND] {
        let shown = snapshot.page(page).unwrap();
        let view = snapshot.document.page_view(page).unwrap();
        assert_eq!(*shown.document, view);
        assert_same(&shown.scene, &resolve_for_editor(&view));
    }
}

/// Editors hear about every layer that moved, changed or went away.
fn assert_bounds(owner: &Owner, before: &Snapshot, after: &Snapshot) {
    if before.document.revision == after.document.revision {
        return;
    }
    let bounds = owner.bounds_at(after.document.revision).unwrap();
    for item in &after.scene.items {
        let id = &item.node.id;
        let old = before.scene.get(id);
        if old.is_none_or(|old| old.bounds != item.bounds || old.node != item.node) {
            assert_eq!(bounds.get(id), Some(&Some(item.bounds)));
        }
    }
    for item in &before.scene.items {
        let id = &item.node.id;
        if after.scene.get(id).is_none() {
            assert_eq!(bounds.get(id), Some(&None));
        }
    }
}

/// Whatever is edited or undone, every page looks as if it were laid out from nothing. Only edits
/// to a component or the design system need that.
#[tear_pbt::test]
fn reused_layers_match_a_full_layout(session: Session) {
    let owner = Owner::new(board()).unwrap();
    owner.present(Presence {
        session: "designer".into(),
        human: true,
        page_id: SECOND.into(),
        ..Presence::default()
    });
    for (step, edit) in session.edits.iter().enumerate() {
        let before = owner.snapshot();
        let request = format!("edit-{step}");
        match edit.command(&before.document) {
            Some((page, command)) => {
                let batch = batch(request, before.document.revision, vec![command]);
                owner.apply_on(page, batch).unwrap();
            }
            None => {
                // Fails when nothing is left to undo, which must not change anything either.
                let _ = owner.undo("editor", &request, None, true);
            }
        }
        let after = owner.snapshot();
        assert_current(&after);
        assert_bounds(&owner, &before, &after);

        let shared = |document: &Document| {
            let layers = ["card", "card-label"].map(|id| document.nodes[id].clone());
            (layers, document.design.clone())
        };
        let reused = before.scene.updated(&before.document, &after.document);
        prop_assert_eq!(
            reused.is_some(),
            shared(&before.document) == shared(&after.document)
        );
    }
}

/// One batch can edit two distant roots. Editing a component still invalidates every use.
#[tear_pbt::test]
fn page_and_document_after_a_font_batch(first: u8, second: u8) {
    let owner = Owner::new(board()).unwrap();
    owner.present(Presence {
        session: "designer".into(),
        human: true,
        page_id: DEFAULT_PAGE.into(),
        ..Presence::default()
    });
    let before = owner.snapshot();
    let commands = vec![
        Command::DocumentScope,
        update("a-text".into(), json!({ "font_size": 24 + first % 16 })),
        update("c-text".into(), json!({ "font_size": 24 + second % 16 })),
    ];
    let edit = batch("fonts".into(), before.document.revision, commands);
    owner.apply_on(DEFAULT_PAGE, edit).unwrap();
    let after = owner.snapshot();
    let changed = after.scene.changed_items(&before.scene);
    let roots: Vec<_> = changed
        .filter(|item| item.parent.is_none())
        .map(|item| item.node.id.as_str())
        .collect();
    prop_assert_eq!(roots, vec!["a", "c"]);
    assert_current(&after);
    assert_bounds(&owner, &before, &after);
    let edit = batch(
        "component".into(),
        after.document.revision,
        vec![update("card-label".into(), json!({ "font_family": "serif" }))],
    );
    owner.apply_on(SECOND, edit).unwrap();
    let final_view = owner.snapshot();
    assert_current(&final_view);
    assert_bounds(&owner, &after, &final_view);
}

/// Programs are found by the address of their source, so a reused scene could lose them.
#[tear_pbt::test]
fn reused_layers_keep_their_shaders(edit: u8, red: u8, width: u8) {
    let shader = json!({
        "type": "shader",
        "code": "void main() { gl_FragColor = vec4(amount, iTime, 0., 1.); }",
        "uniforms": { "amount": f32::from(red) / 255. }
    });
    let badge = json!({
        "type": "rectangle", "id": "badge", "reusable": true, "x": 240, "width": 20, "height": 20,
        "fill": shader
    });
    let frame = |id: &str, x: u32| {
        json!({
            "type": "frame", "id": id, "layout": "none", "x": x, "width": 100, "height": 60,
            "children": [
                { "type": "rectangle", "id": format!("{id}-art"), "width": 32, "height": 32, "fill": shader },
                { "type": "text", "id": format!("{id}-text"), "x": 40, "content": "Type", "fontSize": 12 },
                // The override makes a new copy of the shader each time it is resolved.
                { "type": "ref", "ref": "badge", "id": format!("{id}-badge"), "x": 60, "y": 30, "cornerRadius": 4 }
            ]
        })
    };
    let file = json!({ "version": ink_pen::SCHEMA, "children": [frame("one", 0), frame("two", 120), badge] });
    let (document, _) = ink_pen::read_pen(file.to_string().as_bytes(), "Art", None).unwrap();
    let mut document = document;
    document.pages.push(ink_model::Page {
        id: SECOND.into(),
        name: "Page 2".into(),
    });
    document.nodes.get_mut("two").unwrap().page_id = SECOND.into();
    let owner = Owner::new(document).unwrap();
    let before = owner.snapshot();
    let fades = edit % 3 == 2;
    let command = match edit % 3 {
        0 => update("one-text".into(), json!({ "font_size": 20 })),
        1 => update("one-art".into(), json!({ "width": f32::from(width) + 1. })),
        _ => update("one-art".into(), json!({ "opacity": 0.5 })),
    };
    let edit = batch("edit".into(), before.document.revision, vec![command]);
    owner.apply_on(DEFAULT_PAGE, edit).unwrap();
    let after = owner.snapshot();
    prop_assert!(
        before
            .scene
            .updated(&before.document, &after.document)
            .is_some()
    );
    let full = resolve_for_editor(&after.document);
    assert_same(&after.scene, &full);
    let area = full.extent().unwrap();
    let draw = |scene: &Scene| ink_scene::raster(&after.document, &scene.at(1000.), area, 1.);
    let pixels = draw(&after.scene).unwrap();
    if !fades {
        prop_assert_eq!(&pixels[..4], &[red, 255, 0, 255]);
    }
    prop_assert!(pixels == draw(&full).unwrap(), "the pictures differ");
    for page in [DEFAULT_PAGE, SECOND] {
        let view = after.document.page_view(page).unwrap();
        let full = resolve_for_editor(&view);
        let shown = after.scene.page(&view).unwrap();
        // This is how an open page is built while the edit is published.
        let update = before.scene.update(&before.document, &after.document);
        let published = update.unwrap().scene(&view).unwrap();
        for scene in [&shown, &published] {
            assert_same(scene, &full);
            prop_assert!(
                draw(scene).unwrap() == draw(&full).unwrap(),
                "page {page} differs"
            );
        }
    }
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Change {
    Weight,
    Size,
    Opacity,
    Width,
    /// Turns a group that holds shapes or text into a boolean group, or back.
    Combine,
}

/// An edit is refused exactly when the whole document would be invalid with it.
#[tear_pbt::test]
fn small_edits_are_checked_like_the_whole_document(change: Change, layer: u8, value: i8) {
    let layers = ["words", "outer", "inner", "shape", "plain", "label"];
    let id = layers[usize::from(layer) % layers.len()];
    let mut document = Document {
        id: "board".into(),
        roots: vec!["frame".into()],
        ..Document::default()
    };
    let tree: [(&str, Kind, &[&str]); 7] = [
        ("frame", Kind::Frame, &["words", "outer", "plain"]),
        ("words", Kind::Text, &[]),
        ("outer", Kind::Group, &["inner"]),
        ("inner", Kind::Group, &["shape"]),
        ("shape", Kind::Rectangle, &[]),
        ("plain", Kind::Group, &["label"]),
        ("label", Kind::Text, &[]),
    ];
    for (id, kind, children) in tree {
        let mut node = Node {
            id: id.into(),
            name: id.into(),
            kind,
            children: children.iter().map(|id| (*id).into()).collect(),
            ..Node::default()
        };
        if matches!(id, "outer" | "inner") {
            let patch = json!({ "shape": { "boolean": "union" } });
            node = node.patched(patch.as_object().unwrap()).unwrap();
        }
        document.nodes.insert(id.into(), node);
    }
    document.validate().unwrap();

    let patch = match change {
        Change::Weight => json!({ "font_weight": i32::from(value) * 10 }),
        Change::Size => json!({ "font_size": value }),
        Change::Opacity => json!({ "opacity": f32::from(value) / 64. }),
        Change::Width => json!({ "width": value }),
        Change::Combine => {
            json!({ "shape": { "boolean": if value % 2 == 0 { json!("union") } else { Value::Null } } })
        }
    };
    let expected = document.nodes[id]
        .patched(patch.as_object().unwrap())
        .and_then(|node| {
            let mut edited = document.clone();
            edited.nodes.insert(id.into(), node);
            edited.validate()
        });
    let mut engine = Engine::new(document.clone()).unwrap();
    let edit = batch("edit".into(), 0, vec![update(id.into(), patch)]);
    let result = engine.apply_on(DEFAULT_PAGE, edit);
    prop_assert_eq!(result.is_ok(), expected.is_ok(), "{result:?} {expected:?}");
    if result.is_ok() {
        prop_assert_eq!(engine.document().validate(), Ok(()));
    } else {
        prop_assert_eq!(engine.document(), &document);
    }
}
