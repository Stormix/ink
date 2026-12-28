//! Noise and rough edges belong to the layer, not to the picture of it.

use ink_model::{Document, Kind, Node, Noise, Rect, RoughEdge};
use serde_json::json;
use tear_pbt::prelude::*;

const COLORS: [&str; 4] = ["#111111", "#FF6B35", "#2A9D8F", "#F4D35E"];
const VIEW: Rect = Rect {
    x: 0.,
    y: 0.,
    width: 80.,
    height: 80.,
};
const SIDE: usize = 80;

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Look {
    ellipse: bool,
    #[arbitrary(with = gens::u8_range(1..=4))]
    colors: u8,
    #[arbitrary(with = gens::u8_range(1..=6))]
    grain: u8,
    #[arbitrary(with = gens::u8_range(1..=10))]
    density: u8,
    #[arbitrary(with = gens::u8_range(0..=12))]
    depth: u8,
    #[arbitrary(with = gens::u8_range(2..=20))]
    notch: u8,
    #[arbitrary(with = gens::u8_range(3..=10))]
    opacity: u8,
    seed: u8,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Count {
    #[arbitrary(with = gens::u8_range(1..=4))]
    colors: u8,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Corner {
    #[arbitrary(with = gens::u8_range(4..=50))]
    left: u8,
    #[arbitrary(with = gens::u8_range(4..=50))]
    top: u8,
}

impl Look {
    fn noise(self) -> Noise {
        Noise {
            colors: COLORS[..self.colors.into()]
                .iter()
                .map(|c| (*c).into())
                .collect(),
            size: self.grain.into(),
            density: f32::from(self.density) / 10.,
            opacity: 1.,
            seed: self.seed.into(),
            ..Noise::default()
        }
    }

    fn edge(self) -> RoughEdge {
        RoughEdge {
            depth: self.depth.into(),
            size: self.notch.into(),
            seed: self.seed.into(),
            ..RoughEdge::default()
        }
    }

    /// One layer of 56 by 56 at 12, 12, with room around it.
    fn document(self, noise: bool, edge: bool) -> Document {
        let mut doc = Document::default();
        let alpha = u32::from(self.opacity) * 255 / 10;
        let color = format!("#4060C0{alpha:02X}");
        let mut node = Node {
            id: "art".into(),
            name: "art".into(),
            kind: if self.ellipse {
                Kind::Ellipse
            } else {
                Kind::Rectangle
            },
            page_id: doc.pages[0].id.clone(),
            x: 12.,
            y: 12.,
            width: 56.,
            height: 56.,
            fill: serde_json::from_value(json!({"type": "solid", "color": color})).unwrap(),
            ..Node::default()
        };
        node.appearance.noise = noise.then(|| self.noise());
        node.appearance.rough_edge = edge.then(|| self.edge());
        doc.roots.push(node.id.clone());
        doc.nodes.insert(node.id.clone(), node);
        doc
    }
}

fn draw(doc: &Document, view: Rect, scale: f32) -> Vec<u8> {
    ink_scene::raster(doc, &ink_scene::resolve(doc), view, scale).unwrap()
}

/// How many pixels differ by more than rounding.
fn differing<'a>(pixels: impl Iterator<Item = (&'a [u8], &'a [u8])>) -> usize {
    let shown = |pixel: &[u8], part: usize| f32::from(pixel[part]) * f32::from(pixel[3]) / 255.;
    let same = |a: &[u8], b: &[u8]| {
        a[3].abs_diff(b[3]) <= 1 && (0..3).all(|part| (shown(a, part) - shown(b, part)).abs() <= 2.)
    };
    pixels.filter(|(a, b)| !same(a, b)).count()
}

fn alphas(pixels: &[u8]) -> impl Iterator<Item = u8> + '_ {
    pixels.chunks_exact(4).map(|pixel| pixel[3])
}

#[tear_pbt::test]
fn noise_keeps_transparency(look: Look) {
    let plain = draw(&look.document(false, false), VIEW, 1.);
    let noisy = draw(&look.document(true, false), VIEW, 1.);
    prop_assert!(alphas(&plain).eq(alphas(&noisy)));
    prop_assert!(plain != noisy);
}

/// Opaque grains as large as this land on whole pixels, so only the listed colors can show.
#[tear_pbt::test]
fn grains_use_every_color_and_no_other(seed: u8, more: Count) {
    let count = more.colors;
    let look = Look {
        ellipse: false,
        colors: count,
        grain: 2,
        density: 10,
        depth: 0,
        notch: 12,
        opacity: 10,
        seed,
    };
    let pixels = draw(&look.document(true, false), VIEW, 1.);
    let mut seen = std::collections::BTreeSet::new();
    for pixel in pixels.chunks_exact(4).filter(|pixel| pixel[3] == 255) {
        seen.insert(format!("#{:02X}{:02X}{:02X}", pixel[0], pixel[1], pixel[2]));
    }
    let wanted = COLORS[..count.into()]
        .iter()
        .map(|c| (*c).to_owned())
        .collect();
    prop_assert_eq!(seen, wanted);
}

#[tear_pbt::test]
fn a_rough_edge_only_takes_away(look: Look) {
    let plain = draw(&look.document(false, false), VIEW, 1.);
    let rough = draw(&look.document(false, true), VIEW, 1.);
    prop_assert!(
        alphas(&rough)
            .zip(alphas(&plain))
            .all(|(rough, plain)| rough <= plain)
    );
    if look.depth == 0 {
        prop_assert_eq!(&rough, &plain);
    }
    // Deeper than the deepest notch, nothing changes.
    let middle = (SIDE / 2 * SIDE + SIDE / 2) * 4;
    prop_assert_eq!(&rough[middle..middle + 4], &plain[middle..middle + 4]);
}

