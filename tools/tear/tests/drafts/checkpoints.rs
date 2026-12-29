use std::fs;

use image::{Rgb, RgbImage};
use ink_agent::{Access, GrantDuration, Level};
use ink_model::{Asset, Batch, Command, Comment, DEFAULT_PAGE, Document, DocumentFont, Node};
use ink_owner::{Library, Owner, Place, Reopen};

#[path = "../../../../crates/ink-owner/src/library/checkpoints/publication.rs"]
mod publication;

#[test]
fn disk_full_during_either_write_leaves_the_previous_index_and_snapshot_intact() {
    use std::io::ErrorKind;

    let folder = tempfile::tempdir().unwrap();
    let index = folder.path().join("index.json");
    let old = folder.path().join("before.snapshot");
    let new = folder.path().join("after.snapshot");
    fs::write(&index, b"before").unwrap();
    fs::write(&old, b"saved design").unwrap();
    for full_at in [&new, &index] {
        let result = publication::publish(&new, b"new design", b"after", |path, data| {
            if path == full_at.as_path() {
                return Err(std::io::Error::from(ErrorKind::StorageFull));
            }
            fs::write(path, data)
        });
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StorageFull);
        assert_eq!(fs::read(&index).unwrap(), b"before");
        assert_eq!(fs::read(&old).unwrap(), b"saved design");
        assert!(!new.exists());
    }
}

fn edit(owner: &Owner, name: &str) {
    owner
        .apply(Batch {
            author: "agent".into(),
            request_id: format!("rename-{name}"),
            base_revision: owner.revision(),
            label: "Rename page".into(),
            commands: vec![Command::RenamePage {
                id: DEFAULT_PAGE.into(),
                name: name.into(),
            }],
        })
        .unwrap();
}

fn close(owner: Owner) -> Place {
    let Reopen::Stored(place) = owner.close_for_restart().unwrap() else {
        panic!("expected a persisted draft");
    };
    place
}

