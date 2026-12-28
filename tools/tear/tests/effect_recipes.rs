//! Effect recipes carry a whole look between layers without losing what either side changed.

use std::{collections::BTreeSet, sync::Arc};

use ink_engine::Engine;
use ink_model::{
    Asset, Batch, ColorSpace, Command, Document, Kind, Node, RecipeChoice, RecipePart, RecipeState,
    Rect, Shader, Term, Theme, ThemedValue, Variable, VariableKind, set_layer,
};
use ink_owner::Owner;
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const CODE: &str = r"
/** @default #687CF1 */ uniform vec3 tint;
void mainImage(out vec4 c, in vec2 p) { c = vec4(tint, 1.0); }";
const TINT: &str = "appearance.effects.0.kind.pen.uniforms.tint";
const COPY_AT: f32 = 300.;

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// What a layer can have. Every part is optional, so recipes of every shape come up.
#[derive(Clone, Copy, Debug, Arbitrary)]
struct Look {
    fill: Option<[u8; 3]>,
    second: Option<[u8; 3]>,
    stroke: Option<[u8; 3]>,
    shadow: Option<[u8; 3]>,
    glow: Option<[u8; 3]>,
    shader: Option<[u8; 3]>,
    #[arbitrary(with = gens::u8_range(0..=100))]
    exposure: u8,
    #[arbitrary(with = gens::u8_range(0..=40))]
    drift: u8,
}

impl Look {
    fn patch(self) -> Value {
        let solid = |color: [u8; 3]| json!({ "type": "solid", "color": hex(color) });
        let effect = self.shader.map(|tint| {
            let mut shader = Shader::from_glsl(CODE).pen();
            shader["uniforms"]["tint"] = json!(hex(tint));
            let mut kind = json!(Shader::from_pen(shader));
            kind["type"] = json!("shader");
            json!({ "kind": kind })
        });
        let fill = self.second.map(|color| json!({ "source": solid(color) }));
        let adjust = json!({ "exposure": f32::from(self.exposure) / 100. });
        json!({
            "fill": self.fill.map(solid),
            "stroke": self.stroke.map(|color| json!({ "color": hex(color), "width": 3. })),
            "shadow": self.shadow.map(|color| json!({
                "x": 0., "y": 6., "blur": 12., "spread": 0., "color": hex(color),
            })),
            "appearance": {
                "fills": fill.into_iter().collect::<Vec<_>>(),
                "effects": effect.into_iter().collect::<Vec<_>>(),
                "outer_glow": self.glow.map(|color| json!({ "color": hex(color) })),
                "adjust": (self.exposure > 0).then_some(adjust),
            },
            "design": { "motion": { "Drift": (self.drift > 0).then(|| drift(self.drift)) } },
        })
    }

    fn has(self, part: RecipePart) -> bool {
        match part {
            RecipePart::Fills => self.fill.is_some() || self.second.is_some(),
            RecipePart::Stroke => self.stroke.is_some(),
            RecipePart::Effects => {
                self.shadow.is_some() || self.glow.is_some() || self.shader.is_some()
            }
            RecipePart::Finish => self.exposure > 0,
            RecipePart::Motion => self.drift > 0,
        }
    }

    fn parts(self) -> BTreeSet<RecipePart> {
        let all = RecipePart::ALL.into_iter();
        all.filter(|part| self.has(*part)).collect()
    }
}

fn drift(by: u8) -> Value {
    json!({ "ms": 1000., "tracks": [{ "property": "x", "relative": true, "keys": [
        { "at": 0., "value": 0. }, { "at": 1., "value": f32::from(by) },
    ] }] })
}

fn layer(doc: &Document, id: &str, x: f32, look: Look) -> Node {
    let node = Node {
        id: id.into(),
        name: id.into(),
        kind: Kind::Rectangle,
        page_id: doc.pages[0].id.clone(),
        x,
        width: 40.,
        height: 40.,
        ..Node::default()
    };
    node.patched(look.patch().as_object().unwrap()).unwrap()
}

