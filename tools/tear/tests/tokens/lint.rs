use ink_model::{
    ColorSpace, Direction, Document, Fill, Kind, Node, Paint, Source, Stroke, Term, Theme,
    ThemedValue, Variable, VariableKind,
};
use ink_owner::Owner;
use ink_review::lint::{Report, tokens};
use tear_pbt::prelude::*;

use super::{apply, hex};

fn mode(value: &str) -> Theme {
    Theme::from([("mode".into(), value.into())])
}

fn color(light: &str, dark: &str) -> Variable {
    let mut variable = Variable::new(VariableKind::Color, Term::Text(light.into()));
    variable.values.push(ThemedValue {
        theme: mode("dark"),
        value: Term::Text(dark.into()),
    });
    variable
}

fn document(literal: &str) -> Document {
    let mut doc = Document::default();
    doc.design
        .themes
        .insert("mode".into(), vec!["light".into(), "dark".into()]);
    doc.design
        .variables
        .insert("ink".into(), color(literal, "#AABBCC"));
    let frame = Node {
        id: "frame".into(),
        kind: Kind::Frame,
        children: vec!["card".into()],
        ..Default::default()
    };
    let card = Node {
        id: "card".into(),
        fill: Some(Fill::Solid {
            color: literal.into(),
        }),
        ..Default::default()
    };
    doc.roots.push(frame.id.clone());
    doc.nodes.insert(frame.id.clone(), frame);
    doc.nodes.insert(card.id.clone(), card);
    doc
}

fn review(doc: &Document) -> Report {
    let mut report = Report::default();
    tokens::check(doc, &[], &mut report);
    report
}

#[tear_pbt::test]
fn shared_light_values_need_a_choice(rgb: [u8; 3], second: bool) {
    let literal = hex(rgb);
    let mut doc = document(&literal);
    let other = color(&format!("{}ff", literal.to_ascii_lowercase()), "#123456");
    doc.design.variables.insert("other".into(), other);
    let report = review(&doc);
    prop_assert_eq!(report.findings.len(), 1);
    prop_assert!(report.findings[0].fix.is_none());
    let choices = tokens::choices(&doc, "card", "fill");
    prop_assert_eq!(choices.len(), 2);
    let choice = &choices[usize::from(second)];
    prop_assert_eq!(choice.preview.len(), 2);
    let dark = choice
        .preview
        .iter()
        .find(|p| p.theme == mode("dark"))
        .unwrap();
    prop_assert_eq!(&dark.before, &Term::Text(literal));
    let expected = if second { "#123456" } else { "#AABBCC" };
    prop_assert_eq!(&dark.after, &Term::Text(expected.into()));
    let commands = tokens::apply(&doc, std::slice::from_ref(choice)).unwrap();
    let owner = Owner::new(doc).unwrap();
    apply(&owner, commands);
    let updated = owner.snapshot().document;
    prop_assert_eq!(
        &updated.nodes["card"].design.bindings["fill"],
        &choice.token
    );
    prop_assert!(review(&updated).findings.is_empty());
}

#[tear_pbt::test]
fn grouped_bindings_recheck_the_preview_and_undo_together(rgb: [u8; 3], gap: u8) {
    let mut doc = document(&hex(rgb));
    let frame = doc.nodes.get_mut("frame").unwrap();
    frame.layout.direction = Direction::Row;
    frame.layout.gap = f32::from(gap) + 1.;
    doc.design.variables.insert(
        "space/s".into(),
        Variable::new(VariableKind::Number, Term::Number(frame.layout.gap)),
    );
    let fixes: Vec<_> = review(&doc)
        .findings
        .into_iter()
        .filter_map(|f| f.fix)
        .collect();
    prop_assert_eq!(fixes.len(), 2);
    let mut stale = doc.clone();
    stale.nodes.get_mut("frame").unwrap().locked = true;
    prop_assert!(tokens::apply(&stale, &fixes).is_err());
    prop_assert!(tokens::choices(&stale, "card", "fill").is_empty());
    stale = doc.clone();
    stale.design.variables.get_mut("ink").unwrap().values[1].value = Term::Text("#332211".into());
    prop_assert!(tokens::apply(&stale, &fixes).is_err());
    let commands = tokens::apply(&doc, &fixes).unwrap();
    let owner = Owner::new(doc.clone()).unwrap();
    apply(&owner, commands);
    let updated = owner.snapshot().document;
    prop_assert_eq!(updated.revision, doc.revision + 1);
    prop_assert!(review(&updated).findings.is_empty());
    owner.undo("designer", "undo", None, true).unwrap();
    let restored = owner.snapshot().document;
    prop_assert_eq!(&restored.nodes, &doc.nodes);
    prop_assert!(tokens::apply(&restored, &fixes).is_err());
}

#[tear_pbt::test]
fn near_colors_and_off_scale_spacing_stay_advisory(offset: u8, translucent: bool) {
    let mut doc = document(if translucent { "#78787880" } else { "#787878" });
    doc.design
        .variables
        .insert("ink".into(), color("#797979", "#212121"));
    let frame = doc.nodes.get_mut("frame").unwrap();
    frame.layout.direction = Direction::Column;
    let delta = 1. + f32::from(offset);
    frame.layout.padding = [8. + delta; 4];
    let number = Variable::new(VariableKind::Number, Term::Number(8.));
    doc.design.variables.insert("radius".into(), number.clone());
    let without_scale = review(&doc);
    prop_assert!(
        without_scale
            .coverage
            .iter()
            .any(|entry| entry.check == "spacing_off_scale" && entry.skipped.is_some())
    );
    doc.design.variables.insert("space/medium".into(), number);
    let report = review(&doc);
    let spacing = report
        .findings
        .iter()
        .find(|f| f.rule == "spacing_off_scale")
        .unwrap();
    prop_assert_eq!(spacing.magnitude, delta);
    prop_assert_eq!(spacing.property.as_str(), "layout.padding");
    prop_assert_eq!(
        report.findings.iter().any(|f| f.rule == "token_near"),
        !translucent
    );
    prop_assert!(report.findings.iter().all(|f| f.fix.is_none()));
    prop_assert!(tokens::choices(&doc, "card", "fill").is_empty());
}

