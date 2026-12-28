//! Shapes that turn into others, strokes that draw themselves, layers that follow a path and layers
//! that tilt out of the page.

use ink_model::{
    Animation, Document, KeyValue, Kind, Node, Outline, Point, Rect, Route, animatable,
};
use ink_scene::{Scene, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const MS: f64 = 1000.;
const VIEW: Rect = Rect {
    x: 0.,
    y: 0.,
    width: 160.,
    height: 160.,
};

fn outline(text: &str) -> Outline {
    text.to_owned().try_into().unwrap()
}

/// A closed shape around 60, 60 with corners at growing angles, some of them rounded.
fn ring(sizes: &[u8], curved: bool) -> Outline {
    let count = sizes.len() as f32;
    let corner = |index: usize, more: f32| {
        let (sin, cos) = ((index as f32 + more) / count * std::f32::consts::TAU).sin_cos();
        let size = 20. + f32::from(sizes[index % sizes.len()] % 30);
        (60. + cos * size, 60. + sin * size)
    };
    let mut text = String::new();
    for index in 0..sizes.len() {
        let (x, y) = corner(index, 0.);
        if index == 0 {
            text = format!("M{x} {y}");
        } else if curved {
            let (a, b) = corner(index - 1, 0.4);
            text.push_str(&format!("Q{a} {b} {x} {y}"));
        } else {
            text.push_str(&format!("L{x} {y}"));
        }
    }
    outline(&(text + "Z"))
}

fn sizes(count: u8, seed: [u8; 8]) -> Vec<u8> {
    seed[..3 + usize::from(count % 6)].to_vec()
}

fn document(nodes: Vec<Node>) -> Document {
    let inside: Vec<_> = nodes
        .iter()
        .flat_map(|node| node.children.clone())
        .collect();
    let roots = nodes.iter().map(|node| node.id.clone());
    Document {
        id: "board".into(),
        roots: roots.filter(|id| !inside.contains(id)).collect(),
        nodes: nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4], color: &str) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: Some(serde_json::from_value(json!({ "type": "solid", "color": color })).unwrap()),
        ..Node::default()
    }
}

fn line(path: &str, color: &str, look: Value) -> Node {
    let mut node = layer("line", Kind::Path, [0., 0., 160., 160.], "#000000");
    node.fill = None;
    node.path = outline(path).path().clone();
    node.stroke = Some(serde_json::from_value(json!({ "color": color, "width": 6. })).unwrap());
    node.appearance = serde_json::from_value(json!({ "stroke": look })).unwrap();
    node
}

fn moving(mut node: Node, animation: Value) -> Node {
    let animation: Animation = serde_json::from_value(animation).unwrap();
    animation.check().unwrap();
    let motion = json!({ "go": animation });
    node.design.motion = serde_json::from_value(motion).unwrap();
    node
}

/// A track that holds one value.
fn held(property: &str, value: impl Into<Value>) -> Value {
    let value = value.into();
    json!({
        "property": property,
        "keys": [{ "at": 0, "value": value }, { "at": 1, "value": value }],
    })
}

fn pixels(scene: &Scene, view: Rect, scale: f32) -> Vec<u8> {
    ink_scene::raster(&Document::default(), scene, view, scale).unwrap()
}

fn alphas(pixels: &[u8]) -> Vec<u8> {
    pixels.iter().skip(3).step_by(4).copied().collect()
}

fn ink(pixels: &[u8]) -> u64 {
    alphas(pixels).into_iter().map(u64::from).sum()
}

/// Path data that Ink writes reads back as the same shape.
#[tear_pbt::test]
fn paths_read_back(count: u8, seed: [u8; 8], curved: bool, open: bool) {
    let mut shape = ring(&sizes(count, seed), curved);
    if open {
        shape = outline(shape.to_string().trim_end_matches('Z'));
    }
    prop_assert_eq!(&outline(&shape.to_string()), &shape);
    let key = KeyValue::Path(shape);
    let saved = serde_json::to_value(&key).unwrap();
    prop_assert_eq!(serde_json::from_value::<KeyValue>(saved).unwrap(), key);
}

