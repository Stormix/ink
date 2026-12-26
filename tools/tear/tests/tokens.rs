use std::{collections::BTreeSet, fs, path::PathBuf};

use ink_model::{
    Batch, Command, DesignSystem, Document, Node, Term, Variable, VariableKind, design::tokens,
    set_design,
};
use ink_owner::{
    Owner,
    token_sync::{self, Action, Baseline, Conflicts, Variables},
};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const ACCENT: &str = "input/dark/accent";
const RADIUS: &str = "input/radius";
const DERIVED: &str = "editor/color/bg_accent";
const LINK: &str = "input/link";

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn code(color: &str, radius: f32) -> String {
    json!({
        "$extensions": {"ink": {"version": 1}},
        "input": {
            "dark": {"accent": {"$type": "color", "$value": color}},
            "radius": {"$type": "dimension", "$value": {"value": radius, "unit": "px"}},
            "link": {"$type": "color", "$value": "{input.dark.accent}"},
            "opacity": {"$type": "number", "$value": 0.047}
        }
    })
    .to_string()
}

// The owner is independent of Rune. Give it a computed role whose expected value is known.
fn resolve(source: &str) -> Variables {
    let import = tokens::import(&DesignSystem::default(), source).unwrap();
    assert!(import.notes.is_empty(), "{:?}", import.notes);
    let mut vars = import.variables;
    vars.insert(DERIVED.into(), vars[ACCENT].clone());
    vars
}

fn apply(owner: &Owner, commands: Vec<Command>) {
    owner
        .apply(Batch {
            author: "designer".into(),
            request_id: format!("edit-{}", owner.revision()),
            label: "Edit library".into(),
            base_revision: owner.revision(),
            commands,
        })
        .unwrap();
}

fn edit(owner: &Owner, name: &str, value: Term) {
    let mut var = owner.snapshot().document.design.variables[name].clone();
    var.values[0].value = value;
    apply(owner, vec![set_design(json!({"variables": {(name): var}}))]);
}

struct Pair {
    library: PathBuf,
    tokens: PathBuf,
    baseline: PathBuf,
    _folder: tempfile::TempDir,
}

impl Pair {
    fn new(color: &str, radius: f32) -> (Self, Owner) {
        let folder = tempfile::tempdir().unwrap();
        let files = Self {
            library: folder.path().join("Ink UI.ink"),
            tokens: folder.path().join("ink-ui.tokens.json"),
            baseline: folder.path().join("ink-ui.sync.json"),
            _folder: folder,
        };
        let source = code(color, radius);
        fs::write(&files.tokens, &source).unwrap();
        let mut doc = Document::default();
        doc.design.variables = resolve(&source);
        doc.design.variables.insert(
            "local/width".into(),
            Variable::new(VariableKind::Number, Term::Number(120.)),
        );
        let mut layer = Node {
            id: "card".into(),
            name: "Keep me".into(),
            ..Default::default()
        };
        for (path, name) in [
            ("fill", ACCENT),
            ("radius", RADIUS),
            ("width", "local/width"),
        ] {
            layer.design.bindings.insert(path.into(), name.into());
        }
        doc.roots.push(layer.id.clone());
        doc.nodes.insert(layer.id.clone(), layer);
        let owner = Owner::new(doc).unwrap();
        owner.save_as(&files.library).unwrap();
        files.run(Action::Initialize(&owner)).unwrap();
        (files, owner)
    }

    fn run(&self, action: Action<'_>) -> Result<Vec<String>, String> {
        token_sync::run(action, &self.tokens, &self.baseline, |s| Ok(resolve(s)))
            .map_err(|error| format!("{error:#}"))
    }