fn board(source: Look, target: Look) -> Engine {
    let mut doc = Document::default();
    for (id, x, look) in [("source", 0., source), ("target", COPY_AT, target)] {
        let node = layer(&doc, id, x, look);
        doc.roots.push(id.into());
        doc.nodes.insert(id.into(), node);
    }
    Engine::new(doc).unwrap()
}

fn batch(author: &str, base_revision: u64, commands: Vec<Command>) -> Batch {
    Batch {
        author: author.into(),
        request_id: format!("{author}-{base_revision}"),
        base_revision,
        label: "Edit".into(),
        commands,
    }
}

fn apply(engine: &mut Engine, commands: Vec<Command>) {
    let revision = engine.document().revision;
    engine.apply(batch("designer", revision, commands)).unwrap();
}

fn save(engine: &mut Engine, name: &str) -> String {
    let (id, commands) = engine.document().save_recipe("source", name, None).unwrap();
    apply(engine, commands);
    id
}

fn put(engine: &mut Engine, id: &str, choice: Option<RecipeChoice>) {
    let layers = ["target".to_owned()];
    let commands = engine.document().apply_recipe(&layers, id, choice);
    apply(engine, commands.unwrap());
}

fn update(engine: &mut Engine, id: &str, patch: Value) {
    apply(engine, vec![set_layer(id, patch)]);
}

fn state(doc: &Document, id: &str, part: &str) -> Option<RecipeState> {
    let expanded = doc.expanded().unwrap();
    let status = doc.recipe_status(&expanded.nodes[id])?;
    status.parts.get(part).copied()
}

fn overall(doc: &Document, id: &str) -> RecipeState {
    let expanded = doc.expanded().unwrap();
    doc.recipe_status(&expanded.nodes[id]).unwrap().state()
}

/// Everything about a layer but its place, name and recipe.
fn bare(node: &Node) -> Node {
    let mut node = Node {
        id: String::new(),
        name: String::new(),
        x: 0.,
        ..node.clone()
    };
    node.design.recipe = None;
    node
}

fn pixels(doc: &Document, x: f32) -> Vec<u8> {
    let view = Rect {
        x: x - 20.,
        y: -20.,
        width: 80.,
        height: 80.,
    };
    ink_scene::raster(doc, &ink_scene::resolve(doc), view, 1.).unwrap()
}

/// Saving a look and putting it on another layer copies the parts it has, leaves the others and is
/// undone in one step.
#[tear_pbt::test]
fn a_recipe_copies_its_parts_and_nothing_else(source: Look, target: Look) {
    let mut engine = board(source, target);
    let parts = source.parts();
    if parts.is_empty() {
        prop_assert!(
            engine
                .document()
                .save_recipe("source", "Glow", None)
                .is_err()
        );
        return;
    }
    let id = save(&mut engine, "Glow");
    prop_assert_eq!(&engine.document().design.recipes[&id].parts, &parts);
    prop_assert_eq!(overall(engine.document(), "source"), RecipeState::Current);
    let before = engine.document().clone();

    put(&mut engine, "Glow", Some(RecipeChoice::Replace));
    let doc = engine.document();
    let mut want = target;
    if source.has(RecipePart::Fills) {
        (want.fill, want.second) = (source.fill, source.second);
    }
    if source.has(RecipePart::Stroke) {
        want.stroke = source.stroke;
    }
    if source.has(RecipePart::Effects) {
        (want.shadow, want.glow, want.shader) = (source.shadow, source.glow, source.shader);
    }
    if source.has(RecipePart::Finish) {
        want.exposure = source.exposure;
    }
    if source.has(RecipePart::Motion) {
        want.drift = source.drift;
    }
    let want = layer(doc, "want", COPY_AT, want);
    prop_assert_eq!(bare(&doc.nodes["target"]), bare(&want));
    prop_assert_eq!(doc.nodes["target"].x, COPY_AT);
    prop_assert_eq!(overall(doc, "target"), RecipeState::Current);
    if parts.len() == RecipePart::ALL.len() {
        prop_assert!(pixels(doc, 0.) == pixels(doc, COPY_AT));
    }

    engine.undo("designer", "undo", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &before.nodes);
    prop_assert_eq!(&engine.document().design, &before.design);
    engine.redo("designer", "redo", None, false).unwrap();
    prop_assert_eq!(overall(engine.document(), "target"), RecipeState::Current);
}

