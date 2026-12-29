#[path = "../../../crates/ink-desktop/src/chat/sources.rs"]
mod sources;

use sources::{kind, note, read, room, slim};
use tear_pbt::prelude::*;

/// Code reaches the agent as it was written, whatever language its words are in.
#[tear_pbt::test]
fn text_is_kept(words: String) {
    let words = words.replace('\0', "");
    if !words.starts_with(['\u{feff}', '%']) {
        prop_assert_eq!(read(words.as_bytes()), Some(words.clone()));
    }
    let mut marked = vec![0xef, 0xbb, 0xbf];
    marked.extend(words.as_bytes());
    prop_assert_eq!(
        read(&marked),
        (!words.starts_with("%PDF-")).then(|| words.clone())
    );
    let mut wide = vec![0xff, 0xfe];
    wide.extend(words.encode_utf16().flat_map(u16::to_le_bytes));
    prop_assert_eq!(
        read(&wide),
        (!words.starts_with("%PDF-")).then(|| words.clone())
    );
}

/// An embedded font goes, and everything around it stays.
#[tear_pbt::test]
fn embedded_data_is_left_out(before: String, after: String, length: u16, picks: Vec<u8>) {
    const DATA: &[u8] = b"ABCxyz019+/";
    let (before, after) = (format!("{before}\""), format!("\"{after}"));
    let length = 1 + usize::from(length);
    let data: String = (0..length)
        .map(|i| {
            let pick = picks.get(i % picks.len().max(1)).copied().unwrap_or(0);
            char::from(DATA[usize::from(pick) % DATA.len()])
        })
        .collect();
    let before = format!("{before}data:font/woff2;base64,");
    let slimmed = slim(&format!("{before}{data}{after}"));
    let kept = format!("{before}[{length} characters of embedded data left out]{after}");
    prop_assert_eq!(&slimmed, &kept);
    prop_assert_eq!(slim(&slimmed), kept);
}

/// Long runs in paths and token values are source, even beside a wrapped image.
#[tear_pbt::test]
fn media_only(repeats: u8) {
    let path = "h1v1h-1v-1".repeat(120 + usize::from(repeats));
    let value = "design-token-".repeat(100 + usize::from(repeats));
    let svg = format!(
        r#"<svg><path d="M0 0{path}"/><image href="DATA:image/png;BASE64,QUJD
REVG"/></svg>"#
    );
    let json = serde_json::json!({"tag": value}).to_string();
    let mut wide = vec![0xfe, 0xff];
    wide.extend(svg.encode_utf16().flat_map(u16::to_be_bytes));
    let markup = read(&wide).unwrap();
    prop_assert_eq!(&markup, &svg);
    prop_assert_eq!(
        slim(&markup),
        svg.replace("QUJD\nREVG", "[9 characters of embedded data left out]")
    );
    prop_assert_eq!(slim(&json), json);
    let plain = "data:text/plain;base64,QUJD";
    prop_assert_eq!(slim(plain), plain);
}

/// Pictures, fonts and archives never arrive as text.
#[tear_pbt::test]
fn other_files_are_refused(before: Vec<u8>, after: Vec<u8>) {
    let mut bytes = b"x".to_vec();
    bytes.extend(&before);
    bytes.push(0);
    bytes.extend(&after);
    prop_assert_eq!(read(&bytes), None);
    prop_assert_eq!(read(b"%PDF-1.7 text"), None);
}

/// Nothing in a file can end its block and pass for the message around it.
#[tear_pbt::test]
fn a_file_stays_in_its_block(name: String, parts: Vec<(String, u8)>) {
    let text: String = parts
        .iter()
        .map(|(words, ticks)| format!("{words}\n{}\n", "`".repeat(usize::from(ticks % 9))))
        .collect();
    prop_assert!(note(&[]).is_empty());
    let note = note(&[(&name, &text), ("b.css", "a{}")]);
    let (_, file) = note.split_once("\n\nFile ").unwrap();
    let (named, rest) = file.split_once(":\n`").unwrap();
    prop_assert_eq!(serde_json::from_str::<String>(named).unwrap(), name);
    let (ticks, rest) = rest.split_once('\n').unwrap();
    let fence = format!("`{ticks}");
    prop_assert!(fence.len() >= 3 && fence.bytes().all(|b| b == b'`'));
    prop_assert!(!text.contains(&fence));
    let (body, _) = rest
        .split_once(&format!("\n{fence}\n\nFile \"b.css\":"))
        .unwrap();
    prop_assert_eq!(body, text);
}

/// The label of a tile is short enough to show whole.
#[tear_pbt::test]
fn a_kind_fits_its_tile(name: String) {
    let label = kind(&name);
    prop_assert!((1..=6).contains(&label.len()));
    prop_assert_eq!(kind("Card.module.tsx"), "TSX");
    prop_assert_eq!(kind("LICENSE"), "TEXT");
    prop_assert!(room(true) < room(false));
}