#[test]
fn deleted_drafts_leave_both_checkpoints_and_restores_independent() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let mut doc = Document::default();
    let (_, png) = super::embedded(RgbImage::from_pixel(1, 1, Rgb([33, 99, 44])));
    doc.assets.insert(
        "photo".into(),
        Asset {
            mime: "image/png".into(),
            data: png.into(),
        },
    );
    let bytes = include_bytes!("../../../../crates/ink-desktop/assets/fonts/FamiljenGrotesk.ttf");
    doc.assets.insert(
        "font".into(),
        Asset {
            mime: "font/ttf".into(),
            data: bytes.as_slice().into(),
        },
    );
    doc.fonts.push(DocumentFont {
        asset: "font".into(),
        family: "Familjen Grotesk".into(),
        weight: 400,
        ..Default::default()
    });
    let mut cover = Node {
        id: "cover".into(),
        kind: ink_model::Kind::Frame,
        fill: Some(ink_model::Fill::Image {
            asset: "photo".into(),
            fit: Default::default(),
        }),
        ..Default::default()
    };
    doc.version = 2;
    cover.layout.direction = ink_model::Direction::Grid;
    cover.layout.tracks = Some(vec![
        ink_model::ColumnTrack::Px(240.),
        ink_model::ColumnTrack::Fr(1.),
    ]);
    cover.design.interactions = serde_json::from_value(serde_json::json!({
        "click": {"actions": [{"type":"go","to":"details"}]}
    }))
    .unwrap();
    doc.design.variables.insert(
        "accent".into(),
        serde_json::from_value(serde_json::json!({
            "kind":"color", "values":[{"value":"#21632C"}]
        }))
        .unwrap(),
    );
    let details = Node {
        id: "details".into(),
        kind: ink_model::Kind::Frame,
        x: 200.,
        ..Default::default()
    };
    doc.roots.push(cover.id.clone());
    doc.nodes.insert(cover.id.clone(), cover);
    doc.roots.push(details.id.clone());
    doc.nodes.insert(details.id.clone(), details);
    doc.comments.push(Comment {
        id: "request".into(),
        node_id: Some("cover".into()),
        author: "Designer".into(),
        session: "designer".into(),
        text: "Check the image".into(),
        request_to: Some("agent".into()),
        ..Default::default()
    });
    let source = library.create(doc.clone()).unwrap();
    let access = Access::default();
    access.grant_document("agent", &source, GrantDuration::Disconnect);
    let agent = access.for_request("agent", &source);
    assert!(agent.freeze_checkpoint().is_err());
    edit(&agent, "Captured");
    let frozen = source.freeze_checkpoint().unwrap();
    let first = std::thread::scope(|scope| {
        let writing = scope.spawn(move || frozen.save("First", "Before review"));
        edit(&agent, "Later");
        writing.join().unwrap().unwrap()
    });
    let second = source
        .freeze_checkpoint()
        .unwrap()
        .save("Second", "")
        .unwrap();
    assert_eq!((first.revision, second.revision), (1, 2));
    assert_eq!(source.snapshot().document.pages[0].name, "Later");
    access.revoke("agent");
    assert!(agent.freeze_checkpoint().is_err());
    drop(agent);
    let Place::Draft(slot) = close(source) else {
        panic!("expected draft")
    };
    library.delete_draft(&slot).unwrap();
    drop(library);

    let library = Library::at(folder.path()).unwrap();
    assert!(library.entries().unwrap().is_empty());
    let entries = library.checkpoints().unwrap();
    assert_eq!(entries, [second.clone(), first.clone()]);
    assert_eq!(first.note, "Before review");
    let path = |id: &str| {
        folder
            .path()
            .join("checkpoints")
            .join(format!("{id}.snapshot"))
    };
    for entry in &entries {
        assert_eq!(fs::metadata(path(&entry.id)).unwrap().len(), entry.size);
    }
    let a = library.restore_checkpoint(&first.id).unwrap();
    let b = library.restore_checkpoint(&first.id).unwrap();
    let a_doc = a.snapshot().document;
    let b_doc = b.snapshot().document;
    assert_ne!(a_doc.id, b_doc.id);
    assert_ne!(a_doc.id, doc.id);
    assert_ne!(b_doc.id, doc.id);
    assert_ne!(a.status().place, b.status().place);
    for owner in [&a, &b] {
        let copy = owner.snapshot().document;
        assert_eq!(copy.revision, 0);
        assert_eq!(copy.version, 2);
        assert!(owner.history().is_empty());
        assert!(owner.ready_frames(DEFAULT_PAGE).unwrap().is_empty());
        assert_eq!(copy.assets, doc.assets);
        assert_eq!(copy.fonts, doc.fonts);
        assert_eq!(copy.nodes, doc.nodes);
        assert_eq!(copy.design, doc.design);
        assert_eq!(copy.pages[0].name, "Captured");
        assert!(!copy.comments[0].pending_request());
        assert!(!owner.dirty());
        assert_eq!(access.level_for("agent", owner), Level::Review);
        let Some(Place::Draft(id)) = owner.status().place else {
            panic!("expected draft")
        };
        assert_ne!(id, copy.id);
        assert_ne!(id, slot);
    }
    edit(&a, "A");
    edit(&b, "B");
    let a_place = close(a);
    let b_place = close(b);
    let before: u64 = entries.iter().map(|e| e.size).sum();
    library.delete_checkpoint(&first.id).unwrap();
    assert!(!path(&first.id).exists());
    let library = Library::at(folder.path()).unwrap();
    let remaining = library.checkpoints().unwrap();
    assert_eq!(
        remaining.iter().map(|e| e.size).sum::<u64>(),
        before - first.size
    );
    assert_eq!(remaining, [second]);
    assert!(library.restore_checkpoint(&first.id).is_err());
    assert_eq!(
        library.open(&a_place).unwrap().snapshot().document.pages[0].name,
        "A"
    );
    assert_eq!(
        library.open(&b_place).unwrap().snapshot().document.pages[0].name,
        "B"
    );
}