/// Each part knows whether the layer, the recipe or both changed, and a choice settles only what
/// is in question.
#[tear_pbt::test]
fn changes_on_either_side_are_told_apart(edited: bool, updated: bool, replace: bool, other: bool) {
    let look = Look {
        fill: Some([10, 20, 30]),
        second: None,
        stroke: None,
        shadow: Some([40, 50, 60]),
        glow: None,
        shader: None,
        exposure: 0,
        drift: 5,
    };
    let mut engine = board(look, look);
    let id = save(&mut engine, "Glow");
    put(&mut engine, &id, None);
    let green = json!({ "type": "solid", "color": "#00FF00" });
    let blue = json!({ "type": "solid", "color": "#0000FF" });
    if edited {
        update(&mut engine, "target", json!({ "fill": green }));
    }
    if other {
        let change = json!({ "design": { "motion": { "Drift": drift(9) } } });
        update(&mut engine, "target", change);
    }
    if updated {
        update(&mut engine, "source", json!({ "fill": blue }));
        prop_assert_eq!(
            state(engine.document(), "source", "fills"),
            Some(RecipeState::Changed)
        );
        let commands = engine.document().update_recipe(&id, "source", None);
        apply(&mut engine, commands.unwrap());
        prop_assert_eq!(overall(engine.document(), "source"), RecipeState::Current);
    }
    let want = match (edited, updated) {
        (false, false) => RecipeState::Current,
        (true, false) => RecipeState::Changed,
        (false, true) => RecipeState::Outdated,
        (true, true) => RecipeState::Conflict,
    };
    let doc = engine.document();
    prop_assert_eq!(state(doc, "target", "fills"), Some(want));
    prop_assert_eq!(state(doc, "target", "effects"), Some(RecipeState::Current));
    let moved = if other {
        RecipeState::Changed
    } else {
        RecipeState::Current
    };
    prop_assert_eq!(state(doc, "target", "motion.Drift"), Some(moved));

    // Only a real conflict stops a refresh. Applying again also asks before it undoes an edit.
    let clashes = doc.recipe_clashes(None, &id).unwrap();
    prop_assert_eq!(!clashes.is_empty(), edited && updated);
    prop_assert_eq!(doc.refresh_recipe(&id, None).is_err(), edited && updated);
    let layers = ["target".to_owned()];
    prop_assert_eq!(
        doc.apply_recipe(&layers, &id, None).is_err(),
        edited || other
    );

    let choice = if replace {
        RecipeChoice::Replace
    } else {
        RecipeChoice::Keep
    };
    let commands = doc.refresh_recipe(&id, Some(choice)).unwrap();
    if !commands.is_empty() {
        apply(&mut engine, commands);
    }
    let doc = engine.document();
    let fill = json!(doc.nodes["target"].fill);
    let source = json!(doc.nodes["source"].fill);
    prop_assert_eq!(fill == source, !edited || replace);
    if edited && !replace {
        prop_assert_eq!(&fill, &green);
        prop_assert_eq!(state(doc, "target", "fills"), Some(RecipeState::Changed));
    }
    let kept = json!(doc.nodes["target"].design.motion["Drift"])
        == json!(doc.nodes["source"].design.motion["Drift"]);
    prop_assert_eq!(kept, !other || replace);
    // A settled question does not come up again.
    prop_assert!(doc.recipe_clashes(None, &id).unwrap().is_empty());
}