/// Short and relative commands mean what the long ones do.
#[test]
fn short_commands_mean_the_same() {
    let same = |short: &str, long: &str| assert_eq!(outline(short), outline(long), "{short}");
    same("m10 10 20 0 0 20z", "M10 10L30 10L30 30Z");
    same("M10,10h20v20H10z", "M10 10L30 10L30 30L10 30Z");
    same("M0 0L10 0L10 10L0 0Z", "M0 0L10 0L10 10Z");
    same(
        "M0 0C0 5 5 10 10 10S20 5 20 0",
        "M0 0C0 5 5 10 10 10C15 10 20 5 20 0",
    );
    same("M1.5.5-2-3", "M1.5 0.5L-2 -3");
    let arc = outline("M0 10a10 10 0 1120 0");
    let end = arc.path().contours[0].anchors.last().unwrap().position;
    assert!((end.x - 20.).abs() < 1e-3 && (end.y - 10.).abs() < 1e-3);
    for wrong in ["M", "L0 0L1 1", "M0 0", "M0 0L1", "M0 0X1 1", "M0 0L1e30 0"] {
        assert!(Outline::try_from(wrong.to_owned()).is_err(), "{wrong}");
    }
}

/// A shape on its way to another one starts and ends as those shapes, and stays between them.
#[tear_pbt::test]
fn morphs_stay_between(
    counts: [u8; 2],
    seeds: [[u8; 8]; 2],
    curved: [bool; 2],
    backwards: bool,
    part: u8,
) {
    let from = ring(&sizes(counts[0], seeds[0]), curved[0]);
    let mut to = ring(&sizes(counts[1], seeds[1]), curved[1]);
    if backwards {
        let mut path = to.path().clone();
        for contour in &mut path.contours {
            contour.anchors.reverse();
            for anchor in &mut contour.anchors {
                std::mem::swap(&mut anchor.incoming, &mut anchor.outgoing);
            }
        }
        to = Outline::new(&path);
    }
    prop_assert_eq!(&from.toward(&to, 0.), &from);
    prop_assert_eq!(&from.toward(&to, 1.), &to);
    let part = f32::from(part) / 255.;
    let between = from.toward(&to, part);
    prop_assert_eq!(between.path().contours.len(), 1);
    prop_assert!(between.path().contours[0].closed);
    for anchor in &between.path().contours[0].anchors {
        // Both shapes go round the same middle, at most 49 away from it.
        let far = (anchor.position.x - 60.).hypot(anchor.position.y - 60.);
        prop_assert!(far.is_finite() && far <= 50., "{far}");
    }

    // Close to an end, what is drawn is close to that end. Extra anchors change nothing.
    let draw = |shape: &Outline| {
        let mut node = layer("shape", Kind::Path, [0., 0., 120., 120.], "#000000");
        node.path = shape.path().clone();
        pixels(&resolve(&document(vec![node])), VIEW, 1.)
    };
    for (near, end) in [
        (from.toward(&to, 1e-4), &from),
        (from.toward(&to, 1. - 1e-4), &to),
    ] {
        let (a, b) = (alphas(&draw(&near)), alphas(&draw(end)));
        // Splitting a curve changes the rasterizer's subdivision and subpixel rounding.
        // Measure the area that moved per pixel of perimeter, including both sides.
        let changed: u64 = a
            .iter()
            .zip(&b)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let edges = |step: usize| -> u64 {
            b.iter()
                .zip(b.iter().skip(step))
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum()
        };
        let perimeter = edges(1) + edges(VIEW.width as usize);
        prop_assert!(
            changed * 10 <= perimeter,
            "changed {changed}, perimeter {perimeter}"
        );
    }
}

/// A shape with more contours keeps its holes, and the extra ones grow out of nothing.
#[test]
fn contours_without_a_partner_grow() {
    let plain = outline("M0 0L100 0L100 100L0 100Z");
    let holed = outline("M0 0L100 0L100 100L0 100ZM20 20L20 80L80 80L80 20Z");
    let ink_at = |part: f32| {
        let mut node = layer("shape", Kind::Path, [0., 0., 100., 100.], "#000000");
        node.path = plain.toward(&holed, part).path().clone();
        ink(&pixels(&resolve(&document(vec![node])), VIEW, 1.))
    };
    let all: Vec<_> = [0., 0.25, 0.5, 0.75, 1.].map(ink_at).into();
    assert!(all.windows(2).all(|pair| pair[1] < pair[0]), "{all:?}");
}

