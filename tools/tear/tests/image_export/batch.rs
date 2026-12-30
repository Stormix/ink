use super::{
    design, key,
    worker::batch::{Issue, Plan},
};
use ink_engine::Engine;
use ink_model::{Batch, Command, Document, ExportFormat::*, ExportSetting, MAX_EXPORT_SETTINGS};
use ink_scene::{ImageFormat, PictureError, film::Cancel, resolve};
use serde_json::json;
use std::{fs, path::Path, sync::Arc};
use tear_pbt::prelude::*;

fn frames() -> Document {
    let mut document = design(32., 24., false, false);
    let first = document.nodes.get_mut("card").unwrap();
    first.name = "Front".into();
    let mut back = first.clone();
    back.id = "back".into();
    back.name = "Back".into();
    back.x = 40.;
    back.width = 16.;
    document.roots.push(back.id.clone());
    document.nodes.insert(back.id.clone(), back);
    document
}

fn settings() -> Vec<ExportSetting> {
    [(Png, 1., ""), (Png, 2., "@2x"), (Svg, 1., "")]
        .map(|(format, scale, suffix)| ExportSetting {
            format,
            scale,
            suffix: suffix.into(),
        })
        .to_vec()
}

fn plan(document: &Document, folder: &Path) -> Plan {
    let scene = Arc::new(resolve(document));
    let mut key = key(&scene, None);
    key.ids.clone_from(&document.roots);
    Plan::new(
        &key,
        Arc::new(document.clone()),
        Some(folder.to_owned()),
        &Cancel::default(),
    )
    .unwrap()
}