/// A layer's own animation is never lost to one with the same name without a choice, and others
/// stay in any case.
#[tear_pbt::test]
fn own_animations_need_a_choice(by: u8, replace: bool) {
    let mut look = Look {
        fill: Some([1, 2, 3]),
        second: None,
        stroke: None,
        shadow: None,
        glow: None,
        shader: None,
        exposure: 0,
        drift: 7,
    };
    let source = look;
    look.drift = 8 + by % 30;
    let mut engine = board(source, look);
    let own = json!({ "design": { "motion": { "Mine": drift(3) } } });
    update(&mut engine, "target", own);
    let id = save(&mut engine, "Glow");
    let layers = ["target".to_owned()];
    prop_assert!(engine.document().apply_recipe(&layers, &id, None).is_err());
    let clashes = engine
        .document()
        .recipe_clashes(Some(&layers), &id)
        .unwrap();
    prop_assert_eq!(&clashes[0].parts, &["motion.Drift".to_owned()]);
    let choice = if replace {
        RecipeChoice::Replace
    } else {
        RecipeChoice::Keep
    };
    put(&mut engine, &id, Some(choice));
    let motion = &engine.document().nodes["target"].design.motion;
    let left =
        json!(motion["Drift"]) == json!(engine.document().nodes["source"].design.motion["Drift"]);
    prop_assert_eq!(left, replace);
    prop_assert!(motion.contains_key("Mine"));
}

/// Variables travel with a recipe. Themes, new values and new names never look like an edit.
#[tear_pbt::test]
fn variables_stay_linked_through_themes_and_names(light: [u8; 3], dark: [u8; 3], delete: bool) {
    let look = Look {
        fill: Some([1, 2, 3]),
        second: None,
        stroke: None,
        shadow: None,
        glow: None,
        shader: Some([9, 9, 9]),
        exposure: 0,
        drift: 0,
    };
    let mut doc = board(look, look).document().clone();
    let modes = vec!["light".to_owned(), "dark".to_owned()];
    doc.design.themes.insert("mode".into(), modes);
    let mut accent = Variable::new(VariableKind::Color, Term::Text(hex(light)));
    accent.values.push(ThemedValue {
        value: Term::Text(hex(dark)),
        theme: Theme::from([("mode".into(), "dark".into())]),
    });
    doc.design.variables.insert("accent".into(), accent);
    let mut engine = Engine::new(doc).unwrap();
    for path in ["fill", TINT] {
        let commands = engine.document().bind("source", path, Some("accent"));
        apply(&mut engine, commands.unwrap());
    }
    let id = save(&mut engine, "Glow");
    update(
        &mut engine,
        "target",
        json!({ "design": { "theme": { "mode": "dark" } } }),
    );
    put(&mut engine, &id, None);
    prop_assert_eq!(engine.document().nodes["target"].design.bindings.len(), 2);
    prop_assert_eq!(overall(engine.document(), "target"), RecipeState::Current);
    let filled =
        |doc: &Document, id: &str| json!(doc.expanded().unwrap().nodes[id].fill)["color"].clone();
    prop_assert_eq!(filled(engine.document(), "target"), json!(hex(dark)));
    prop_assert_eq!(filled(engine.document(), "source"), json!(hex(light)));

    let commands = engine.document().rename_variable("accent", "brand/accent");
    apply(&mut engine, commands.unwrap());
    prop_assert_eq!(overall(engine.document(), "source"), RecipeState::Current);
    prop_assert_eq!(overall(engine.document(), "target"), RecipeState::Current);
    prop_assert_eq!(
        engine.document().design.recipes[&id].bindings["fill"].as_str(),
        "brand/accent"
    );
    if delete {
        let commands = engine.document().delete_variable("brand/accent");
        apply(&mut engine, commands.unwrap());
        prop_assert!(engine.document().design.recipes[&id].bindings.is_empty());
        prop_assert_eq!(overall(engine.document(), "source"), RecipeState::Current);
        prop_assert_eq!(filled(engine.document(), "target"), json!(hex(dark)));
    }
}