/// Playing a `path` track draws what a layer with that path draws.
#[tear_pbt::test]
fn a_shape_track_draws_its_shape(counts: [u8; 2], seeds: [[u8; 8]; 2], eighth: u8) {
    let [from, to] = [0, 1].map(|at| ring(&sizes(counts[at], seeds[at]), at == 1));
    let mut node = layer("shape", Kind::Path, [0., 0., 120., 120.], "#336699");
    node.path = from.path().clone();
    let part = f32::from(eighth % 9) / 8.;
    let shown = resolve(&document(vec![moving(
        node.clone(),
        json!({ "ms": MS, "tracks": [{ "property": "path", "keys": [
            { "at": 0, "value": from.to_string() }, { "at": 1, "value": to.to_string() },
        ] }] }),
    )]));
    let still = resolve(&document(vec![node.clone()]));
    prop_assert_eq!(pixels(&shown, VIEW, 1.), pixels(&still, VIEW, 1.));
    node.path = from.toward(&to, part).path().clone();
    let saved = resolve(&document(vec![node]));
    let shown = shown.at(f64::from(part) * MS);
    prop_assert_eq!(pixels(&shown, VIEW, 1.), pixels(&saved, VIEW, 1.));
}

/// The part of a line that shows is that part of the whole line, for plain, dashed and shaped
/// strokes.
#[tear_pbt::test]
fn a_line_draws_itself(ends: [u8; 2], look: u8, closed: bool) {
    let look = match look % 4 {
        0 => json!({}),
        1 => json!({ "dashes": [9., 5.] }),
        2 => json!({ "brush": { "kind": "nib", "angle": 30., "roundness": 0.4 } }),
        _ => json!({ "align": "inside" }),
    };
    let path = if closed {
        "M30 30L130 30L130 130L30 130Z"
    } else {
        "M20 80C60 -20 100 180 140 80"
    };
    let node = line(path, "#000000", look);
    let mut ends = ends.map(|end| f32::from(end % 17) / 16.);
    ends.sort_by(f32::total_cmp);
    let shown = |start: f32, end: f32| {
        let tracks = json!([held("draw.start", start), held("draw.end", end)]);
        let node = moving(node.clone(), json!({ "ms": MS, "tracks": tracks }));
        pixels(&resolve(&document(vec![node])).at(0.), VIEW, 1.)
    };
    let whole = pixels(&resolve(&document(vec![node.clone()])), VIEW, 1.);
    prop_assert_eq!(&shown(0., 1.), &whole);
    prop_assert_eq!(ink(&shown(ends[1], ends[0])), 0);
    let (part, all) = (shown(ends[0], ends[1]), ink(&whole));
    // Curves are measured in short straight pieces, which moves an edge by less than a pixel.
    let outside = alphas(&part).into_iter().zip(alphas(&whole));
    let outside: u64 = outside.map(|(a, b)| u64::from(a.saturating_sub(b))).sum();
    prop_assert!(outside <= all / 50, "{outside} of {all}");
    let rest = ink(&shown(0., ends[0])) + ink(&part) + ink(&shown(ends[1], 1.));
    prop_assert!(rest.abs_diff(all) <= all / 12, "{rest} is not {all}");
}

/// Boxes and ellipses draw their strokes in part too, also where a whole one is an area.
#[test]
fn every_outline_draws_itself() {
    let sides = json!({ "sides": [2., 8., 4., 12.] });
    for (kind, width, look) in [
        (Kind::Rectangle, 6., json!({})),
        (Kind::Rectangle, 6., sides),
        (Kind::Rectangle, 90., json!({})),
        (Kind::Frame, 6., json!({ "align": "outside" })),
        (Kind::Ellipse, 6., json!({})),
        (Kind::Ellipse, 90., json!({})),
    ] {
        let mut node = layer("box", kind, [30., 30., 80., 60.], "#000000");
        (node.fill, node.radius) = (None, 10.);
        let stroke = json!({ "color": "#000000", "width": width });
        node.stroke = Some(serde_json::from_value(stroke).unwrap());
        node.appearance = serde_json::from_value(json!({ "stroke": look })).unwrap();
        let drawn = |end: f32| {
            let track = held("draw.end", end);
            let node = moving(node.clone(), json!({ "ms": MS, "tracks": [track] }));
            ink(&pixels(&resolve(&document(vec![node])).at(0.), VIEW, 1.))
        };
        let all = [0., 0.25, 0.5, 0.75, 1.].map(drawn);
        assert_eq!(all[0], 0, "{kind:?} {width}");
        // A very wide line already covers the rest before it gets there.
        assert!(
            all.windows(2).all(|pair| pair[0] <= pair[1] + 300) && all[1] > 0,
            "{kind:?} {width} {all:?}"
        );
    }
}

