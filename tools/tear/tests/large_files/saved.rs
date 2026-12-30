//! Exercise the same argument checks, saved snapshot and output that Git sees.
#[path = "../../../../crates/ink-cli/src/saved.rs"]
mod cli;

use crate::board::board;
use ink_model::{Asset, Comment, Document, Generated, LibraryLink, Term, Variable, VariableKind};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};
use tear_pbt::prelude::*;

fn records(path: &Path, doc: &Document) -> Vec<Value> {
    fs::write(path, serde_json::to_vec(doc).unwrap()).unwrap();
    let bytes = cli::output("textconv", [path.into()].into_iter()).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.ends_with('\n'));
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn changed(before: &[Value], after: &[Value], kind: &str, id: &str) {
    assert_eq!(before.len(), after.len());
    let mut edits = before.iter().zip(after).filter(|(a, b)| a != b);
    let (old, new) = edits.next().unwrap();
    for row in [old, new] {
        assert_eq!(row[0], kind);
        assert_eq!(row[1], id);
    }
    assert!(edits.next().is_none());
}

#[tear_pbt::test(runs = 8)]
fn only_the_edited_record_changes(seed: u8) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blob");
    let mut doc = board();
    doc.slides = vec!["a".into(), "c".into()];
    doc.assets.insert(
        "photo".into(),
        Asset {
            mime: "image/png".into(),
            data: b"\x89PNG\r\n\x1a\noriginal".as_slice().into(),
        },
    );
    let before = records(&path, &doc);
    let mut edit = doc.clone();
    edit.revision += 1;
    edit.nodes.get_mut("a-text").unwrap().text = format!("Title {seed}\n\"quoted\"\r\t\\");
    let after = records(&path, &edit);
    changed(&before, &after, "node", "a-text");
    assert_eq!(after, records(&path, &edit));
    for kind in ["pages", "slides", "roots", "children", "asset"] {
        let mut edit = doc.clone();
        let id = match kind {
            "children" => {
                edit.nodes.get_mut("a").unwrap().children.swap(0, 1);
                "a"
            }
            "asset" => {
                edit.assets.get_mut("photo").unwrap().data =
                    vec![137, 80, 78, 71, 13, 10, 26, 10, seed].into();
                "photo"
            }
            _ => {
                match kind {
                    "pages" => edit.pages.swap(0, 1),
                    "slides" => edit.slides.swap(0, 1),
                    _ => edit.roots.swap(0, 1),
                }
                "board"
            }
        };
        changed(&before, &records(&path, &edit), kind, id);
    }
    let asset = before.iter().find(|line| line[0] == "asset").unwrap();
    assert_eq!(asset[2]["mime"], "image/png");
    assert_eq!(asset[2]["sha256"].as_str().unwrap().len(), 64);
    assert!(!asset.to_string().contains("iVBOR"));
    prop_assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[tear_pbt::test(runs = 4)]
fn grid_weights_keep_their_units(weight: u8) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("grid");
    let grid = |fr: u16| {
        let mut raw = json!(board());
        raw["version"] = json!(2);
        raw["nodes"]["a"]["layout"] = json!({
            "direction":"grid", "tracks":[{"px":240},{"fr":fr}]
        });
        let doc = serde_json::from_value(raw).unwrap();
        records(&path, &doc)
    };
    let before = grid(1);
    let frame = before
        .iter()
        .find(|row| row[0] == "node" && row[1] == "a")
        .unwrap();
    assert_eq!(
        frame[2]["layout"]["tracks"],
        json!([{"px":240.0},{"fr":1.0}])
    );
    changed(&before, &grid(u16::from(weight) + 2), "node", "a");
}