/// A recipe keeps its picture in the file, and undoing the import cannot pull it out from under it.
#[tear_pbt::test]
fn pictures_stay_with_the_recipe(bytes: [u8; 4]) {
    let look = Look {
        fill: Some([1, 2, 3]),
        second: None,
        stroke: None,
        shadow: None,
        glow: None,
        shader: None,
        exposure: 0,
        drift: 0,
    };
    let mut engine = board(look, look);
    let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
    data.extend(bytes);
    let asset = Asset {
        mime: "image/png".into(),
        data: Arc::from(data),
    };
    let put_asset = Command::PutAsset {
        id: "photo".into(),
        asset: asset.clone(),
    };
    apply(&mut engine, vec![put_asset]);
    let imported = engine.document().revision;
    let photo = json!({ "fill": { "type": "image", "asset": "photo" } });
    update(&mut engine, "source", photo);
    let id = save(&mut engine, "Photo");
    apply(
        &mut engine,
        vec![Command::Delete {
            id: "source".into(),
        }],
    );
    let failure = engine.undo("designer", "undo-photo", Some(imported), false);
    prop_assert!(failure.is_err());

    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Recipes.ink");
    let owner = Owner::new(engine.document().clone()).unwrap();
    owner.save_as(&file).unwrap();
    drop(owner);
    let owner = Owner::open(&file).unwrap();
    let doc = owner.snapshot().document.clone();
    prop_assert_eq!(&doc.assets["photo"], &asset);
    prop_assert_eq!(
        &doc.design.recipes[&id],
        &engine.document().design.recipes[&id]
    );
    let page = doc.export_page(&doc.pages[0].id).unwrap();
    prop_assert!(page.assets.contains_key("photo"));
}

/// A layer has one color space. What it keeps moves to P3 when the recipe needs it.
#[tear_pbt::test]
fn color_spaces_meet_in_p3(fill: [u8; 3], stroke: [u8; 3], wide_source: bool, wide_target: bool) {
    let mut source = Look {
        fill: Some(fill),
        second: None,
        stroke: None,
        shadow: None,
        glow: None,
        shader: None,
        exposure: 0,
        drift: 0,
    };
    let from = source;
    source.fill = None;
    source.stroke = Some(stroke);
    let mut engine = board(from, source);
    for (id, wide) in [("source", wide_source), ("target", wide_target)] {
        if wide {
            update(
                &mut engine,
                id,
                json!({ "appearance": { "color_space": "display_p3" } }),
            );
        }
    }
    let id = save(&mut engine, "Wide");
    put(&mut engine, &id, None);
    let doc = engine.document();
    let target = &doc.nodes["target"];
    let p3 = Some(ColorSpace::DisplayP3);
    let space = |wide: bool| if wide { p3 } else { None };
    let both = space(wide_source || wide_target);
    prop_assert_eq!(target.appearance.color_space, both);
    let code = |color, from| ink_model::convert_code(&hex(color), space(from), both);
    prop_assert_eq!(
        json!(target.fill)["color"].clone(),
        json!(code(fill, wide_source))
    );
    prop_assert_eq!(
        &target.stroke.as_ref().unwrap().color,
        &code(stroke, wide_target)
    );
    prop_assert_eq!(overall(doc, "target"), RecipeState::Current);
}

/// Two people working from the same revision: edits to one part conflict, others go together.
#[tear_pbt::test]
fn simultaneous_edits_conflict_only_on_the_same_part(same: bool) {
    let look = Look {
        fill: Some([1, 2, 3]),
        second: None,
        stroke: None,
        shadow: None,
        glow: None,
        shader: None,
        exposure: 0,
        drift: 0,
    };
    let plain = Look {
        fill: Some([7, 8, 9]),
        ..look
    };
    let mut engine = board(look, plain);
    let id = save(&mut engine, "Glow");
    let base = engine.document().revision;
    let layers = ["target".to_owned()];
    let recipe = engine.document().apply_recipe(&layers, &id, None).unwrap();
    let edit = if same {
        json!({ "fill": { "type": "solid", "color": "#ABCDEF" } })
    } else {
        json!({ "opacity": 0.5 })
    };
    engine
        .apply(batch("person", base, vec![set_layer("target", edit)]))
        .unwrap();
    let edited = engine.document().clone();
    let result = engine.apply(batch("agent", base, recipe));
    prop_assert_eq!(result.is_err(), same);
    if same {
        prop_assert_eq!(engine.document(), &edited);
    } else {
        prop_assert_eq!(engine.document().nodes["target"].opacity, 0.5);
        prop_assert_eq!(overall(engine.document(), "target"), RecipeState::Current);
    }
}