/// The canvas draws in tiles. Each has to find the edges and grains the whole picture has.
#[tear_pbt::test]
fn pieces_match_the_whole(look: Look, corner: Corner) {
    let Corner { left, top } = corner;
    let doc = look.document(true, true);
    let whole = draw(&doc, VIEW, 1.);
    let part = Rect {
        x: left.into(),
        y: top.into(),
        width: 24.,
        height: 24.,
    };
    let piece = draw(&doc, part, 1.);
    let rows = piece.chunks_exact(24 * 4).enumerate();
    let pairs = rows.flat_map(|(row, line)| {
        let start = ((usize::from(top) + row) * SIDE + usize::from(left)) * 4;
        line.chunks_exact(4).zip(whole[start..].chunks_exact(4))
    });
    // A curve cut by the side of a tile can round one of its faintest pixels the other way.
    let count = differing(pairs);
    prop_assert!(count <= 5, "{count} pixels differ");
}

#[tear_pbt::test]
fn moving_a_layer_moves_its_texture(look: Look, x: u8, y: u8) {
    let mut doc = look.document(true, true);
    let before = draw(&doc, VIEW, 1.);
    let node = doc.nodes.get_mut("art").unwrap();
    node.x += f32::from(x);
    node.y += f32::from(y);
    let view = Rect {
        x: x.into(),
        y: y.into(),
        ..VIEW
    };
    let after = draw(&doc, view, 1.);
    let count = differing(before.chunks_exact(4).zip(after.chunks_exact(4)));
    prop_assert!(count <= 5, "{count} pixels differ");
}

#[tear_pbt::test]
fn zoom_keeps_grains_and_notches(look: Look) {
    let mut look = look;
    look.ellipse = false;
    look.opacity = 10;
    let doc = look.document(true, false);
    let (near, far) = (draw(&doc, VIEW, 2.), draw(&doc, VIEW, 1.));
    for (at, pixel) in far.chunks_exact(4).enumerate() {
        let (x, y) = (at % SIDE, at / SIDE);
        let start = (y * 2 * SIDE * 2 + x * 2) * 4;
        prop_assert_eq!(pixel, &near[start..start + 4], "at {}, {}", x, y);
    }

    let doc = look.document(false, true);
    let area = |scale: f32| {
        let pixels = draw(&doc, VIEW, scale);
        alphas(&pixels).map(f32::from).sum::<f32>() / 255. / scale / scale
    };
    let (near, far) = (area(3.), area(1.));
    prop_assert!((near - far).abs() < 56. * 56. * 0.04, "{near} and {far}");
}

#[tear_pbt::test]
fn a_clipping_frame_still_cuts(look: Look) {
    let mut doc = look.document(true, true);
    let frame = Node {
        id: "frame".into(),
        name: "frame".into(),
        kind: Kind::Frame,
        page_id: doc.pages[0].id.clone(),
        x: 20.,
        y: 20.,
        width: 30.,
        height: 30.,
        clip: true,
        children: vec!["art".into()],
        ..Node::default()
    };
    let art = doc.nodes.get_mut("art").unwrap();
    (art.x, art.y) = (-10., -10.);
    doc.roots = vec!["frame".into()];
    doc.nodes.insert("frame".into(), frame);
    let pixels = draw(&doc, VIEW, 1.);
    for (at, alpha) in alphas(&pixels).enumerate() {
        let inside = |side: usize| (20..50).contains(&side);
        prop_assert!(alpha == 0 || inside(at % SIDE) && inside(at / SIDE));
    }
}

#[tear_pbt::test]
fn texture_is_saved_and_checked(look: Look) {
    let plain = look.document(false, false);
    let bare = serde_json::to_value(&plain.nodes["art"]).unwrap();
    prop_assert!(bare["appearance"].get("noise").is_none());
    prop_assert!(bare["appearance"].get("rough_edge").is_none());

    let doc = look.document(true, true);
    let node = &doc.nodes["art"];
    let saved = serde_json::to_string(node).unwrap();
    prop_assert_eq!(&serde_json::from_str::<Node>(&saved).unwrap(), node);
    prop_assert!(node.appearance.validate().is_ok());

    let patch = |look: serde_json::Value| {
        node.patched(&ink_model::Patch::from_iter([(
            "appearance".to_owned(),
            look,
        )]))
        .unwrap()
        .appearance
    };
    let off = patch(json!({"noise": null, "rough_edge": null}));
    prop_assert_eq!(&off, &plain.nodes["art"].appearance);
    let named = patch(json!({"noise": {"colors": ["tomato"]}}));
    prop_assert_eq!(&named.noise.unwrap().colors, &["#FF6347"]);
    for wrong in [
        json!({"noise": {"colors": []}}),
        json!({"noise": {"size": 0}}),
        json!({"noise": {"density": 2}}),
        json!({"rough_edge": {"depth": -1}}),
        json!({"rough_edge": {"size": 0}}),
    ] {
        prop_assert!(patch(wrong).validate().is_err());
    }
}

#[tear_pbt::test]
fn exports_keep_the_picture(look: Look) {
    let doc = look.document(true, true);
    let scene = ink_scene::resolve(&doc);
    prop_assert!(
        ink_scene::svg(&doc, &scene, None)
            .unwrap()
            .contains("<image")
    );
    let html = ink_scene::html(&doc, &scene, &[]).unwrap();
    prop_assert!(html.markup.contains("<image"));
}
