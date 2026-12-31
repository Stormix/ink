use super::{animate, check, layer, only, page, words};
use ink_model::{
    Asset, Batch, Command, Fill, ImageFit, Kind, MaskMode, Term, TextSpan, Theme, ThemedValue,
    Variable, VariableKind,
};
use ink_owner::Owner;
use ink_review::{
    lint,
    repair::{self, Request},
};
use ink_scene::film::{Cancel, checks::Level};
use serde_json::json;
use std::sync::Arc;
use tear_pbt::prelude::*;

fn request<'a>(themes: &'a [Theme]) -> Request<'a> {
    Request {
        target: "words",
        widths: &[],
        themes,
        level: Level::Aa,
        worst_ms: None,
    }
}

#[tear_pbt::test(runs = 4)]
fn mixed_runs_use_their_own_target(bold: bool, aaa: bool) {
    let mut title = words("#FFFFFF");
    title.typography.spans.push(TextSpan {
        start: 6,
        end: 11,
        font_size: Some(20.),
        font_weight: Some(if bold { 700 } else { 400 }),
        ..Default::default()
    });
    let doc = page("#888888", vec![title]);
    let mut options = only("contrast");
    if aaa {
        options.level = Level::Aaa;
    }
    let report = check(&doc, &options);
    prop_assert!(report.skipped.is_empty());
    let readings: Vec<_> = report.contrast.iter().map(|s| s.reading.unwrap()).collect();
    prop_assert!(
        readings
            .iter()
            .any(|r| r.size == 40. && r.needed == options.level.needs(true))
    );
    prop_assert!(
        readings
            .iter()
            .any(|r| r.size == 20. && r.is_bold == bold && r.needed == options.level.needs(bold))
    );
    prop_assert_eq!(report.findings.is_empty(), bold && !aaa);
}

#[tear_pbt::test(runs = 2)]
fn lowest_passing_opacity_is_used_for_each_polarity(white: bool) {
    let ink = if white { "#FFFFFF" } else { "#000000" };
    let doc = Arc::new(page(ink, vec![words(ink)]));
    let proposal = repair::preview(&doc, &request(&[Theme::new()]), &Cancel::default()).unwrap();
    prop_assert_eq!(proposal.black, white);
    prop_assert_eq!(proposal.percent, if white { 50 } else { 40 });
    let mut stale = (*doc).clone();
    stale.nodes.get_mut("screen").unwrap().locked = true;
    prop_assert!(proposal.command(&Arc::new(stale)).is_err());
}

#[tear_pbt::test(runs = 2)]
fn later_failure_is_repaired_once_and_undo_restores_the_design() {
    super::budget::check(u8::arbitrary(), check_repair_and_undo);
}