#[test]
fn first_save_and_rename_follow_the_source_but_forks_do_not() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let source = library.create(Document::default()).unwrap();
    let original = source.snapshot().document;
    let frozen = source.freeze_checkpoint().unwrap();
    source.rename("First", "designer", "draft-rename").unwrap();
    let first = frozen.save("Blank", "").unwrap();
    source.save_as(&folder.path().join("First.ink")).unwrap();
    let file = source
        .rename("Renamed", "designer", "file-rename")
        .unwrap()
        .unwrap();
    let place = Place::file(&file).unwrap();
    let saved = fs::read(&file).unwrap();
    edit(&source, "Unsaved");
    let pending = source.freeze_checkpoint().unwrap();
    edit(&source, "Later");
    let second = pending.save("Unsaved", "").unwrap();
    assert_eq!(fs::read(&file).unwrap(), saved);
    assert!(source.dirty());
    let access = Access::default();
    access.grant_document("agent", &source, GrantDuration::Disconnect);
    let draft = library.restore_checkpoint(&second.id).unwrap();
    assert_eq!(access.level_for("agent", &source), Level::Edit);
    assert_eq!(access.level_for("agent", &draft), Level::Review);
    assert_eq!(draft.snapshot().document.pages[0].name, "Unsaved");
    assert_eq!(source.snapshot().document.pages[0].name, "Later");
    assert_eq!(fs::read(&file).unwrap(), saved);
    let copy = source.save_copy(folder.path(), "Copy").unwrap();
    let fork = folder.path().join("Fork.ink");
    let before_fork = source.freeze_checkpoint().unwrap();
    source.save_as(&fork).unwrap();
    before_fork.save("Before fork", "").unwrap();
    let entries = library.checkpoints().unwrap();
    assert_eq!(entries.len(), 3);
    for entry in entries {
        assert!(entry.belongs_to(&original.id, &place));
        assert_eq!(entry.design, "Renamed");
        assert!(!entry.belongs_to(&original.id, &Place::file(&fork).unwrap()));
        assert!(!entry.belongs_to(&copy.document, &Place::file(&copy.path).unwrap()));
        assert!(!entry.belongs_to(&copy.document, &place));
    }
    let blank = library.restore_checkpoint(&first.id).unwrap();
    let blank_place = close(blank);
    assert!(library.open(&blank_place).is_ok());
}

#[test]
fn corruption_or_interruption_does_not_replace_a_saved_checkpoint() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let source = library.create(Document::default()).unwrap();
    assert!(source.freeze_checkpoint().unwrap().save("  ", "").is_err());
    let good = source
        .freeze_checkpoint()
        .unwrap()
        .save("Good", "")
        .unwrap();
    let bad = source.freeze_checkpoint().unwrap().save("Bad", "").unwrap();
    let archive = folder.path().join("checkpoints");
    fs::write(archive.join(".ink-interrupted.tmp"), b"{").unwrap();
    let abandoned = archive.join("da9bc92e-6b82-43e0-9cde-7dd02215711f.snapshot");
    fs::File::create(&abandoned)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    fs::write(archive.join(format!("{}.snapshot", bad.id)), b"{}").unwrap();
    assert!(library.restore_checkpoint(&bad.id).is_err());
    assert!(library.restore_checkpoint("../drafts").is_err());
    assert!(library.delete_checkpoint("../drafts").is_err());
    let index = archive.join("index.json");
    let saved = fs::read(&index).unwrap();
    fs::write(&index, b"{").unwrap();
    assert!(source.freeze_checkpoint().unwrap().save("New", "").is_err());
    assert_eq!(fs::read(&index).unwrap(), b"{");
    fs::write(index, saved).unwrap();
    let library = Library::at(folder.path()).unwrap();
    assert!(!abandoned.exists());
    assert_eq!(library.checkpoints().unwrap().len(), 2);
    assert!(library.restore_checkpoint(&good.id).is_ok());
}