/// Renaming leaves layers alone, deleting and detaching leave their looks, and documents without
/// recipes say nothing about them.
#[tear_pbt::test]
fn looks_outlive_their_recipe(source: Look, target: Look, detach: bool) {
    let mut engine = board(source, target);
    let text = serde_json::to_string(engine.document()).unwrap();
    prop_assert!(!text.contains("recipe"));
    if source.parts().is_empty() {
        return;
    }
    let id = save(&mut engine, "Glow");
    put(&mut engine, &id, Some(RecipeChoice::Replace));
    let nodes = engine.document().nodes.clone();
    let commands = engine.document().rename_recipe("Glow", "Dusk").unwrap();
    apply(&mut engine, commands);
    prop_assert_eq!(&engine.document().nodes, &nodes);
    prop_assert_eq!(engine.document().recipe_uses("Dusk").unwrap().len(), 2);
    prop_assert!(
        engine
            .document()
            .save_recipe("source", "Dusk", None)
            .is_err()
    );
    let commands = if detach {
        let layers = ["source".to_owned(), "target".to_owned()];
        engine.document().detach_recipe(&layers)
    } else {
        engine.document().delete_recipe("Dusk")
    };
    apply(&mut engine, commands.unwrap());
    for (id, node) in &nodes {
        let now = &engine.document().nodes[id];
        prop_assert!(now.design.recipe.is_none());
        prop_assert_eq!(bare(now), bare(node));
    }
}

/// Instances follow the recipe on their component, and one can use another by itself.
#[tear_pbt::test]
fn instances_follow_and_override(fill: [u8; 3], other: [u8; 3]) {
    if fill == other {
        return;
    }
    let look = Look {
        fill: Some(fill),
        second: None,
        stroke: None,
        shadow: None,
        glow: None,
        shader: None,
        exposure: 0,
        drift: 0,
    };
    let mut engine = board(
        look,
        Look {
            fill: Some(other),
            ..look
        },
    );
    let second = engine
        .document()
        .save_recipe("target", "Other", None)
        .unwrap();
    apply(&mut engine, second.1);
    let first = save(&mut engine, "Glow");
    let made = Command::MakeComponent {
        id: "source".into(),
    };
    let copy = Command::Instantiate {
        master: "source".into(),
        id: "copy".into(),
        parent: None,
        x: 200.,
        y: 0.,
    };
    apply(&mut engine, vec![made, copy]);
    prop_assert_eq!(overall(engine.document(), "copy"), RecipeState::Current);
    prop_assert_eq!(
        engine.document().recipe_uses(&first).unwrap(),
        ["source".to_owned()]
    );
    let layers = ["copy".to_owned()];
    let commands = engine.document().apply_recipe(&layers, &second.0, None);
    apply(&mut engine, commands.unwrap());
    let doc = engine.document();
    let shown = doc.expanded().unwrap();
    prop_assert_eq!(
        json!(shown.nodes["copy"].fill)["color"].clone(),
        json!(hex(other))
    );
    prop_assert_eq!(
        json!(shown.nodes["source"].fill)["color"].clone(),
        json!(hex(fill))
    );
    prop_assert_eq!(
        &doc.recipe_status(&shown.nodes["copy"]).unwrap().id,
        &second.0
    );
    prop_assert!(
        doc.recipe_uses(&second.0)
            .unwrap()
            .contains(&"copy".to_owned())
    );
}