#[tear_pbt::test]
fn inventory_preserves_slots_ancestors_and_aliases(rgb: [u8; 3], locked: bool) {
    let literal = hex(rgb);
    let mut doc = document(&literal);
    doc.design.variables.insert(
        "alias".into(),
        Variable::new(VariableKind::Color, Term::alias("ink")),
    );
    doc.design
        .themes
        .insert("size".into(), vec!["small".into(), "large".into()]);
    let parent = doc.nodes.get_mut("frame").unwrap();
    parent.design.theme = mode("dark");
    parent.locked = locked;
    let card = doc.nodes.get_mut("card").unwrap();
    card.appearance.color_space = Some(ColorSpace::DisplayP3);
    card.stroke = Some(Stroke {
        color: literal.clone(),
        width: 1.,
    });
    card.appearance.stroke.base.opacity = 0.5;
    card.appearance.fills.push(Paint {
        source: Source::Solid { color: literal },
        ..Default::default()
    });
    let path = "appearance.fills.0.source.color";
    card.design.bindings.insert(path.into(), "alias".into());
    let paints = tokens::paints(&doc, &["frame".into(), "card".into()]);
    prop_assert_eq!(paints.len(), 3);
    prop_assert!(
        paints
            .iter()
            .all(|paint| paint.editable != locked
                && paint.color_space == Some(ColorSpace::DisplayP3))
    );
    prop_assert_eq!(paints[0].binding.as_ref(), None);
    prop_assert_eq!(paints[1].binding.as_deref(), Some("alias"));
    prop_assert_eq!(paints[1].color.as_str(), "#AABBCC");
    prop_assert_eq!(paints[1].property.as_str(), path);
    prop_assert_eq!(paints[1].index, 1);
    prop_assert!(paints[2].stroke);
    prop_assert_eq!(paints[2].opacity, 0.5);
    let themes = tokens::themes(&doc, "card").unwrap();
    prop_assert_eq!(themes.len(), 2);
    prop_assert!(themes.iter().all(|theme| theme["mode"] == "dark"));
}

#[tear_pbt::test]
fn component_bindings_respect_local_values(bind_local: bool, reverse: bool) {
    let mut doc = document("#445566");
    doc.nodes.get_mut("frame").unwrap().component = true;
    let mut instance = Node {
        id: "copy".into(),
        kind: Kind::Instance,
        master: Some("frame".into()),
        ..Default::default()
    };
    let patch = serde_json::json!({"fill": {"type": "solid", "color": "#445566"}});
    instance
        .overrides
        .insert("card".into(), patch.as_object().unwrap().clone());
    doc.roots.push(instance.id.clone());
    doc.nodes.insert(instance.id.clone(), instance);
    let mut local = Report::default();
    tokens::check(&doc, &["copy".into()], &mut local);
    prop_assert_eq!(local.findings.len(), 1);
    prop_assert_eq!(local.findings[0].id.as_str(), "copy/card");
    let mut fixes: Vec<_> = review(&doc)
        .findings
        .into_iter()
        .filter_map(|f| f.fix)
        .collect();
    prop_assert_eq!(fixes.len(), 2);
    if !bind_local {
        fixes.retain(|fix| fix.id == "card");
    }
    if reverse {
        fixes.reverse();
    }
    let commands = tokens::apply(&doc, &fixes).unwrap();
    let owner = Owner::new(doc).unwrap();
    apply(&owner, commands);
    let mut after = owner.snapshot().document.as_ref().clone();
    after.design.theme = mode("dark");
    let shown = after.expanded().unwrap();
    let expected = if bind_local { "#AABBCC" } else { "#445566" };
    let fill = |color: &str| {
        Some(Fill::Solid {
            color: color.into(),
        })
    };
    prop_assert_eq!(&shown.nodes["copy/card"].fill, &fill(expected));
    prop_assert_eq!(&shown.nodes["card"].fill, &fill("#AABBCC"));
}

#[tear_pbt::test]
fn incomplete_or_invalid_previews_never_offer_a_binding(large: bool) {
    let mut doc = document("#112233");
    let frame = doc.nodes.get_mut("frame").unwrap();
    frame.layout.direction = Direction::Row;
    frame.layout.padding = [8.; 4];
    let mut variable = Variable::new(VariableKind::Number, Term::Number(8.));
    if large {
        doc.design
            .themes
            .insert("size".into(), (0..129).map(|i| i.to_string()).collect());
    } else {
        variable.values.push(ThemedValue {
            theme: mode("dark"),
            value: Term::Number(-1.),
        });
    }
    doc.design.variables.insert("space/s".into(), variable);
    let report = review(&doc);
    let padding = report
        .findings
        .iter()
        .find(|f| f.property == "layout.padding")
        .unwrap();
    prop_assert!(padding.fix.is_none());
    prop_assert!(
        report
            .coverage
            .iter()
            .any(|entry| entry.check == "token_preview" && entry.skipped.is_some())
    );
    prop_assert!(tokens::choices(&doc, "frame", "layout.padding").is_empty());
}
