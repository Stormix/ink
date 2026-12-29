use std::sync::Arc;

use ink_model::{
    Document, Fill, Kind, MaskMode, Node, Presence, Term, Theme, ThemedValue, Variable,
    VariableKind,
};
use ink_review::{
    lint::tokens::paints,
    responsive::{compare, vision::Vision},
};
use ink_scene::{ImageFormat, picture, png, resolve, screenshot};
use tear_pbt::prelude::*;

use super::document;

fn mode(name: &str) -> Theme {
    Theme::from([("mode".into(), name.into())])
}

fn statuses() -> Document {
    let frame = Node {
        id: "f".into(),
        kind: Kind::Frame,
        width: 390.,
        height: 56.,
        ..Default::default()
    };
    let status = |id: &str, x| {
        let mut node = Node {
            id: id.into(),
            name: id.into(),
            x,
            y: 16.,
            width: 180.,
            height: 24.,
            ..Default::default()
        };
        node.design.bindings.insert("fill".into(), id.into());
        node
    };
    let mut doc = document(frame, vec![status("failed", 0.), status("ready", 194.)]);
    doc.design
        .themes
        .insert("mode".into(), vec!["light".into(), "dark".into()]);
    for (id, light, dark) in [
        ("failed", "#EB3941", "#EB3941"),
        ("ready", "#2054DB", "#05A72E"),
    ] {
        let mut color = Variable::new(VariableKind::Color, Term::Text(light.into()));
        color.values.push(ThemedValue {
            theme: mode("dark"),
            value: Term::Text(dark.into()),
        });
        doc.design.variables.insert(id.into(), color);
    }
    doc
}

#[tear_pbt::test(runs = 1)]
fn only_simulated_dark_statuses_converge(_once: u8) {
    let doc = statuses();
    let paints = paints(&doc, &doc.roots);
    prop_assert_eq!(paints.len(), 2);
    for view in [
        Vision::Original,
        Vision::Protanopia,
        Vision::Deuteranopia,
        Vision::Tritanopia,
    ] {
        let cells = compare(
            &doc,
            "f",
            &[390., 768.],
            &[mode("light"), mode("dark")],
            |_| 1.,
            |copy, scene, area, scale| {
                let pair = view.pair(copy, [&paints[0], &paints[1]], [1.; 3]).unwrap();
                Ok((pair, view.raster(copy, scene, area, scale)?))
            },
        )
        .unwrap();
        prop_assert_eq!(cells.len(), 4);
        for cell in cells {
            let (pair, pixels) = cell.result.unwrap().image;
            let close = view == Vision::Deuteranopia && cell.theme == mode("dark");
            prop_assert_eq!(pair.close(), close);
            if close {
                prop_assert_eq!(pair.colors, [[155, 140, 59]; 2]);
                prop_assert_eq!(pair.distance, 0.);
            }
            for (i, x) in [4, 198].into_iter().enumerate() {
                let offset = (cell.width as usize * 18 + x) * 4;
                prop_assert_eq!(&pixels[offset..offset + 3], &pair.colors[i]);
            }
        }
    }
}

#[tear_pbt::test(runs = 4)]
fn preview_respects_mask_and_composited_alpha(opacity: u8) {
    let mut doc = statuses();
    let mask = doc.nodes.get_mut("failed").unwrap();
    mask.appearance.mask = Some(MaskMode::Transparency);
    mask.opacity = f32::from(opacity.clamp(16, 240)) / 255.;
    let ready = doc.nodes.get_mut("ready").unwrap();
    ready.x = 50.;
    ready.appearance.fill.opacity = 0.5;
    let paints = paints(&doc, &doc.roots);
    let cells = compare(
        &doc,
        "f",
        &[390.],
        &[mode("dark")],
        |_| 1.,
        |copy, scene, area, scale| {
            let view = Vision::Deuteranopia;
            let pair = view.pair(copy, [&paints[0], &paints[1]], [1.; 3]).unwrap();
            let original = ink_scene::raster(copy, scene, area, scale)?;
            Ok((pair, original, view.raster(copy, scene, area, scale)?))
        },
    )
    .unwrap();
    let (pair, original, simulated) = cells.into_iter().next().unwrap().result.unwrap().image;
    prop_assert_eq!(pair.colors[1], [205, 198, 157]);
    prop_assert!(
        simulated
            .iter()
            .skip(3)
            .step_by(4)
            .eq(original.iter().skip(3).step_by(4))
    );
    let at = |x: usize| (20 * 390 + x) * 4;
    prop_assert_eq!(simulated[at(200) + 3], 0);
    prop_assert!((1..128).contains(&simulated[at(80) + 3]));
    prop_assert_ne!(
        &simulated[at(80)..at(80) + 3],
        &original[at(80)..at(80) + 3]
    );
}

#[tear_pbt::test(runs = 1)]
fn switching_views_preserves_review_and_design(_once: u8) {
    let mut doc = statuses();
    let caption = Node {
        id: "label".into(),
        kind: Kind::Text,
        x: 8.,
        y: 16.,
        width: 100.,
        height: 24.,
        text: "Failed".into(),
        fill: Some(Fill::Solid {
            color: "#EB3941".into(),
        }),
        ..Default::default()
    };
    doc.nodes
        .get_mut("f")
        .unwrap()
        .children
        .push(caption.id.clone());
    doc.nodes.insert(caption.id.clone(), caption);
    let owner = ink_owner::Owner::new(doc).unwrap();
    let designer = Presence {
        human: true,
        session: "designer".into(),
        selection: vec!["f".into()],
        ..Default::default()
    };
    owner.present(designer.clone());
    let snapshot = owner.snapshot();
    let clean = |doc: &Document| {
        let scene = resolve(doc);
        (
            png(doc, &scene, Some("f"), 1.).unwrap(),
            screenshot::freeze(
                &scene,
                "f",
                &screenshot::Settings {
                    scale: Some(1.),
                    ..Default::default()
                },
            )
            .unwrap()
            .1,
            picture(&scene, &[], ImageFormat::Png, 1.).unwrap().bytes,
        )
    };
    let before = clean(&snapshot.document);
    let review = |view: Vision| {
        let cells = compare(
            &snapshot.document,
            "f",
            &[390.],
            &[mode("dark")],
            |_| 1.,
            |copy, scene, area, scale| view.raster(copy, scene, area, scale),
        )
        .unwrap();
        cells.into_iter().next().unwrap().result.unwrap()
    };
    let original = review(Vision::Original);
    prop_assert!(
        original
            .report
            .findings
            .iter()
            .any(|f| f.rule == "contrast.low")
    );
    for view in [Vision::Protanopia, Vision::Deuteranopia, Vision::Tritanopia] {
        let preview = review(view);
        prop_assert_ne!(&preview.image, &original.image);
        prop_assert_eq!(&preview.report, &original.report);
    }
    prop_assert_eq!(&review(Vision::Original).image, &original.image);
    let after = owner.snapshot();
    prop_assert_eq!(clean(&after.document), before);
    prop_assert_eq!(&after.document, &snapshot.document);
    prop_assert!(Arc::ptr_eq(&after.history, &snapshot.history));
    prop_assert!(after.presence.contains(&designer));
}