/// Equal steps along a path are equally long, its ends are its ends, and a closed one goes round.
#[tear_pbt::test]
fn routes_have_an_even_pace(points: [[i8; 2]; 4], step: u8, closed: bool) {
    let [a, b, c, d] = points.map(|point| point.map(f32::from));
    let end = if closed { "Z" } else { "" };
    let text = format!(
        "M{} {}C{} {} {} {} {} {}{end}",
        a[0], a[1], b[0], b[1], c[0], c[1], d[0], d[1]
    );
    let route = Route {
        d: outline(&text),
        turn: true,
    };
    let Some(start) = route.at(0.) else {
        return;
    };
    prop_assert!((start.x - a[0]).abs() < 1e-3 && (start.y - a[1]).abs() < 1e-3);
    let last = route.at(1.).unwrap();
    let goal = if closed { a } else { d };
    prop_assert!((last.x - goal[0]).abs() < 1e-2 && (last.y - goal[1]).abs() < 1e-2);
    let share = f32::from(step) / 256.;
    let here = route.at(share).unwrap();
    prop_assert!(here.x.is_finite() && here.y.is_finite() && here.turn.is_finite());
    let round = route.at(share + 1.).unwrap();
    let goal = if closed { here } else { last };
    prop_assert!((round.x - goal.x).abs() < 0.1 && (round.y - goal.y).abs() < 0.1);
    // Nothing jumps: a short step is never longer than its share of the longest way there is.
    let longest = [(a, b), (b, c), (c, d), (d, a)];
    let longest: f32 = longest
        .iter()
        .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
        .sum();
    let next = route.at((share + 1. / 256.).min(1.)).unwrap();
    let moved = (next.x - here.x).hypot(next.y - here.y);
    prop_assert!(moved <= longest / 256. * 2.5 + 0.05, "{moved} of {longest}");
}

/// A route moves the middle of its layer from where it rests, and turns it when asked to.
#[tear_pbt::test]
fn routes_carry_a_layer(at: u8, to: [i8; 2], turn: bool, rotation: u8) {
    let [x, y] = to.map(f32::from);
    if x == 0. && y == 0. {
        return;
    }
    let mut node = layer("plane", Kind::Rectangle, [60., 70., 30., 10.], "#000000");
    node.rotation = f32::from(rotation);
    let rest = resolve(&document(vec![node.clone()]));
    let share = f32::from(at) / 255.;
    let shown = resolve(&document(vec![moving(
        node.clone(),
        json!({
            "ms": MS, "path": { "d": format!("M0 0L{x} {y}"), "turn": turn },
            "tracks": [held("along", share)],
        }),
    )]));
    prop_assert_eq!(pixels(&shown, VIEW, 1.), pixels(&rest, VIEW, 1.));
    let shown = shown.at(0.);
    let item = shown.get("plane").unwrap();
    let middle = item.to_world(Point { x: 15., y: 5. });
    prop_assert!((middle.x - 75. - x * share).abs() < 0.01);
    prop_assert!((middle.y - 75. - y * share).abs() < 0.01);
    let turned = if turn { y.atan2(x).to_degrees() } else { 0. };
    prop_assert!((item.node.rotation - node.rotation - turned).abs() < 0.01);
}

fn card() -> Vec<Node> {
    let mut card = layer("card", Kind::Frame, [40., 50., 80., 60.], "#3366CC");
    card.children = vec!["dot".into()];
    card.radius = 6.;
    let shadow = json!({ "x": 0., "y": 4., "blur": 8., "spread": 0., "color": "#00000080" });
    card.shadow = Some(serde_json::from_value(shadow).unwrap());
    vec![
        card,
        layer("dot", Kind::Ellipse, [50., 10., 20., 20.], "#FFCC00"),
    ]
}

fn tilted(x: f32, y: f32, distance: f32) -> Scene {
    let mut nodes = card();
    let tracks = json!([
        held("tilt.x", x),
        held("tilt.y", y),
        held("tilt.distance", distance),
    ]);
    nodes[0] = moving(nodes[0].clone(), json!({ "ms": MS, "tracks": tracks }));
    resolve(&document(nodes))
}

/// A tilt of nothing changes no pixel, and neither does a tilt while the page is at rest.
#[tear_pbt::test]
fn flat_layers_stay_the_same(x: i8, y: i8, distance: u8, turns: bool) {
    let still = pixels(&resolve(&document(card())), VIEW, 1.);
    let far = 100. + f32::from(distance) * 8.;
    let whole = if turns { 360. } else { 0. };
    prop_assert_eq!(
        &pixels(&tilted(whole, -whole, far).at(0.), VIEW, 1.),
        &still
    );
    let resting = tilted(f32::from(x), f32::from(y), far);
    prop_assert_eq!(&pixels(&resting, VIEW, 1.), &still);
}