    fn bytes(&self) -> [Vec<u8>; 3] {
        [&self.tokens, &self.library, &self.baseline].map(|p| fs::read(p).unwrap())
    }
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Interrupted {
    Never,
    AfterCode,
    AfterLibrary,
}

#[tear_pbt::test]
fn independent_edits_converge_after_a_restart(
    rgb: [u8; 3],
    radius: u8,
    color_in_ink: bool,
    rename: bool,
    interrupted: Interrupted,
) {
    let [r, g, b] = rgb;
    let color = hex(rgb);
    let new_color = hex([r ^ 1, g, b]);
    let radius = f32::from(radius) / 8.;
    let new_radius = radius + 0.125;
    let (pair, owner) = Pair::new(&color, radius);
    let name = if rename {
        let commands = owner
            .snapshot()
            .document
            .rename_variable(ACCENT, "brand")
            .unwrap();
        apply(&owner, commands);
        "brand"
    } else {
        ACCENT
    };
    let source = if color_in_ink {
        edit(&owner, name, Term::Text(new_color.clone()));
        code(&color, new_radius)
    } else {
        edit(&owner, RADIUS, Term::Number(new_radius));
        code(&new_color, radius)
    };
    owner.save().unwrap();
    fs::write(&pair.tokens, &source).unwrap();
    let before = pair.bytes();
    let doc = owner.snapshot().document;
    prop_assert!(pair.run(Action::Check(&doc)).is_err());
    prop_assert_eq!(pair.bytes(), before);
    let base: Baseline = serde_json::from_slice(&before[2]).unwrap();
    let plan = token_sync::plan(&doc, &source, Some(&base), |s| Ok(resolve(s))).unwrap();
    prop_assert!(plan.patch.contains_key(DERIVED));
    prop_assert!(
        plan.patch
            .contains_key(if color_in_ink { RADIUS } else { name })
    );
    prop_assert_eq!(plan.patch.len(), 2);

    match interrupted {
        Interrupted::Never => {}
        Interrupted::AfterCode => fs::write(&pair.tokens, plan.source.unwrap()).unwrap(),
        Interrupted::AfterLibrary => {
            pair.run(Action::Sync(&owner)).unwrap();
            fs::write(&pair.baseline, &before[2]).unwrap();
        }
    }
    drop(owner);
    let owner = Owner::open(&pair.library).unwrap();
    pair.run(Action::Sync(&owner)).unwrap();
    let after = owner.snapshot().document;
    let vars = &after.design.variables;
    prop_assert_eq!(&after.nodes, &doc.nodes);
    prop_assert_eq!(after.nodes["card"].design.bindings["fill"].as_str(), name);
    prop_assert_eq!(&vars["local/width"], &doc.design.variables["local/width"]);
    prop_assert_eq!(&vars[LINK].values[0].value, &Term::alias(name));
    prop_assert_eq!(&vars[name].values[0].value, &Term::Text(new_color.clone()));
    prop_assert_eq!(
        &vars[DERIVED].values[0].value,
        &Term::Text(new_color.clone())
    );
    prop_assert_eq!(&vars[RADIUS].values[0].value, &Term::Number(new_radius));
    let bytes = pair.bytes();
    let written: Value = serde_json::from_slice(&bytes[0]).unwrap();
    prop_assert_eq!(&written["input"]["radius"]["$value"]["unit"], "px");
    prop_assert_eq!(&written["input"]["link"]["$value"], "{input.dark.accent}");
    prop_assert_eq!(&written["input"]["opacity"]["$value"], &json!(0.047));
    let expected = resolve(&code(&new_color, new_radius));
    prop_assert_eq!(resolve(std::str::from_utf8(&bytes[0]).unwrap()), expected);
    prop_assert!(pair.run(Action::Check(&after)).unwrap().is_empty());
    prop_assert!(pair.run(Action::Sync(&owner)).unwrap().is_empty());
    prop_assert_eq!(pair.bytes(), bytes);
    prop_assert_eq!(owner.revision(), after.revision);
}

#[tear_pbt::test]
fn computed_edits_leave_all_files_untouched(rgb: [u8; 3]) {
    let [r, g, b] = rgb;
    let color = hex(rgb);
    let code_color = hex([r ^ 1, g, b]);
    let ink_color = hex([r, g ^ 1, b]);
    let (pair, owner) = Pair::new(&color, 4.);
    edit(&owner, DERIVED, Term::Text(ink_color));
    edit(&owner, RADIUS, Term::Number(17.25));
    owner.save().unwrap();
    fs::write(&pair.tokens, code(&code_color, 4.)).unwrap();

    let before = pair.bytes();
    let doc = owner.snapshot().document;
    for action in [Action::Check(&doc), Action::Sync(&owner)] {
        let error = pair.run(action).unwrap_err();
        prop_assert!(error.contains(DERIVED) && error.contains("computed"));
        prop_assert_eq!(pair.bytes(), before);
        prop_assert_eq!(&owner.snapshot().document, &doc);
    }
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum ChangedSinceReview {
    Neither,
    Code,
    Ink,
    Converged,
}

#[tear_pbt::test]
fn choices_apply_only_to_the_values_reviewed(
    rgb: [u8; 3],
    radius: u8,
    keep_color: bool,
    changed: ChangedSinceReview,
) {
    let [r, g, b] = rgb;
    let color = hex(rgb);
    let code_color = hex([r ^ 1, g, b]);
    let ink_color = hex([r, g ^ 1, b]);
    let radius = f32::from(radius) / 8.;
    let code_radius = radius + 1.;
    let ink_radius = radius + 2.;
    let (pair, owner) = Pair::new(&color, radius);
    let original = owner.snapshot().document;
    edit(&owner, ACCENT, Term::Text(ink_color.clone()));
    edit(&owner, RADIUS, Term::Number(ink_radius));
    owner.save().unwrap();
    let source = code(&code_color, code_radius);
    fs::write(&pair.tokens, &source).unwrap();
    let before = pair.bytes();
    let doc = owner.snapshot().document;
    prop_assert!(pair.run(Action::Check(&doc)).is_err());
    let error = token_sync::run(Action::Sync(&owner), &pair.tokens, &pair.baseline, |s| {
        Ok(resolve(s))
    })
    .unwrap_err();
    let conflicts = error.downcast_ref::<Conflicts>().unwrap();
    prop_assert_eq!(conflicts.0.len(), 2);
    let from_code = resolve(&source);
    for id in [ACCENT, RADIUS] {
        let conflict = conflicts.0.iter().find(|c| c.id == id).unwrap();
        prop_assert_eq!(conflict.base, original.design.variables[id].values);
        prop_assert_eq!(conflict.code, from_code[id].values);
        prop_assert_eq!(conflict.ink, doc.design.variables[id].values);
    }
    prop_assert_eq!(pair.bytes(), before);
    prop_assert_eq!(&owner.snapshot().document, &doc);

    let keep = BTreeSet::from([if keep_color {
        ACCENT.to_owned()
    } else {
        RADIUS.to_owned()
    }]);
    match changed {
        ChangedSinceReview::Neither => {}
        ChangedSinceReview::Code => {
            fs::write(&pair.tokens, code(&hex([r, g, b ^ 1]), code_radius)).unwrap();
        }
        ChangedSinceReview::Ink => {
            edit(&owner, RADIUS, Term::Number(radius + 3.));
            owner.save().unwrap();
        }
        ChangedSinceReview::Converged => {
            fs::write(&pair.tokens, code(&ink_color, ink_radius)).unwrap();
        }
    }
    let reviewed = pair.bytes();
    let revision = owner.revision();
    let result = pair.run(Action::Resolve(&owner, conflicts, &keep));
    if matches!(changed, ChangedSinceReview::Neither) {
        prop_assert!(!result.unwrap().is_empty());
        let (expected_color, expected_radius) = if keep_color {
            (&ink_color, code_radius)
        } else {
            (&code_color, ink_radius)
        };
        let expected = resolve(&code(expected_color, expected_radius));
        let actual = resolve(&fs::read_to_string(&pair.tokens).unwrap());
        prop_assert_eq!(actual, expected);
        let updated = owner.snapshot().document;
        for (id, variable) in expected {
            prop_assert_eq!(updated.design.variables[&id], variable);
        }
        prop_assert!(pair.run(Action::Check(&updated)).unwrap().is_empty());
        prop_assert!(pair.run(Action::Sync(&owner)).unwrap().is_empty());
    } else {
        prop_assert!(result.is_err());
        prop_assert_eq!(pair.bytes(), reviewed);
        prop_assert_eq!(owner.revision(), revision);
    }
}
