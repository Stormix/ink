//! Video fills keep their file and show a poster until a frame arrives.

use std::sync::Arc;

use ink_model::{
    Appearance, Asset, Document, Fill, ImageFit, Kind, Node, Paint, Source, video_mime,
};
use ink_scene::{Image, resolve, still};
use serde_json::json;
use tear_pbt::prelude::*;

/// Enough of a file to recognize. Nothing here decodes it.
const MP4: &[u8] = b"\0\0\0\x18ftypisom\0\0\0\0isommp42";

fn asset(mime: &str, data: &[u8]) -> Asset {
    Asset {
        mime: mime.into(),
        data: data.into(),
    }
}

fn plain(color: [u8; 3]) -> Vec<u8> {
    let [r, g, b] = color;
    [r, g, b, 255].repeat(16)
}

fn film(poster: Option<Asset>) -> Document {
    let mut doc = Document::default();
    doc.assets.insert("clip".into(), asset("video/mp4", MP4));
    let source = Source::Image {
        asset: "clip".into(),
        fit: ImageFit::Cover,
        crop: None,
        link: None,
        poster: poster.as_ref().map(|_| "still".into()),
    };
    doc.assets
        .extend(poster.map(|poster| ("still".to_owned(), poster)));
    let node = Node {
        id: "film".into(),
        name: "Film".into(),
        kind: Kind::Rectangle,
        page_id: doc.pages[0].id.clone(),
        width: 4.,
        height: 4.,
        fill: None,
        appearance: Appearance {
            fills: vec![Paint {
                source,
                ..Paint::default()
            }],
            ..Appearance::default()
        },
        ..Node::default()
    };
    doc.roots.push(node.id.clone());
    doc.nodes.insert(node.id.clone(), node);
    doc
}

fn middle(scene: &ink_scene::Scene) -> [u8; 3] {
    let bytes = ink_scene::tile(scene, 1., [1, 1], [1, 1]).unwrap().unwrap();
    [bytes[0], bytes[1], bytes[2]]
}

#[tear_pbt::test]
fn frames_replace_the_poster_only_while_playing(before: [u8; 3], during: [u8; 3]) {
    let poster = still(4, 4, &plain(before)).unwrap();
    let doc = film(Some(poster));
    prop_assert!(doc.validate().is_ok());

    let rest = resolve(&doc);
    prop_assert_eq!(rest.videos(), ["clip".to_owned()]);
    prop_assert!(rest.has_motion() && rest.is_moving(1e9));
    let shown = middle(&rest);
    for (seen, wanted) in shown.iter().zip(before) {
        // JPEG rounds colors.
        prop_assert!(seen.abs_diff(wanted) <= 12);
    }

    let mut playing = rest.at(100.);
    let frame = Arc::new(Image::from_rgba(4, 4, plain(during)).unwrap());
    playing.set_frame("clip", frame.clone());
    prop_assert_eq!(middle(&playing), during);
    prop_assert_eq!(playing.damage(&rest).map(|areas| areas.len()), Some(1));
    let mut held = rest.at(110.);
    held.set_frame("clip", frame);
    prop_assert_eq!(held.damage(&playing).map(|areas| areas.len()), Some(0));
    prop_assert_eq!(middle(&rest), shown);

    let saved = serde_json::to_string(&doc).unwrap();
    prop_assert_eq!(serde_json::from_str::<Document>(&saved).unwrap(), doc);
}

#[test]
fn only_videos_are_accepted_as_videos() {
    assert_eq!(video_mime(MP4), Some("video/mp4"));
    assert_eq!(video_mime(b"\0\0\0\x14ftypqt  "), Some("video/quicktime"));
    assert_eq!(video_mime(&[0x1a, 0x45, 0xdf, 0xa3]), Some("video/webm"));
    assert_eq!(video_mime(b"\0\0\0\x18ftypheic"), None);
    assert_eq!(video_mime(b"\0\0"), None);

    assert!(film(None).validate().is_ok());
    let mut wrong = film(None);
    wrong
        .assets
        .insert("clip".into(), asset("video/mp4", b"no"));
    assert!(wrong.validate().is_err());
    let video = asset("video/mp4", MP4);
    assert!(film(Some(video)).validate().is_err());
    // Documents from before videos read and write the same.
    let source = json!({"type": "image", "asset": "a", "fit": "cover", "crop": null, "link": null});
    let read: Source = serde_json::from_value(source.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), source);
}

#[test]
fn pen_keeps_the_video_on_import_and_the_still_on_export() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("clip.mp4"), MP4).unwrap();
    let poster = still(4, 4, &plain([200, 40, 40])).unwrap();
    std::fs::write(folder.path().join("still.jpg"), &poster.data).unwrap();
    let read = |fill: serde_json::Value| {
        let file = json!({"version": ink_pen::SCHEMA, "children": [
            {"type": "rectangle", "id": "film", "width": 4, "height": 4, "fill": fill}
        ]});
        let bytes = file.to_string();
        ink_pen::read_pen(bytes.as_bytes(), "Film", Some(folder.path())).unwrap()
    };
    let parts = |doc: &Document| match &doc.nodes["film"].appearance.fills[0].source {
        Source::Image {
            asset,
            poster: Some(poster),
            ..
        } => (asset.clone(), poster.clone()),
        other => panic!("not a video: {other:?}"),
    };

    let (doc, _) = read(json!({"type": "image", "url": "clip.mp4", "mode": "cover"}));
    let (clip, stand_in) = parts(&doc);
    assert_eq!(&doc.assets[&clip].data[..], MP4);
    assert_eq!(stand_in, ink_pen::poster_id(&clip));
    assert!(ink_pen::is_placeholder(&doc.assets[&stand_in]));

    let (doc, _) = read(json!({"type": "video", "url": "clip.mp4", "poster": "still.jpg"}));
    assert_eq!(doc.assets[&parts(&doc).1], poster);
    let path = folder.path().join("copy.pen");
    let notes = ink_pen::export(&doc, &path).unwrap();
    assert!(notes.iter().any(|note| note.contains("no video fills")));
    let (copy, _) = ink_pen::import(&path).unwrap();
    let Some(Fill::Image { asset, .. }) = &copy.nodes["film"].fill else {
        panic!("the still became {:?}", copy.nodes["film"].fill);
    };
    assert_eq!(copy.assets[asset], poster);
}

#[test]
fn exports_hold_the_poster() {
    let poster = still(4, 4, &plain([200, 40, 40])).unwrap();
    let doc = film(Some(poster));
    let scene = resolve(&doc);
    let svg = ink_scene::svg(&doc, &scene, None).unwrap();
    let html = ink_scene::html(&doc, &scene, &[]).unwrap();
    for markup in [&svg, &html.markup] {
        assert!(markup.contains("data:image/jpeg;base64,"));
        assert!(!markup.contains("data:video/"));
    }
}