/// The corners of a tilted card are where a perspective projection of a turned plane puts them, the
/// near side is taller than the far one, and nothing shows outside of what the layer says it covers.
#[tear_pbt::test]
fn tilts_have_perspective(x: i8, y: i8, distance: u8) {
    let (x, y) = (f32::from(x % 50), f32::from(y % 50));
    if x == 0. && y == 0. {
        return;
    }
    let far = 200. + f32::from(distance) * 4.;
    let mut node = layer("card", Kind::Rectangle, [40., 50., 80., 60.], "#000000");
    let tracks = json!([
        held("tilt.x", x),
        held("tilt.y", y),
        held("tilt.distance", far)
    ]);
    node = moving(node, json!({ "ms": MS, "tracks": tracks }));
    let scene = resolve(&document(vec![node])).at(0.);
    let drawn = alphas(&pixels(&scene, VIEW, 1.));
    let ((sin_x, cos_x), (sin_y, cos_y)) = (x.to_radians().sin_cos(), y.to_radians().sin_cos());
    // Where a point of the card shows, from first principles.
    let seen = |across: f32, down: f32| {
        let (turned, depth) = (across * cos_y, -across * sin_y);
        let (lowered, depth) = (down * cos_x - depth * sin_x, down * sin_x + depth * cos_x);
        let near = 1. - depth / far;
        [80. + turned / near, 80. + lowered / near]
    };
    let alpha = |[x, y]: [f32; 2]| drawn[y as usize * 160 + x as usize];
    for (across, down) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
        prop_assert_eq!(alpha(seen(across * 34., down * 24.)), 255);
        prop_assert_eq!(alpha(seen(across * 46., down * 36.)), 0);
    }
    let reach = scene.get("card").unwrap().reach;
    for (index, alpha) in drawn.iter().enumerate().filter(|(_, alpha)| **alpha > 0) {
        let (x, y) = ((index % 160) as f32, (index / 160) as f32);
        let inside = x + 1. >= reach.x - 0.01
            && y + 1. >= reach.y - 0.01
            && x <= reach.x + reach.width + 0.01
            && y <= reach.y + reach.height + 0.01;
        prop_assert!(inside, "{x} {y} shows {alpha} outside {reach:?}");
    }
    if x == 0. && y.abs() > 10. {
        let edge = |across: f32| seen(across, 30.)[1] - seen(across, -30.)[1];
        prop_assert_eq!(edge(-40.) > edge(40.), y > 0.);
    }
}

/// Tiles of a tilted card meet without a seam, at any zoom.
#[tear_pbt::test]
fn tilted_tiles_meet(x: i8, y: i8, cut: [u8; 2], zoom: u8) {
    let scale = [0.5, 1., 2., 3.][usize::from(zoom % 4)];
    let scene = tilted(f32::from(x), f32::from(y), 300.).at(0.);
    let side = (160. * scale) as u32;
    let whole = ink_scene::tile(&scene, scale, [0, 0], [side, side]).unwrap();
    let whole = whole.unwrap_or_else(|| vec![0; (side * side * 4) as usize]);
    let [left, top] = cut.map(|cut| 1 + u32::from(cut) % (side - 2));
    for (x, width) in [(0, left), (left, side - left)] {
        for (y, height) in [(0, top), (top, side - top)] {
            let size = [width, height];
            let part = ink_scene::tile(&scene, scale, [x as i32, y as i32], size).unwrap();
            let part = part.unwrap_or_else(|| vec![0; (width * height * 4) as usize]);
            for row in 0..height {
                let from = (((y + row) * side + x) * 4) as usize;
                let own = (row * width * 4) as usize;
                let length = (width * 4) as usize;
                let pairs = part[own..own + length]
                    .iter()
                    .zip(&whole[from..from + length]);
                // The two pictures round positions on their own.
                let worst = pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                prop_assert!(worst <= 3, "row {row} of {x} {y} is off by {worst}");
            }
        }
    }
}

