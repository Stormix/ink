//! Gradient styles: how colors mix, repeats, diamonds, free points and dithering.

use ink_model::{
    Document, GradientShape, GradientStyle, HuePath, Interpolation, Kind, Node, Paint, Point, Ramp,
    Rect, Source, Spread, Stop, to_oklab,
};
use serde_json::json;
use tear_pbt::prelude::*;

const SIDE: usize = 64;
const VIEW: Rect = Rect {
    x: 0.,
    y: 0.,
    width: SIDE as f32,
    height: SIDE as f32,
};
const SHAPES: [GradientShape; 3] = [
    GradientShape::Linear,
    GradientShape::Radial,
    GradientShape::Angular,
];

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Look {
    #[arbitrary(with = gens::u8_range(0..=2))]
    shape: u8,
    #[arbitrary(with = gens::u8_range(1..=2))]
    interpolation: u8,
    #[arbitrary(with = gens::u8_range(0..=3))]
    hue: u8,
    #[arbitrary(with = gens::u8_range(0..=2))]
    spread: u8,
    /// Offsets of the outer stops, in tenths.
    #[arbitrary(with = gens::u8_range(0..=4))]
    first: u8,
    #[arbitrary(with = gens::u8_range(6..=10))]
    last: u8,
    start: [u8; 3],
    end: [u8; 3],
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Corner {
    #[arbitrary(with = gens::u8_range(0..=40))]
    left: u8,
    #[arbitrary(with = gens::u8_range(0..=40))]
    top: u8,
}

fn code([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn at(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Look {
    fn style(self) -> GradientStyle {
        use {HuePath as H, Interpolation as I, Spread as S};
        GradientStyle {
            interpolation: [I::Srgb, I::Oklab, I::Oklch][usize::from(self.interpolation)],
            hue: [H::Shorter, H::Longer, H::Increasing, H::Decreasing][usize::from(self.hue)],
            spread: [S::Pad, S::Repeat, S::Mirror][usize::from(self.spread)],
            ..GradientStyle::default()
        }
    }

    fn stops(self) -> Vec<Stop> {
        let stop = |tenths: u8, color| Stop {
            offset: f32::from(tenths) / 10.,
            color: code(color),
        };
        vec![stop(self.first, self.start), stop(self.last, self.end)]
    }

    fn source(self, style: Option<GradientStyle>) -> Source {
        let shape = SHAPES[usize::from(self.shape)];
        let (from, to, side) = match shape {
            GradientShape::Linear => (at(0.2, 0.5), at(0.7, 0.5), at(0.2, 1.)),
            _ => (at(0.5, 0.5), at(0.9, 0.5), at(0.5, 0.9)),
        };
        Source::Gradient {
            shape,
            from,
            to,
            side,
            stops: self.stops(),
            style,
        }
    }
}

fn document(source: Source) -> Document {
    let mut doc = Document::default();
    let mut node = Node {
        id: "art".into(),
        name: "art".into(),
        kind: Kind::Rectangle,
        page_id: doc.pages[0].id.clone(),
        width: VIEW.width,
        height: VIEW.height,
        ..Node::default()
    };
    node.appearance.fills = vec![Paint {
        source,
        ..Paint::default()
    }];
    doc.roots.push(node.id.clone());
    doc.nodes.insert(node.id.clone(), node);
    doc
}

fn draw(source: Source, view: Rect) -> Vec<u8> {
    let doc = document(source);
    ink_scene::raster(&doc, &ink_scene::resolve(&doc), view, 1.).unwrap()
}

fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let start = (y * SIDE + x) * 4;
    pixels[start..start + 4].try_into().unwrap()
}

/// The largest difference of any channel.
fn apart(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

/// Files from before styles read and write the same, and a style that changes nothing draws the
/// same bytes.
#[tear_pbt::test]
fn plain_gradients_stay_as_they_were(look: Look) {
    let old = look.source(None);
    let saved = serde_json::to_value(&old).unwrap();
    prop_assert!(saved.get("style").is_none());
    prop_assert_eq!(&serde_json::from_value::<Source>(saved).unwrap(), &old);

    let empty = GradientStyle {
        hue: look.style().hue,
        ..GradientStyle::default()
    };
    prop_assert!(draw(old, VIEW) == draw(look.source(Some(empty)), VIEW));
}

/// The two ways to draw a gradient agree where both can.
#[tear_pbt::test]
fn dithering_stays_next_to_the_exact_color(look: Look) {
    let dithered = GradientStyle {
        dither: true,
        ..GradientStyle::default()
    };
    // Both hard ends of an angular gradient meet on one line, where rounding picks a side.
    let mut look = look;
    look.shape %= 2;
    let plain = draw(look.source(None), VIEW);
    let noisy = draw(look.source(Some(dithered)), VIEW);
    prop_assert!(apart(&plain, &noisy) <= 2);
}

#[tear_pbt::test]
fn one_color_has_nothing_to_dither(look: Look, color: [u8; 3]) {
    let mut look = look;
    (look.start, look.end) = (color, color);
    let style = GradientStyle {
        dither: true,
        ..GradientStyle::default()
    };
    let pixels = draw(look.source(Some(style)), VIEW);
    let [r, g, b] = color;
    prop_assert!(pixels.chunks_exact(4).all(|pixel| pixel == [r, g, b, 255]));
}

#[tear_pbt::test]
fn dithering_adds_levels_between_close_colors(level: u8) {
    let level = level.min(253);
    let look = Look {
        shape: 0,
        interpolation: 1,
        hue: 0,
        spread: 0,
        first: 0,
        last: 10,
        start: [level; 3],
        end: [level + 2; 3],
    };
    let style = GradientStyle {
        dither: true,
        ..GradientStyle::default()
    };
    let pixels = draw(look.source(Some(style)), VIEW);
    let mixed = (0..SIDE).any(|x| {
        let first = pixel(&pixels, x, 0);
        (1..SIDE).any(|y| pixel(&pixels, x, y) != first)
    });
    prop_assert!(mixed, "every column is one color");
}

/// The canvas draws in tiles. The dither pattern and the repeats have to continue across them.
#[tear_pbt::test]
fn pieces_match_the_whole(look: Look, corner: Corner) {
    let style = GradientStyle {
        dither: true,
        ..look.style()
    };
    let whole = draw(look.source(Some(style.clone())), VIEW);
    let part = Rect {
        x: corner.left.into(),
        y: corner.top.into(),
        width: 24.,
        height: 24.,
    };
    let piece = draw(look.source(Some(style)), part);
    let differing = (0..24 * 24)
        .filter(|index| {
            let (x, y) = (index % 24, index / 24);
            let there = pixel(&whole, x + part.x as usize, y + part.y as usize);
            apart(&piece[index * 4..index * 4 + 4], &there) > 1
        })
        .count();
    // A hard edge between two repeats can round one row of pixels to its other side.
    prop_assert!(differing <= 24, "{differing} pixels differ");
}

#[tear_pbt::test]
fn stops_keep_their_colors(look: Look) {
    let stops = look.stops();
    let style = GradientStyle {
        spread: Spread::Pad,
        ..look.style()
    };
    let ramp = Ramp::new(&stops, &style, None);
    for (stop, color) in stops.iter().zip([look.start, look.end]) {
        let found = ramp.at(stop.offset);
        for (found, wanted) in found.into_iter().zip(color) {
            prop_assert!((found * 255. - f32::from(wanted)).abs() < 1.);
        }
    }
}

/// OKLab changes lightness evenly, which mixing the codes doesn't.
#[tear_pbt::test]
fn lightness_is_even(look: Look) {
    let stops = look.stops();
    let style = GradientStyle {
        interpolation: Interpolation::Oklab,
        ..GradientStyle::default()
    };
    let ramp = Ramp::new(&stops, &style, None);
    let lightness = |share: f32| {
        let offset = stops[0].offset + (stops[1].offset - stops[0].offset) * share;
        let [r, g, b, _] = ramp.at(offset);
        to_oklab([r, g, b], None)[0]
    };
    let even = (lightness(0.) + lightness(1.)) / 2.;
    prop_assert!((lightness(0.5) - even).abs() < 0.03);
}

/// OKLCH turns through the hues, so two vivid colors have a vivid one between them.
#[tear_pbt::test(runs = 1)]
fn oklch_stays_vivid(_once: u8) {
    let stops = [("#FF0000", 0.), ("#0000FF", 1.)].map(|(color, offset)| Stop {
        offset,
        color: color.into(),
    });
    let chroma = |interpolation, hue| {
        let style = GradientStyle {
            interpolation,
            hue,
            ..GradientStyle::default()
        };
        let [r, g, b, _] = Ramp::new(&stops, &style, None).at(0.5);
        let [_, a, b] = to_oklab([r, g, b], None);
        (a.hypot(b), g)
    };
    let (straight, _) = chroma(Interpolation::Oklab, HuePath::Shorter);
    let (short, low) = chroma(Interpolation::Oklch, HuePath::Shorter);
    let (_, high) = chroma(Interpolation::Oklch, HuePath::Longer);
    prop_assert!(short > straight + 0.03, "{short} and {straight}");
    prop_assert!(high > low + 0.3, "the longer way passes green");
}

/// Repeats start at the first stop, and every format gets the same ones.
#[tear_pbt::test]
fn repeats_come_back(look: Look, share: u8) {
    let stops = look.stops();
    let length = stops[1].offset - stops[0].offset;
    // Clear of the hard edges.
    let place = 0.05 + f32::from(share) / 255. * 0.9;
    let offset = stops[0].offset + length * place;
    for (spread, period) in [(Spread::Repeat, length), (Spread::Mirror, length * 2.)] {
        let style = GradientStyle {
            spread,
            ..look.style()
        };
        let ramp = Ramp::new(&stops, &style, None);
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02);
        let once = ramp.at(offset);
        for turns in [-2., -1., 1., 3.] {
            prop_assert!(near(ramp.at(offset + period * turns), once));
        }
        if spread == Spread::Mirror {
            let back = stops[1].offset + length * (1. - place);
            prop_assert!(near(ramp.at(back), once));
        }
        let plain = ramp.plain();
        prop_assert!(plain.repeats && (plain.length - period).abs() < 1e-4);
        prop_assert!(
            plain
                .stops
                .windows(2)
                .all(|pair| pair[0].offset <= pair[1].offset)
        );
        let last = plain.stops.len() - 1;
        prop_assert_eq!([plain.stops[0].offset, plain.stops[last].offset], [0., 1.]);
    }
}

/// Every point of a diamond's edge between two corners has the last color, and a circle doesn't.
#[tear_pbt::test]
fn a_diamond_has_straight_edges(look: Look) {
    let mut look = look;
    look.shape = 1;
    (look.first, look.last) = (0, 10);
    (look.start, look.end) = ([0; 3], [255; 3]);
    let diamond = |diamond| GradientStyle {
        diamond,
        dither: true,
        ..GradientStyle::default()
    };
    // The corners are 25.6 pixels from the middle, so this is halfway along an edge.
    let inside = 32 + 13;
    let straight = draw(look.source(Some(diamond(true))), VIEW);
    let round = draw(look.source(Some(diamond(false))), VIEW);
    prop_assert!(pixel(&straight, inside, inside)[0] >= 253);
    prop_assert!(pixel(&round, inside, inside)[0] < 220);
    prop_assert!(apart(&pixel(&straight, 44, 32), &pixel(&round, 44, 32)) <= 8);
}

#[tear_pbt::test]
fn free_points_show_their_colors(look: Look, dither: bool, corner: Corner) {
    let style = GradientStyle {
        dither,
        interpolation: look.style().interpolation,
        points: vec![
            at(f32::from(corner.left / 2) / 64. + 0.5 / 64., 0.5 / 64.),
            at(50.5 / 64., f32::from(corner.top) / 64. + 0.5 / 64.),
        ],
        ..GradientStyle::default()
    };
    let pixels = draw(look.source(Some(style)), VIEW);
    let first = pixel(&pixels, usize::from(corner.left / 2), 0);
    let second = pixel(&pixels, 50, corner.top.into());
    prop_assert!(apart(&first[..3], &look.start) <= 1);
    prop_assert!(apart(&second[..3], &look.end) <= 1);
    prop_assert!(pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));
}

/// See-through colors never leave a pixel brighter than its alpha allows, and clear ends add no
/// color of their own.
#[tear_pbt::test]
fn clear_ends_add_no_color(look: Look) {
    let mut look = look;
    (look.start, look.end) = ([255, 0, 0], [0; 3]);
    let mut source = look.source(Some(look.style()));
    source.stops_mut().unwrap()[1].color = "#00FF0000".into();
    let pixels = draw(source, VIEW);
    for pixel in pixels.chunks_exact(4).filter(|pixel| pixel[3] > 32) {
        prop_assert!(pixel[0] >= 240 && pixel[1] <= 16, "{pixel:?}");
    }
}

#[tear_pbt::test]
fn styles_are_saved_and_checked(look: Look) {
    let style = GradientStyle {
        dither: true,
        points: vec![at(0.1, 0.2), at(0.8, 0.9)],
        ..look.style()
    };
    let doc = document(look.source(Some(style)));
    let node = &doc.nodes["art"];
    let saved = serde_json::to_string(node).unwrap();
    prop_assert_eq!(&serde_json::from_str::<Node>(&saved).unwrap(), node);
    prop_assert!(node.appearance.validate().is_ok());

    let check = |shape: &str, style: serde_json::Value| {
        let source = json!({
            "type": "gradient", "shape": shape, "stops": look.stops(), "style": style,
            "from": at(0., 0.), "to": at(1., 0.), "side": at(0., 1.),
        });
        let source: Source = serde_json::from_value(source).unwrap();
        document(source).nodes["art"].appearance.validate()
    };
    prop_assert!(check("radial", json!({"diamond": true})).is_ok());
    prop_assert!(check("linear", json!({"interpolation": "oklch", "hue": "longer"})).is_ok());
    let points = json!([{"x": 0, "y": 0}, {"x": 1, "y": 1}]);
    prop_assert!(check("linear", json!({"points": points})).is_ok());
    prop_assert!(check("linear", json!({"diamond": true})).is_err());
    prop_assert!(check("radial", json!({"diamond": true, "points": points})).is_err());
    prop_assert!(check("linear", json!({"points": [{"x": 0, "y": 0}]})).is_err());
}

#[tear_pbt::test]
fn exports_follow_the_style(look: Look) {
    let svg = |source: Source| {
        let doc = document(source);
        let scene = ink_scene::resolve(&doc);
        ink_scene::svg(&doc, &scene, None).unwrap()
    };
    let html = |source: Source| {
        let doc = document(source);
        let scene = ink_scene::resolve(&doc);
        ink_scene::html(&doc, &scene, &[]).unwrap().markup
    };
    let mut look = look;
    look.shape %= 2;
    let source = look.source(Some(look.style()));
    let repeats = look.style().spread != Spread::Pad;
    prop_assert_eq!(
        svg(source.clone()).contains("spreadMethod=\"repeat\""),
        repeats
    );
    prop_assert_eq!(html(source).contains("repeating-"), repeats);
    prop_assert!(!svg(look.source(None)).contains("spreadMethod"));

    look.shape = 1;
    let diamond = GradientStyle {
        diamond: true,
        ..look.style()
    };
    prop_assert!(svg(look.source(Some(diamond.clone()))).contains("<image"));
    prop_assert!(html(look.source(Some(diamond))).contains("<image"));
}