#[tear_pbt::test(runs = 3)]
fn private_metadata_stays_out_of_saved_output(revision: u16) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.ink");
    let mut doc = board();
    doc.revision = u64::from(revision);
    doc.design.libraries.insert(
        "library".into(),
        LibraryLink {
            source: r"C:\PRIVATE\source.ink".into(),
            revision: doc.revision,
            ..Default::default()
        },
    );
    doc.nodes.get_mut("a").unwrap().script = Some(Generated {
        source: "throw new Error('PRIVATE')".into(),
        ..Default::default()
    });
    doc.assets.insert(
        "face".into(),
        Asset {
            mime: "font/ttf".into(),
            data: b"\0\x01\0\0PRIVATE".as_slice().into(),
        },
    );
    doc.fonts.push(ink_model::DocumentFont {
        asset: "face".into(),
        family: "Title".into(),
        weight: 400,
        file: "/PRIVATE/fonts/face.ttf".into(),
        ..Default::default()
    });
    doc.assets.insert(
        "image".into(),
        Asset {
            mime: "image/png".into(),
            data: b"\x89PNG\r\n\x1a\nPRIVATE".as_slice().into(),
        },
    );
    doc.nodes.get_mut("a-box").unwrap().appearance.fills = serde_json::from_value(json!([
        {"source":{"type":"image","asset":"image","link":{"type":"file","path":"../PRIVATE/art.png"}}},
        {"source":{"type":"shader","shader":{"pen":{"type":"shader","code":"PRIVATE","data":"data:image/png;base64,PRIVATE"}}}}
    ])).unwrap();
    doc.design.variables.insert(
        "title".into(),
        Variable::new(VariableKind::Text, Term::Text("Heading".into())),
    );
    doc.nodes
        .get_mut("a-text")
        .unwrap()
        .design
        .bindings
        .insert("text".into(), "title".into());
    doc.nodes.get_mut("a-card").unwrap().overrides.insert(
        "card-label".into(),
        serde_json::from_value(json!({"text":"Override"})).unwrap(),
    );
    let before = records(&path, &doc);
    doc.comments.push(Comment {
        id: "note".into(),
        author: "PRIVATE".into(),
        session: "PRIVATE".into(),
        text: "PRIVATE".into(),
        ..Default::default()
    });
    doc.revision += 1;
    doc.design.libraries.get_mut("library").unwrap().revision += 1;
    assert_eq!(records(&path, &doc), before);
    let data = json!(before).to_string();
    assert!(!data.contains("PRIVATE"));
    assert!(data.contains(r#""bindings":{"text":"title"}"#));
    assert!(data.contains(r#""overrides":{"card-label":{"text":"Override"}}"#));
    let bytes = cli::output(
        "inspect",
        [path.into_os_string(), "--json".into()].into_iter(),
    )
    .unwrap();
    let info: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(info["revision"], doc.revision);
    assert_eq!(info["pages"], json!(doc.pages));
    assert_eq!(info["counts"]["nodes"], doc.nodes.len());
    prop_assert!(!info.to_string().contains("PRIVATE"));
}

#[tear_pbt::test(runs = 1)]
fn invalid_snapshots_never_open_a_project(_seed: bool) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("missing.ink");
    let reject = || {
        assert!(cli::output("textconv", [path.clone().into_os_string()].into_iter()).is_err());
        assert!(
            cli::output(
                "inspect",
                [path.clone().into_os_string(), "--json".into()].into_iter()
            )
            .is_err()
        );
    };
    assert!(cli::output("inspect", [path.clone().into_os_string()].into_iter()).is_err());
    assert!(
        cli::output(
            "textconv",
            [path.clone().into_os_string(), "--json".into()].into_iter()
        )
        .is_err()
    );
    reject();
    assert!(!path.exists());
    fs::write(&path, "{").unwrap();
    reject();
    let mut raw = json!(board());
    raw["version"] = json!(u32::MAX);
    fs::write(&path, raw.to_string()).unwrap();
    reject();
    raw["version"] = json!(1);
    raw["roots"] = json!(["absent"]);
    fs::write(&path, raw.to_string()).unwrap();
    reject();
    fs::File::create(&path)
        .unwrap()
        .set_len(256 * 1024 * 1024 + 1)
        .unwrap();
    reject();
    prop_assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[tear_pbt::test(runs = 1)]
fn an_atomic_save_never_mixes_revisions(_seed: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blob");
    let mut first = board();
    first.name = "A".repeat(64 * 1024);
    let mut second = first.clone();
    second.name = "B".repeat(first.name.len());
    second.revision += 1;
    second.roots.reverse();
    let first_bytes = serde_json::to_vec(&first).unwrap();
    let second_bytes = serde_json::to_vec(&second).unwrap();
    fs::write(&path, &first_bytes).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for bytes in [&second_bytes, &first_bytes].into_iter().cycle().take(12) {
                let mut file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
                file.write_all(bytes).unwrap();
                let staged = file.into_temp_path();
                // Windows can briefly refuse a replacement while the reader holds the old file.
                // Match the bounded retries used by Ink's atomic save.
                for attempt in 0..=6 {
                    match fs::rename(&staged, &path) {
                        Ok(()) => break,
                        Err(error)
                            if cfg!(windows)
                                && attempt < 6
                                && (error.kind() == std::io::ErrorKind::PermissionDenied
                                    || error.raw_os_error() == Some(32)) =>
                        {
                            std::thread::sleep(std::time::Duration::from_millis(60));
                        }
                        Err(error) => panic!("atomic replacement failed: {error}"),
                    }
                }
            }
        });
        for _ in 0..12 {
            let snapshot = ink_owner::read_saved(&path).unwrap();
            assert!(snapshot == first || snapshot == second);
        }
    });
}