/// Seen from the side, a card has no width. Past that, its back shows mirrored.
#[test]
fn cards_flip() {
    assert_eq!(ink(&pixels(&tilted(0., 90., 1000.).at(0.), VIEW, 1.)), 0);
    let yellow = |scene: &Scene| {
        let drawn = pixels(scene, VIEW, 1.);
        let found = drawn.chunks_exact(4).enumerate();
        let found = found.filter(|(_, pixel)| pixel[0] > 200 && pixel[1] > 150 && pixel[2] < 60);
        let places: Vec<_> = found.map(|(index, _)| index % 160).collect();
        places.iter().sum::<usize>() as f32 / places.len() as f32
    };
    let front = yellow(&tilted(0., 0., 1000.).at(0.));
    let back = yellow(&tilted(0., 180., 1000.).at(0.));
    assert!(
        (front - 99.5).abs() < 1. && (back - 59.5).abs() < 1.,
        "{front} {back}"
    );
}

/// The areas a change of moment names hold every pixel that changed, also in a tilted parent.
#[tear_pbt::test]
fn damage_holds_what_changed(from: u8, to: u8, inner: bool) {
    let mut nodes = card();
    let tilt = json!({ "ms": MS, "tracks": [{ "property": "tilt.y", "keys": [
        { "at": 0, "value": if inner { 50 } else { -60 } }, { "at": 1, "value": 50 },
    ] }] });
    nodes[0] = moving(nodes[0].clone(), tilt);
    if inner {
        let drift = json!({ "ms": MS, "tracks": [{ "property": "x", "keys": [
            { "at": 0, "value": 0 }, { "at": 1, "value": 60 },
        ] }] });
        nodes[1] = moving(nodes[1].clone(), drift);
    }
    let rest = resolve(&document(nodes));
    let [old, new] = [from, to].map(|at| rest.at(f64::from(at) / 255. * MS));
    let Some(areas) = new.damage(&old) else {
        return;
    };
    let (a, b) = (pixels(&old, VIEW, 1.), pixels(&new, VIEW, 1.));
    let pairs = a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate();
    for (index, _) in pairs.filter(|(_, (a, b))| a != b) {
        let (x, y) = ((index % 160) as f32, (index / 160) as f32);
        let holds = |area: &Rect| {
            x + 1. >= area.x
                && y + 1. >= area.y
                && x <= area.x + area.width
                && y <= area.y + area.height
        };
        prop_assert!(areas.iter().any(holds), "{x} {y} is not in {areas:?}");
    }
}

/// Commands that Ink can't play are refused, and what older files hold reads and saves unchanged.
#[test]
fn checks_say_what_is_wrong() {
    let check = |value: Value| match serde_json::from_value::<Animation>(value) {
        Ok(animation) => animation.check(),
        Err(error) => Err(error.to_string()),
    };
    let along = held("along", 0.5);
    assert!(check(json!({ "ms": 1, "tracks": [along] })).is_err());
    let route = json!({ "d": "M0 0L9 9" });
    assert!(check(json!({ "ms": 1, "tracks": [along], "path": route })).is_ok());
    let nowhere = json!({ "d": "M5 5L5 5" });
    assert!(check(json!({ "ms": 1, "tracks": [along], "path": nowhere })).is_err());
    for (property, value) in [
        ("path", json!("#FF0000")),
        ("path", json!(3)),
        ("fill", json!("M0 0L9 9")),
        ("x", json!("M0 0L9 9")),
        ("draw.end", json!(2)),
        ("tilt.distance", json!(0)),
        ("tilt.z", json!(1)),
    ] {
        let track = held(property, value.clone());
        assert!(
            check(json!({ "ms": 1, "tracks": [track] })).is_err(),
            "{property} {value}"
        );
    }
    let old = json!({ "tracks": [{ "property": "x", "keys": [
        { "at": 0.0, "value": 0.0 }, { "at": 1.0, "value": 8.0 },
    ] }], "ms": 500.0 });
    let read: Animation = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), old);
}

/// The timeline offers a shape only for paths, and a way along a path only where there is one.
#[test]
fn menus_offer_what_plays() {
    let offers = |node: &Node, path: &str| {
        let mut all = animatable(node).into_iter();
        all.any(|entry| entry.property.as_str() == path)
    };
    let square = layer("a", Kind::Rectangle, [0., 0., 9., 9.], "#000000");
    let path = line("M0 0L9 9", "#000000", json!({}));
    assert!(!offers(&square, "path") && offers(&path, "path"));
    assert!(!offers(&square, "draw.end") && offers(&path, "draw.end"));
    assert!(offers(&square, "tilt.x") && !offers(&square, "along"));
    let sent = moving(
        square,
        json!({ "ms": 1, "path": { "d": "M0 0L9 9" }, "tracks": [held("along", 0)] }),
    );
    assert!(offers(&sent, "along"));
}