fn check_repair_and_undo(offset: u8) {
    let mut patch = layer("patch", Kind::Rectangle, [520., 30., 400., 90.], "#FFFFFF");
    patch.fill = Some(Fill::Image {
        asset: "photo".into(),
        fit: ImageFit::Stretch,
    });
    animate(
        &mut patch,
        json!({"ms":1000, "tracks":[{"property":"x","keys":[
            {"at":0,"value":520}, {"at":0.65,"value":520}, {"at":1,"value":40}
        ]}]}),
    );
    let mut title = words("#FFFFFF");
    title
        .design
        .bindings
        .insert("fill".into(), "foreground".into());
    title.typography.spans.push(TextSpan {
        start: 6,
        end: 11,
        font_size: Some(16.),
        ..Default::default()
    });
    let mut wash = layer("wash", Kind::Rectangle, [0., 0., 500., 150.], "#FFFFFF");
    wash.opacity = 0.05;
    let mut doc = page("#111111", vec![patch, title, wash]);
    let photo = page("#FFFFFF", vec![]);
    let data = ink_scene::png(&photo, &ink_scene::resolve(&photo), Some("screen"), 0.1).unwrap();
    doc.assets.insert(
        "photo".into(),
        Asset {
            mime: "image/png".into(),
            data: data.into(),
        },
    );
    let mut foreground = Variable::new(VariableKind::Color, Term::Text("#FFFFFF".into()));
    foreground.values.push(ThemedValue {
        theme: Theme::from([("mode".into(), "dark".into())]),
        value: Term::Text("#E0E0E0".into()),
    });
    doc.design.variables.insert("foreground".into(), foreground);
    doc.design
        .themes
        .insert("mode".into(), vec!["light".into(), "dark".into()]);
    let owner = Owner::new(doc).unwrap();
    let original = owner.snapshot().document;
    let cancel = Cancel::default();
    let roots = ["words".into()];
    let (review, times) = lint::review(&original, &roots, &cancel);
    prop_assert!(
        review
            .findings
            .iter()
            .any(|f| f.rule == "contrast.low" && f.fix.is_none())
    );
    prop_assert!(times["words"] > 600.);
    let before = check(&original, &only("contrast"));
    prop_assert_eq!(before.contrast_at.len(), 24);
    prop_assert!(
        before
            .contrast
            .iter()
            .filter(|s| s.ms == 0.)
            .all(|s| !s.reading.unwrap().is_low())
    );
    let themes = ["light", "dark"].map(|v| Theme::from([("mode".into(), v.into())]));
    let widths = [540. + f32::from(offset % 40), 768.];
    let request = Request {
        widths: &widths,
        worst_ms: Some(times["words"]),
        ..request(&themes)
    };
    let proposal = repair::preview(&original, &request, &cancel).unwrap();
    prop_assert_eq!(proposal.views, 6);
    prop_assert!(
        proposal.black && proposal.before < proposal.needed && proposal.after >= proposal.needed
    );
    prop_assert!(proposal.ms > 600. && !proposal.picture.rgba.is_empty());
    prop_assert_eq!(owner.revision(), original.revision);
    let command = proposal.command(&original).unwrap();
    let Command::Create {
        node,
        parent,
        index,
    } = &command
    else {
        panic!("expected an editable rectangle")
    };
    prop_assert_eq!(parent.as_deref(), Some("screen"));
    prop_assert_eq!(*index, Some(1));
    prop_assert!(node.flow.absolute && node.kind == Kind::Rectangle && !node.locked);
    let backing = node.id.clone();
    owner
        .apply(Batch {
            author: "designer".into(),
            request_id: "add".into(),
            label: "Add backing".into(),
            base_revision: original.revision,
            commands: vec![command],
        })
        .unwrap();
    let changed = owner.snapshot().document;
    proposal.verification().check(&changed, &cancel).unwrap();
    prop_assert!(proposal.command(&changed).is_err());
    prop_assert_eq!(&changed.nodes["screen"].children[1], &backing);
    prop_assert_eq!(&changed.assets, &original.assets);
    prop_assert_eq!(&changed.design, &original.design);
    for id in ["words", "patch", "wash"] {
        prop_assert_eq!(&changed.nodes[id], &original.nodes[id]);
    }
    let report = check(&changed, &only("contrast"));
    prop_assert_eq!(&report.contrast_at, &before.contrast_at);
    prop_assert!(report.skipped.is_empty() && report.findings.is_empty());
    owner.undo("designer", "undo", None, true).unwrap();
    let restored = owner.snapshot().document;
    prop_assert_eq!(&restored.nodes, &original.nodes);
    prop_assert_eq!(&restored.roots, &original.roots);
    prop_assert_eq!(&restored.design, &original.design);
}

#[tear_pbt::test(runs = 2)]
fn unsafe_or_incomplete_views_never_offer_a_backing() {
    super::budget::check(u8::arbitrary(), check_refused_views);
}

fn check_refused_views(shade: u8) {
    let themes = [Theme::new()];
    let request = request(&themes);
    let cancel = Cancel::default();
    let refused = |doc| repair::preview(&Arc::new(doc), &request, &cancel).is_err();
    let mut mask = layer("mask", Kind::Rectangle, [0., 0., 540., 200.], "#FFFFFF");
    mask.appearance.mask = Some(MaskMode::Shape);
    prop_assert!(refused(page("#FFFFFF", vec![mask, words("#FFFFFF")])));
    let mut weak = words("#FFFFFF");
    weak.opacity = 0.2;
    prop_assert!(refused(page("#FFFFFF", vec![weak])));
    let mut button = layer("button", Kind::Rectangle, [45., 45., 60., 40.], "#FFFFFF");
    button.design.interactions =
        serde_json::from_value(json!({"click":{"actions":[{"type":"back"}]}})).unwrap();
    prop_assert!(refused(page("#FFFFFF", vec![button, words("#FFFFFF")])));
    let mut hidden = words("#FFFFFF");
    hidden.opacity = 0.;
    let gap = page("#FFFFFF", vec![hidden]);
    let report = check(&gap, &only("contrast"));
    prop_assert!(!report.skipped.is_empty() && report.contrast[0].reading.is_none());
    prop_assert!(refused(gap));
    let mut moving = words("#FFFFFF");
    animate(
        &mut moving,
        json!({"ms":500,"tracks":[{"property":"x","keys":[
            {"at":0,"value":40},{"at":1,"value":80}
        ]}]}),
    );
    prop_assert!(refused(page("#FFFFFF", vec![moving])));
    let mut master = layer("master", Kind::Frame, [0., 0., 500., 150.], "#FFFFFF");
    master.component = true;
    master.children.push("words".into());
    let mut instance = layer("instance", Kind::Instance, [0., 0., 500., 150.], "#FFFFFF");
    instance.master = Some("master".into());
    instance.locked = true;
    let mut doc = page("#FFFFFF", vec![instance]);
    doc.roots.push("master".into());
    doc.nodes.insert("master".into(), master);
    doc.nodes.insert("words".into(), words(&super::gray(shade)));
    let instance = Request {
        target: "instance/words",
        ..request
    };
    prop_assert!(repair::preview(&Arc::new(doc), &instance, &cancel).is_err());
    cancel.cancel();
    prop_assert!(refused(page("#FFFFFF", vec![words("#FFFFFF")])));
}
