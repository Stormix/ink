use ink_model::{Batch, Document};
use ink_owner::Owner;
use ink_scene::text::{FontSource, Fonts, MAX_FONT_BYTES, decode_font};
use std::fs;

#[path = "../../../../crates/ink-desktop/src/typography/attach/files.rs"]
mod files;

const MONO: &[u8] = include_bytes!("../../../../apps/web/public/fonts/geist-mono-normal.woff2");

#[test]
fn picker_and_drop_store_one_reopenable_variable_font() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Local.WOFF2");
    fs::write(&path, MONO).unwrap();
    assert!(files::KINDS.contains(&"woff2") && !files::KINDS.contains(&"woff"));
    assert!(files::is_font(&path));
    let doc = Document::default();
    let add = files::addition(&doc, vec![files::read(&path), files::read(&path)], || {
        "mono".into()
    });
    assert!(add.errors.is_empty());
    assert_eq!(add.added, 1);
    assert!(add.names.contains("Geist Mono"));
    let owner = Owner::new(doc).unwrap();
    owner
        .apply(Batch {
            author: "human".into(),
            request_id: "attach".into(),
            base_revision: 0,
            label: "Add fonts".into(),
            commands: add.commands,
        })
        .unwrap();
    let doc = owner.snapshot().document;
    let reopened = super::reopened(&doc);
    for design in [&doc, &reopened] {
        assert_eq!(design.assets.len(), 1);
        assert_eq!(design.fonts.len(), 1);
        assert_eq!(design.fonts[0].file, "Local.WOFF2");
        let asset = &design.assets["mono"];
        assert_eq!(asset.mime, "font/ttf");
        assert!(asset.data.starts_with(&[0, 1, 0, 0]));
        assert_eq!(FontSource::single(&asset.data).unwrap().weights, [100, 900]);
        let fonts = Fonts::of(design);
        assert!(fonts.faces("Geist Mono").iter().any(|face| face.variable));
        assert!(fonts.sample("Geist Mono", "Hello", 24., [0; 3]).is_some());
        let decoded = dir.path().join("Mono.ttf");
        fs::write(&decoded, &asset.data).unwrap();
        let again = files::addition(design, vec![files::read(&decoded)], || unreachable!());
        assert!(again.commands.is_empty() && again.errors.is_empty());
    }
    owner.undo("human", "undo-attach", None, true).unwrap();
    assert!(owner.snapshot().document.fonts.is_empty());
}

#[tear_pbt::test]
fn rejects_truncated_streams(cut: u16) {
    let mut bytes = MONO[..usize::from(cut) % MONO.len()].to_vec();
    let len = bytes.len() as u32;
    if bytes.len() >= 12 {
        bytes[8..12].copy_from_slice(&len.to_be_bytes());
    }
    assert!(decode_font(bytes).is_err());
}

#[test]
fn rejects_collections_bad_signatures_and_oversized_tables() {
    for (offset, field) in [
        (0, *b"wOFF"),
        (0, *b"bad!"),
        (4, *b"ttcf"),
        (4, *b"junk"),
        (16, (MAX_FONT_BYTES as u32 + 1).to_be_bytes()),
        (20, u32::MAX.to_be_bytes()),
    ] {
        let mut bytes = MONO.to_vec();
        bytes[offset..offset + 4].copy_from_slice(&field);
        assert!(decode_font(bytes).is_err());
    }
    // Both origLength and transformLength can disagree with a plausible totalSfntSize.
    for directory in [
        &[0, 0xa0, 0x80, 0x80, 1][..],
        &[10, 4, 0xa0, 0x80, 0x80, 1],
        &[10, 4, 0x90, 0x80, 0x80, 0],
    ] {
        let mut bytes = MONO.to_vec();
        bytes[48..48 + directory.len()].copy_from_slice(directory);
        assert!(decode_font(bytes).unwrap_err().contains("64 MiB"));
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.woff2");
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_FONT_BYTES as u64 + 1)
        .unwrap();
    assert!(files::read(&path).err().unwrap().contains("64 MiB"));
}