#[test]
fn saved_settings_reopen_undo_and_export_the_previewed_revision() {
    let old = serde_json::to_string(&frames()).unwrap();
    assert!(!old.contains("export_settings"));
    let mut editor = Engine::new(serde_json::from_str(&old).unwrap()).unwrap();
    let change = editor
        .apply(Batch {
            author: "designer".into(),
            request_id: "settings".into(),
            base_revision: editor.document().revision,
            label: "Edit export settings".into(),
            commands: editor
                .document()
                .roots
                .iter()
                .map(|id| Command::Update {
                    id: id.clone(),
                    patch: [("export_settings".into(), json!(settings()))]
                        .into_iter()
                        .collect(),
                })
                .collect(),
        })
        .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let saved = folder.path().join("assets.ink");
    fs::write(&saved, serde_json::to_vec(editor.document()).unwrap()).unwrap();
    let mut reopened: Document = serde_json::from_slice(&fs::read(&saved).unwrap()).unwrap();
    assert!(
        reopened
            .nodes
            .values()
            .all(|n| n.export_settings == settings())
    );
    let batch = plan(&reopened, folder.path());
    assert_eq!(batch.skipped, 0);
    assert_eq!(
        batch
            .outputs
            .iter()
            .map(|o| o.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Front.png",
            "Front@2x.png",
            "Front.svg",
            "Back.png",
            "Back@2x.png",
            "Back.svg"
        ]
    );
    let mut completed = 0;
    batch
        .save(&Cancel::default(), |n| {
            completed = n;
            if n == 1 {
                reopened.nodes.get_mut("back").unwrap().width = 300.;
                reopened.revision += 1;
            }
        })
        .unwrap();
    assert_eq!(completed, 6);
    for (name, x, width) in [("Front", 0, 32), ("Back", 40, 16)] {
        for (suffix, scale) in [("", 1), ("@2x", 2)] {
            let path = folder.path().join(format!("{name}{suffix}.png"));
            assert_eq!(
                image::image_dimensions(path).unwrap(),
                (width * scale, 24 * scale)
            );
        }
        let svg = fs::read_to_string(folder.path().join(format!("{name}.svg"))).unwrap();
        assert!(
            svg.contains(&format!(r#"viewBox="{x} 0 {width} 24""#)),
            "{svg}"
        );
    }
    editor
        .undo("designer", "undo", Some(change.revision), false)
        .unwrap();
    assert!(
        editor
            .document()
            .nodes
            .values()
            .all(|n| n.export_settings.is_empty())
    );
    let scene = Arc::new(resolve(editor.document()));
    let mut combined = key(&scene, Some(ImageFormat::Png));
    combined.ids.clone_from(&editor.document().roots);
    let path = folder.path().join("combined.png");
    combined
        .save(editor.document(), &scene, &path, &Cancel::default(), |_| {})
        .unwrap();
    assert_eq!(image::image_dimensions(path).unwrap(), (56, 24));
}

#[test]
fn duplicates_and_existing_files_block_the_entire_batch() {
    let mut document = frames();
    for layer in document.nodes.values_mut() {
        layer.export_settings = settings();
        layer.name = if layer.id == "card" {
            "Card/One"
        } else {
            "card-one"
        }
        .into();
    }
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let duplicate = plan(&document, dir);
    assert!(
        duplicate
            .outputs
            .iter()
            .all(|o| matches!(o.issue, Some(Issue::Duplicate)))
    );
    assert!(duplicate.save(&Cancel::default(), |_| panic!()).is_err());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    document.nodes.get_mut("back").unwrap().name = "Back".into();
    let checked = plan(&document, dir);
    assert!(checked.ready());
    let last = dir.join("Back.svg");
    fs::write(&last, "existing").unwrap();
    assert!(checked.save(&Cancel::default(), |_| panic!()).is_err());
    let existing = plan(&document, dir);
    assert!(matches!(existing.outputs[5].issue, Some(Issue::Taken)));
    assert!(!existing.ready());
    assert_eq!(fs::read_to_string(last).unwrap(), "existing");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[tear_pbt::test]
fn cancelling_keeps_exactly_the_finished_files(stop: u8) {
    let mut document = frames();
    document.nodes.get_mut("card").unwrap().export_settings = settings();
    let folder = tempfile::tempdir().unwrap();
    let batch = plan(&document, folder.path());
    prop_assert_eq!(batch.skipped, 1);
    let stop = usize::from(stop % 3);
    let cancel = Cancel::default();
    if stop == 0 {
        cancel.cancel();
    }
    let error = batch
        .save(&cancel, |saved| {
            if saved == stop {
                cancel.cancel();
            }
        })
        .unwrap_err();
    prop_assert_eq!(error.downcast_ref(), Some(&PictureError::Cancelled));
    prop_assert_eq!(fs::read_dir(folder.path()).unwrap().count(), stop);
    for (index, output) in batch.outputs.iter().enumerate() {
        prop_assert_eq!(folder.path().join(&output.name).exists(), index < stop);
    }
}

#[test]
fn vector_page_size_and_remaining_raster_formats_match_their_files() {
    let mut document = frames();
    let front = document.nodes.get_mut("card").unwrap();
    front.rotation = 90.;
    front.export_settings = [Pdf, Jpeg, Webp]
        .map(|format| ExportSetting {
            format,
            scale: 1.,
            suffix: String::new(),
        })
        .to_vec();
    let folder = tempfile::tempdir().unwrap();
    let batch = plan(&document, folder.path());
    assert_eq!(batch.outputs[0].size, "24 × 18 pt");
    batch.save(&Cancel::default(), |_| {}).unwrap();
    let pdf = fs::read(folder.path().join("Front.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    for output in &batch.outputs[1..] {
        let (w, h) = image::image_dimensions(folder.path().join(&output.name)).unwrap();
        assert_eq!(output.size, format!("{w} × {h} px"));
    }
}

#[test]
fn invalid_scales_and_unsafe_suffixes_never_reach_the_writer() {
    for (format, scale, suffix) in [
        (Png, 0., ""),
        (Png, 5., ""),
        (Svg, 2., ""),
        (Pdf, 0.5, ""),
        (Png, 1., "/../"),
        (Jpeg, 1., r"\folder"),
        (Webp, 1., ":stream"),
    ] {
        let mut document = frames();
        document.nodes.get_mut("card").unwrap().export_settings = vec![ExportSetting {
            format,
            scale,
            suffix: suffix.into(),
        }];
        assert!(document.validate().is_err());
    }
    let mut document = frames();
    document.nodes.get_mut("card").unwrap().export_settings =
        vec![settings()[0].clone(); MAX_EXPORT_SETTINGS + 1];
    assert!(document.validate().is_err());
}
