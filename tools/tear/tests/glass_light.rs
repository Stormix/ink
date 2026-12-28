//! Colour split and light spread of glass.

use ink_model::{Appearance, Document, Kind, Node, Rect, Term, Variable, VariableKind};
use ink_scene::play::{Morph, Session, View};
use ink_scene::resolve;
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const SIDE: usize = 48;
/// The pane covers these pixels both ways.
const PANE: std::ops::Range<usize> = 6..42;
/// Where the backdrop turns from black to white.
const STRIPE: f32 = 16.;

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4], color: Option<&str>) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: color
            .map(|color| serde_json::from_value(json!({"type": "solid", "color": color})).unwrap()),
        ..Node::default()
    }
}

fn document(nodes: Vec<Node>, roots: &[&str]) -> Document {
    Document {
        id: "board".into(),
        roots: roots.iter().map(|id| (*id).to_owned()).collect(),
        nodes: nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

fn look(glass: &Value) -> Appearance {
    let mut kind = glass.clone();
    kind["type"] = json!("glass");
    serde_json::from_value(json!({"effects": [{"kind": kind}]})).unwrap()
}

fn pane(glass: &Value) -> Node {
    let side = PANE.len() as f32;
    let start = PANE.start as f32;
    let mut pane = layer("pane", Kind::Rectangle, [start, start, side, side], None);
    pane.appearance = look(glass);
    pane
}

/// A pane over a backdrop that is `left` up to the stripe and `right` after it.
fn over(left: &str, right: &str, glass: &Value) -> Document {
    // It goes far past the view, so that a blur never meets its end.
    let far = 300.;
    let base = layer(
        "base",
        Kind::Rectangle,
        [-far, -far, far * 2., far * 2.],
        Some(right),
    );
    let dark = layer(
        "dark",
        Kind::Rectangle,
        [-far, -far, far + STRIPE, far * 2.],
        Some(left),
    );
    document(vec![base, dark, pane(glass)], &["base", "dark", "pane"])
}

fn draw(document: &Document) -> Vec<[u8; 4]> {
    let view = Rect {
        x: 0.,
        y: 0.,
        width: SIDE as f32,
        height: SIDE as f32,
    };
    let bytes = ink_scene::raster(document, &resolve(document), view, 1.).unwrap();
    bytes
        .chunks_exact(4)
        .map(|pixel| pixel.try_into().unwrap())
        .collect()
}

fn share(value: u8) -> f32 {
    f32::from(value % 101) / 100.
}

fn is_near(a: &[u8; 4], b: &[u8; 4], most: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= most)
}

/// Whole pixels between one in the pane and the nearest edge. `None` outside the pane.
fn inside(at: usize) -> Option<usize> {
    let sides = [at % SIDE, at / SIDE];
    let is_in = sides.iter().all(|side| PANE.contains(side));
    let nearest = sides.map(|side| side.abs_diff(PANE.start).min(side.abs_diff(PANE.end - 1)));
    is_in.then(|| nearest[0].min(nearest[1]))
}

fn stored(look: &Appearance) -> Value {
    serde_json::to_value(look).unwrap()["effects"][0]["kind"].clone()
}

/// Glass without these settings is the same as before them, also in a file.
#[tear_pbt::test]
fn unset_glass_stays_the_same(depth: u8, bend: u8, frost: u8, light: u8, angle: u16) {
    let old = json!({
        "tint": "#FFFFFF1F", "depth": depth % 40, "refraction": share(bend),
        "frost": frost % 20, "light": share(light), "angle": angle % 360,
    });
    let mut unset = old.clone();
    unset["color_split"] = json!(0);
    unset["light_spread"] = json!(0);
    let (old, unset) = (look(&old), look(&unset));
    prop_assert_eq!(&old, &unset);
    for kind in [stored(&old), stored(&unset)] {
        prop_assert!(kind.get("color_split").is_none());
        prop_assert!(kind.get("light_spread").is_none());
    }
}

/// Blue bends further than green and red less, and green stays where it was.
#[tear_pbt::test]
fn a_split_orders_the_colours(depth: u8, bend: u8, split: u8) {
    let glass = |split: f32| {
        json!({
            "tint": "#00000000", "depth": f32::from(depth % 17), "refraction": share(bend),
            "frost": 0, "light": 0, "color_split": split,
        })
    };
    let plain = draw(&over("#000000", "#FFFFFF", &glass(0.)));
    let apart = draw(&over("#000000", "#FFFFFF", &glass(share(split))));
    for (plain, apart) in plain.iter().zip(&apart) {
        // The canvas has another margin, which can round a value the other way.
        prop_assert!(plain[1].abs_diff(apart[1]) <= 1 && plain[3] == apart[3]);
    }
    // Further in from the left edge is to the right, where it is lighter.
    let middle = SIDE / 2 * SIDE;
    for pixel in &apart[middle + PANE.start..middle + PANE.start + 17] {
        let [red, green, blue, _] = pixel.map(u16::from);
        prop_assert!(red <= green + 1 && green <= blue + 1, "{pixel:?}");
    }
}

/// A clear split shows, and only where the glass is curved.
#[tear_pbt::test]
fn a_split_fringes_the_edge(split: u8) {
    let split = 0.5 + share(split) / 2.;
    let glass = json!({
        "tint": "#00000000", "depth": 12, "refraction": 1, "frost": 0, "light": 0,
        "color_split": split,
    });
    let drawn = draw(&over("#000000", "#FFFFFF", &glass));
    prop_assert!(
        drawn
            .iter()
            .any(|pixel| pixel[2] > pixel[0].saturating_add(20))
    );
    for (at, pixel) in drawn.iter().enumerate() {
        // The slab is flat past the curve, with room for the soft end of the field.
        if inside(at).is_none_or(|inside| inside > 14) {
            prop_assert!(pixel[0] == pixel[2], "{pixel:?} at {at}");
        }
    }
}

/// One colour has nothing to pull apart.
#[tear_pbt::test]
fn a_split_needs_a_picture(color: [u8; 3], depth: u8, bend: u8, frost: u8, split: u8) {
    let [r, g, b] = color;
    let color = format!("#{r:02X}{g:02X}{b:02X}");
    let glass = |split: f32| {
        json!({
            "depth": depth % 40, "refraction": share(bend), "frost": frost % 20,
            "color_split": split,
        })
    };
    let plain = draw(&over(&color, &color, &glass(0.)));
    let apart = draw(&over(&color, &color, &glass(share(split))));
    for (plain, apart) in plain.iter().zip(&apart) {
        prop_assert!(is_near(plain, apart, 1), "{plain:?} became {apart:?}");
    }
}

/// More spread only brightens, and never past the curved edge.
#[tear_pbt::test]
fn light_spreads_inwards(depth: u8, light: u8, angle: u16, first: u8, second: u8) {
    let depth = f32::from(depth % 5) + 10.;
    let glass = |spread: f32| {
        json!({
            "tint": "#00000000", "depth": depth, "refraction": 0, "frost": 0,
            "light": share(light), "angle": angle % 360, "light_spread": spread,
        })
    };
    let lit = |spread: f32| draw(&over("#404040", "#404040", &glass(spread)));
    let (first, second) = (share(first), share(second));
    let (less, more) = (lit(first.min(second)), lit(first.max(second)));
    for (at, (less, more)) in less.iter().zip(&more).enumerate() {
        prop_assert!((0..4).all(|channel| less[channel] <= more[channel]));
        if inside(at).is_some_and(|inside| inside as f32 > depth + 2.) {
            prop_assert_eq!(more, &[0x40, 0x40, 0x40, 0xFF]);
        }
    }
    if share(light) >= 0.5 {
        let sum = |drawn: Vec<[u8; 4]>| drawn.iter().map(|pixel| u32::from(pixel[0])).sum::<u32>();
        prop_assert!(sum(lit(0.)) < sum(lit(1.)));
    }
}

/// Blocks of the canvas join without a seam, although the edge bends pixels from the next one.
#[tear_pbt::test]
fn tiles_match_the_whole(depth: u8, bend: u8, split: u8, spread: u8, stripe: u8) {
    let glass = json!({
        "depth": depth % 15, "refraction": share(bend), "frost": 0,
        "color_split": 0.01 + share(split) * 0.99, "light_spread": share(spread),
    });
    let half = 24_usize;
    let mut document = over("#D02040", "#20A0E0", &glass);
    // Somewhere around the seam between the blocks.
    document.nodes.get_mut("dark").unwrap().width = 300. + f32::from(stripe % 24) + 12.;
    let scene = resolve(&document);
    let cut = |at: [i32; 2], side: usize| {
        let drawn = ink_scene::tile(&scene, 1., at, [side as u32; 2]).unwrap();
        drawn.unwrap()
    };
    let whole = cut([0, 0], half * 2);
    for (left, top) in [(0, 0), (half, 0), (0, half), (half, half)] {
        let part = cut([left as i32, top as i32], half);
        for (y, row) in part.chunks_exact(half * 4).enumerate() {
            let from = ((top + y) * half * 2 + left) * 4;
            for (x, (part, whole)) in row.iter().zip(&whole[from..]).enumerate() {
                let near = part.abs_diff(*whole) <= 2;
                prop_assert!(
                    near,
                    "{part} is not {whole} at {}, {}",
                    left + x / 4,
                    top + y
                );
            }
        }
    }
}

/// The picture halfway between two screens that each hold a pane.
fn halfway(ends: [&Value; 2]) -> Vec<u8> {
    let side = SIDE as f32;
    let mut document = document(vec![], &[]);
    for (at, (screen, glass)) in ["here", "there"].into_iter().zip(ends).enumerate() {
        let mut root = layer(
            screen,
            Kind::Frame,
            [at as f32 * 100., 0., side, side],
            Some("#FFFFFF"),
        );
        let mut dark = layer(
            "dark",
            Kind::Rectangle,
            [0., 0., STRIPE, side],
            Some("#000000"),
        );
        let mut glass = pane(glass);
        for node in [&mut dark, &mut glass] {
            node.id = format!("{screen}-{}", node.name);
            root.children.push(node.id.clone());
        }
        document.roots.push(screen.into());
        for node in [root, dark, glass] {
            document.nodes.insert(node.id.clone(), node);
        }
    }
    let scene = resolve(&document);
    let [from, to] = ["here", "there"]
        .map(|screen| View::new(&document, &scene, Session::new(screen).shot()).unwrap());
    let morph = Morph::new(&document, &from, &to);
    let picture = morph.frame(&document, &from, &to, 0.5, 1.).unwrap();
    picture.rgba.to_vec()
}

/// Halfway between two panes both settings are in the middle.
#[tear_pbt::test]
fn a_move_mixes_both(splits: [u8; 2], spreads: [u8; 2]) {
    let glass = |split: f32, spread: f32| json!({"depth": 14, "frost": 0, "color_split": split, "light_spread": spread});
    // Eighths have an exact middle.
    let [splits, spreads] = [splits, spreads].map(|ends| ends.map(|end| f32::from(end % 9) / 8.));
    let middle = |ends: [f32; 2]| (ends[0] + ends[1]) / 2.;
    let still = glass(middle(splits), middle(spreads));
    let moved = halfway([glass(splits[0], spreads[0]), glass(splits[1], spreads[1])].each_ref());
    prop_assert_eq!(moved, halfway([&still, &still]));
}

/// Settings survive saving and scaling, and wrong ones are refused.
#[tear_pbt::test]
fn settings_are_kept(split: u8, spread: u8, over: u8) {
    let (split, spread) = (share(split), share(spread));
    let own = look(&json!({"color_split": split, "light_spread": spread}));
    prop_assert!(own.validate().is_ok());
    let saved = serde_json::to_string(&own).unwrap();
    prop_assert_eq!(&serde_json::from_str::<Appearance>(&saved).unwrap(), &own);
    let mut scaled = own.clone();
    scaled.scale(2.);
    for key in ["color_split", "light_spread"] {
        prop_assert_eq!(stored(&scaled).get(key), stored(&own).get(key));
        let wrong = 1.01 + f32::from(over);
        for wrong in [wrong, -wrong] {
            prop_assert!(look(&json!({(key): wrong})).validate().is_err());
        }
    }
}

/// A variable drives a setting that the file leaves out because it is off.
#[tear_pbt::test]
fn variables_reach_unset_glass(value: u8, spread: bool) {
    let key = if spread {
        "light_spread"
    } else {
        "color_split"
    };
    let value = share(value);
    let mut bound = over("#000000", "#FFFFFF", &json!({"depth": 14}));
    let mut variable = Variable::new(VariableKind::Number, Term::Number(value));
    variable.unitless = true;
    bound.design.variables.insert("glass".into(), variable);
    let path = format!("appearance.effects.0.kind.{key}");
    let pane = bound.nodes.get_mut("pane").unwrap();
    prop_assert_eq!(
        ink_model::property_value(pane, &path),
        Some(Term::Number(0.))
    );
    pane.design.bindings.insert(path, "glass".into());
    prop_assert!(bound.validate().is_ok());
    let set = over("#000000", "#FFFFFF", &json!({"depth": 14, (key): value}));
    prop_assert_eq!(draw(&bound), draw(&set));
}
