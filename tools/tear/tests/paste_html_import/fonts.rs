use ink_agent::web::{canvas, paste};
use ink_engine::Engine;
use ink_model::{Batch, Document};
use ink_owner::Owner;
use ink_scene::{
    export, resolve,
    text::{Fonts, decode_font},
};
use std::{io::ErrorKind, net::TcpListener, sync::atomic::AtomicBool};

const ALIAS: &str = "Ink Local Mono";
const MONO: &[u8] = include_bytes!("../../../../apps/web/public/fonts/geist-mono-normal.woff2");

fn destination() -> Document {
    let (asset, mut faces) = decode_font(MONO.to_vec()).unwrap();
    let mut doc = Document::default();
    // Keep this test independent of any system copy of Geist Mono.
    faces[0].family = ALIAS.into();
    faces[0].asset = "mono".into();
    faces[0].file = "Local.woff2".into();
    doc.fonts = faces;
    doc.assets.insert("mono".into(), asset);
    doc
}

fn preview(doc: &Document, body: &str) -> canvas::Edit {
    let trap = TcpListener::bind("127.0.0.1:0").unwrap();
    trap.set_nonblocking(true).unwrap();
    let address = trap.local_addr().unwrap();
    let html = format!(
        r#"
        <style>
        @font-face {{ font-family: "{ALIAS}"; src: url(http://{address}/font), url(file:///missing.woff2) }}
        main {{ width:180px; font:400 20px/30px "{ALIAS}",Arial,sans-serif }}
        </style>
        <main>{body}</main>
    "#
    );
    let edit = paste::preview(
        canvas::installed().expect("Paste HTML needs Chrome or Edge"),
        &html,
        [480, 640],
        &doc.pages[0].id,
        doc.revision,
        Some(doc),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(trap.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert!(
        !edit.report["blocked_resources"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    edit
}

#[test]
fn chromium_wraps_with_the_destination_face_before_import() {
    let doc = destination();
    let body = "<div>iiiiiiii iiii iiiiiiii iiii</div><div>plain <strong>bold</strong></div>";
    let previewed = preview(&doc, body);
    let runs = previewed.report["font_runs"].as_array().unwrap();
    assert_eq!(runs[0]["lines"], 2);
    assert_eq!(runs[0]["fonts"][0]["familyName"], "Geist Mono");
    assert_eq!(runs[0]["fonts"][0]["isCustomFont"], true);
    assert!(
        runs.iter()
            .any(|r| r["weight"] == 700 && r["fallback"] == false)
    );
    assert!(
        previewed.report["missing_fonts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(previewed.report["size"]["height"].as_f64(), Some(90.));
    let edit = previewed.finalize(&doc.design.variables);
    let mut engine = Engine::new(doc.clone()).unwrap();
    engine
        .apply(Batch {
            author: "human".into(),
            request_id: "paste".into(),
            label: edit.label,
            base_revision: doc.revision,
            commands: edit.commands,
        })
        .unwrap();
    let imported = engine.document();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("offline.ink");
    Owner::new(imported.clone())
        .unwrap()
        .save_as(&path)
        .unwrap();
    let reopened = Owner::open(&path).unwrap().snapshot().document;
    let render = |design: &Document| {
        let scene = resolve(design);
        let text = design
            .nodes
            .values()
            .find(|node| node.text == "iiiiiiii iiii iiiiiiii iiii")
            .unwrap();
        assert_eq!(text.family(), Some(ALIAS));
        assert_eq!((text.width, text.height), (180., 60.));
        let item = scene.get(&text.id).unwrap();
        assert_eq!(item.text.as_ref().unwrap().lines.len(), 2);
        let carets = Fonts::of(design).carets(text, item.local).unwrap();
        assert!(carets.at(0, 20.).y < carets.at(text.text.len(), 20.).y);
        assert!(design.nodes.values().any(|node| {
            node.text == "plain bold"
                && node
                    .typography
                    .spans
                    .iter()
                    .any(|span| span.font_weight == Some(700))
        }));
        export::portable_svg(design, &scene, &[], Default::default())
            .unwrap()
            .markup
    };
    let svg = render(imported);
    assert_eq!(svg, render(&reopened));
    let (outlines, _) = ink_pen::svg::import(&svg, "Offline", None).unwrap();
    assert!(
        outlines
            .nodes
            .values()
            .any(|node| node.kind == ink_model::Kind::Path)
    );
    engine.undo("human", "undo-paste", None, true).unwrap();
    assert_eq!(engine.document().fonts, doc.fonts);
    let mut removed = doc;
    removed.fonts.clear();
    let fresh = preview(&removed, body);
    assert_eq!(fresh.report["font_runs"][0]["lines"], 1);
    assert_eq!(
        fresh.report["font_runs"][0]["fonts"][0]["isCustomFont"],
        false
    );
    assert_eq!(fresh.report["size"]["height"].as_f64(), Some(60.));
    assert!(
        fresh.report["missing_fonts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == ALIAS)
    );
}

#[test]
fn missing_glyphs_and_weights_survive_a_family_match() {
    let doc = destination();
    let edit = preview(
        &doc,
        r#"<div>plain</div><div>abc 🚀</div><div style="font-weight:950">heavy</div><i>italic</i>"#,
    );
    let runs = edit.report["font_runs"].as_array().unwrap();
    assert_eq!(runs[0]["fallback"], false);
    assert_eq!(runs[1]["fallback"], true);
    assert!(
        runs[1]["fonts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|font| font["isCustomFont"] == false)
    );
    assert!(
        runs.iter()
            .any(|run| run["weight"] == 950 && run["fallback"] == true)
    );
    assert!(
        runs.iter()
            .any(|run| run["style"] == "italic" && run["fallback"] == true)
    );
    assert!(
        edit.report["missing_fonts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == ALIAS)
    );
}
