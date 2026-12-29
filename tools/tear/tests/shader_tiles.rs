//! Shaders that read other pixels look the same in tiles as in one picture.

use ink_model::{Document, Effect, EffectKind, Kind, Node, Paint, Shader, Source};
use ink_scene::{raster, resolve, tile};
use serde_json::json;
use tear_pbt::prelude::*;

/// Document pixels along each side of the picture, which is cut into tiles down the middle.
const SIDE: u32 = 128;
const COLORS: [&str; 4] = ["#E4572E", "#17BEBB", "#FFC914", "#2E282A"];

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Offset {
    #[arbitrary(with = gens::u8_range(0..=80))]
    x: u8,
    #[arbitrary(with = gens::u8_range(0..=80))]
    y: u8,
}

impl Offset {
    /// Reads both ways, up to 40 pixels.
    fn pixels(self) -> [f32; 2] {
        [self.x, self.y].map(|side| f32::from(side) - 40.)
    }
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Spot {
    #[arbitrary(with = gens::u8_range(0..=100))]
    x: u8,
    #[arbitrary(with = gens::u8_range(0..=100))]
    y: u8,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Zoom {
    #[arbitrary(with = gens::u8_range(1..=3))]
    level: u8,
}

fn moved(sampler: &str, offset: Offset) -> Shader {
    let [x, y] = offset.pixels();
    Shader::from_glsl(&format!(
        "precision highp float;
uniform vec2 uResolution;
uniform sampler2D {sampler};
void main() {{
    gl_FragColor = texture2D({sampler}, (gl_FragCoord.xy + vec2({x:.1}, {y:.1})) / uResolution);
}}"
    ))
}

fn waved(offset: Offset) -> Shader {
    let [x, y] = offset.pixels();
    Shader::from_glsl(&format!(
        "precision highp float;
uniform vec2 uResolution;
uniform sampler2D uLayer;
void main() {{
    vec2 p = gl_FragCoord.xy;
    p += vec2({x:.1}, {y:.1}) * sin(p.yx * 0.07);
    gl_FragColor = texture2D(uLayer, p / uResolution);
}}"
    ))
}

fn node(id: &str, kind: Kind, [x, y, width, height]: [f32; 4], color: Option<&str>) -> Node {
    let mut node = Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        ..Node::default()
    };
    if let Some(color) = color {
        node.fill = serde_json::from_value(json!({"type": "solid", "color": color})).unwrap();
    }
    node
}

fn block(index: usize, spot: Spot) -> Node {
    let place = [f32::from(spot.x), f32::from(spot.y), 24., 20.];
    let color = COLORS[index % COLORS.len()];
    node(
        &format!("block-{index}"),
        Kind::Rectangle,
        place,
        Some(color),
    )
}

fn with_effects(mut node: Node, shaders: impl IntoIterator<Item = Shader>) -> Node {
    node.appearance.effects = shaders
        .into_iter()
        .map(|shader| Effect {
            visible: true,
            kind: EffectKind::Shader(shader),
        })
        .collect();
    node
}

/// Puts layers in the last frame added, or on the page when there is none.
#[derive(Default)]
struct Page {
    document: Document,
    parents: Vec<String>,
}

impl Page {
    fn add(&mut self, mut node: Node) {
        node.page_id = self.document.pages[0].id.clone();
        let siblings = match self.parents.last() {
            Some(parent) => &mut self.document.nodes.get_mut(parent).unwrap().children,
            None => &mut self.document.roots,
        };
        siblings.push(node.id.clone());
        self.document.nodes.insert(node.id.clone(), node);
    }

    fn open(&mut self, node: Node) {
        let id = node.id.clone();
        self.add(node);
        self.parents.push(id);
    }

    fn close(&mut self) {
        self.parents.pop();
    }
}

/// The largest difference between one picture and the same one put together from four tiles.
fn seam(document: &Document, zoom: Zoom) -> u8 {
    let scene = resolve(document);
    let scale = f32::from(zoom.level);
    let side = SIDE * u32::from(zoom.level);
    let view = ink_model::Rect {
        x: 0.,
        y: 0.,
        width: SIDE as f32,
        height: SIDE as f32,
    };
    let whole = raster(document, &scene, view, scale).unwrap();
    let part = side / 2;
    let row = part as usize * 4;
    let mut most = 0;
    for (left, top) in [(0, 0), (part, 0), (0, part), (part, part)] {
        let pixels = tile(&scene, scale, [left as i32, top as i32], [part; 2])
            .unwrap()
            .unwrap_or_else(|| vec![0; row * part as usize]);
        for (y, line) in pixels.chunks_exact(row).enumerate() {
            let start = ((top as usize + y) * side as usize + left as usize) * 4;
            for (a, b) in line.iter().zip(&whole[start..start + row]) {
                most = most.max(a.abs_diff(*b));
            }
        }
    }
    most
}

/// Reading between pixels rounds a little differently from another origin.
const ROUNDING: u8 = 3;

const CARD: [f32; 4] = [4., 4., 120., 120.];

#[tear_pbt::test]
fn effects_read_the_layer_past_a_tile(blocks: [Spot; 4], by: Offset, wave: bool, zoom: Zoom) {
    let shader = if wave { waved(by) } else { moved("uLayer", by) };
    let mut page = Page::default();
    let card = node("card", Kind::Frame, CARD, Some("#F4F1DE"));
    page.open(with_effects(card, [shader]));
    for (index, spot) in blocks.into_iter().enumerate() {
        page.add(block(index, spot));
    }
    prop_assert!(seam(&page.document, zoom) <= ROUNDING);
}

/// The first shader has to run far enough out for the second one to read, in one layer or two.
#[tear_pbt::test]
fn shaders_read_what_others_drew(
    blocks: [Spot; 4],
    first: Offset,
    second: Offset,
    nested: bool,
    zoom: Zoom,
) {
    let mut page = Page::default();
    let outer = node("outer", Kind::Frame, CARD, Some("#F4F1DE"));
    let inner = node("inner", Kind::Frame, [0., 0., 120., 120.], Some("#81B29A"));
    let (first, second) = (moved("uLayer", first), moved("uLayer", second));
    if nested {
        page.open(with_effects(outer, [second]));
        page.open(with_effects(inner, [first]));
    } else {
        page.open(with_effects(outer, [first, second]));
    }
    for (index, spot) in blocks.into_iter().enumerate() {
        page.add(block(index, spot));
    }
    prop_assert!(seam(&page.document, zoom) <= ROUNDING);
}

/// The blocks are on the page itself, so some are in no tile the pane reads them from.
#[tear_pbt::test]
fn fills_read_the_backdrop_past_a_tile(blocks: [Spot; 4], by: Offset, clipped: bool, zoom: Zoom) {
    let mut page = Page::default();
    page.add(node(
        "sky",
        Kind::Rectangle,
        [0., 0., 128., 128.],
        Some("#3D405B"),
    ));
    for (index, spot) in blocks.into_iter().enumerate() {
        page.add(block(index, spot));
    }
    if clipped {
        let mut frame = node("frame", Kind::Frame, [10., 10., 100., 100.], None);
        frame.clip = true;
        page.open(frame);
    }
    let mut pane = node("pane", Kind::Rectangle, CARD, None);
    pane.appearance.fills = vec![Paint {
        source: Source::Shader {
            shader: moved("uBackdrop", by),
        },
        ..Paint::default()
    }];
    page.add(pane);
    if clipped {
        page.close();
    }
    prop_assert!(seam(&page.document, zoom) <= ROUNDING);
}

/// The padding has a limit, so a shader that reads across a huge layer still draws every tile.
#[tear_pbt::test]
fn far_reads_stay_bounded(blocks: [Spot; 4]) {
    let mirror = "precision highp float;
uniform vec2 uResolution;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;
void main() {
    vec2 at = 1.0 - gl_FragCoord.xy / uResolution;
    gl_FragColor = vec4(mix(texture2D(uLayer, at).rgb, texture2D(uBackdrop, at).rgb, 0.5), 1.0);
}";
    let mut page = Page::default();
    let place = [-20_000., -20_000., 40_000., 40_000.];
    let card = node("card", Kind::Frame, place, Some("#F4F1DE"));
    page.open(with_effects(card, [Shader::from_glsl(mirror)]));
    for (index, spot) in blocks.into_iter().enumerate() {
        page.add(block(index, spot));
    }
    let drawn = tile(&resolve(&page.document), 1., [0, 0], [256; 2]).unwrap();
    prop_assert!(drawn.is_some_and(|pixels| pixels.chunks_exact(4).all(|pixel| pixel[3] == 255)));
}

#[tear_pbt::test]
fn linked_content_has_a_transparent_border(zoom: Zoom) {
    let mut shader = Shader::from_pen(json!({"type": "shader", "url": "border.glsl"}));
    shader.linked_code = Some(
        "precision highp float;
         /** @content */ uniform sampler2D art;
         void main() {
             vec2 uv = (floor(gl_FragCoord.xy) - 1.0) / 4.0;
             gl_FragColor = texture2D(art, uv);
         }"
        .into(),
    );
    let mut page = Page::default();
    let card = node("card", Kind::Rectangle, [0., 0., 8., 8.], Some("#FFFFFF"));
    page.add(with_effects(card, [shader]));
    let scale = u32::from(zoom.level);
    let side = 8 * scale;
    let scene = resolve(&page.document);
    let pixels = tile(&scene, scale as f32, [0, 0], [side; 2])
        .unwrap()
        .unwrap();
    let coverage = [0u16, 1, 2, 2, 2, 1, 0, 0];
    for (i, pixel) in pixels.chunks_exact(4).enumerate() {
        let x = i as u32 % side / scale;
        let y = (side - 1 - i as u32 / side) / scale;
        let alpha = (255 * coverage[x as usize] * coverage[y as usize] + 2) / 4;
        prop_assert!(pixel[3].abs_diff(alpha as u8) <= 1);
    }
}

/// A linked fragment returns premultiplied colours. Only blue depends on the device's sine.
#[tear_pbt::test]
fn linked_noise_keeps_tile_coordinates_and_alpha(zoom: Zoom) {
    let mut shader = Shader::from_pen(json!({"type": "shader", "url": "grain.glsl"}));
    shader.linked_code = Some(
        "precision highp float;
         /** @resolution */ uniform vec2 size;
         void main() {
             vec2 p = gl_FragCoord.xy / size;
             float grain = fract(sin(dot(floor(gl_FragCoord.xy), vec2(5.3, 19.7))) * 19001.0);
             gl_FragColor = vec4(p * 0.5, grain, 0.5);
         }"
        .into(),
    );
    let mut page = Page::default();
    let mut card = node("card", Kind::Rectangle, [0., 0., 128., 128.], None);
    card.appearance.fills = vec![Paint {
        source: Source::Shader { shader },
        ..Paint::default()
    }];
    page.add(card);
    let scene = resolve(&page.document);
    let pixels = tile(&scene, 1., [17, 26], [73, 51]).unwrap().unwrap();
    let mut blue = (255, 0);
    for (i, pixel) in pixels.chunks_exact(4).enumerate() {
        let x = 17 + (i % 73) as u8;
        let y = 26 + (i / 73) as u8;
        prop_assert!(pixel[0].abs_diff(2 * x + 1) <= 2);
        prop_assert!(pixel[1].abs_diff(255 - 2 * y) <= 2);
        prop_assert_eq!(pixel[3], 128);
        blue = (blue.0.min(pixel[2]), blue.1.max(pixel[2]));
    }
    prop_assert!(blue.0 < 5 && blue.1 == 255);
    prop_assert!(seam(&page.document, zoom) <= ROUNDING);
}

fn grain_page() -> Page {
    let mut shader = Shader::from_pen(json!({"type": "shader", "url": "speckle.glsl"}));
    shader.linked_code = Some(
        "precision highp float;
         void main() {
             float n = fract(sin(dot(gl_FragCoord.xy, vec2(5.3, 19.7))) * 19001.0);
             gl_FragColor = vec4(n, 1.0 - n, 0.0, 1.0);
         }"
        .into(),
    );
    let mut page = Page::default();
    let mut card = node("card", Kind::Rectangle, [0., 0., 400., 300.], None);
    card.appearance.fills = vec![Paint {
        source: Source::Shader { shader },
        ..Paint::default()
    }];
    page.add(card);
    page
}

#[tear_pbt::test]
fn linked_grain_matches_a_crop_of_the_whole_layer(spot: Spot) {
    let page = grain_page();
    let scene = resolve(&page.document);
    let whole = tile(&scene, 1., [0, 0], [400, 300]).unwrap().unwrap();
    let x = usize::from(spot.x) * 3;
    let y = usize::from(spot.y) * 2;
    let part = tile(&scene, 1., [x as i32, y as i32], [97, 81])
        .unwrap()
        .unwrap();
    for (row, pixels) in part.chunks_exact(97 * 4).enumerate() {
        let start = ((y + row) * 400 + x) * 4;
        prop_assert!(pixels == &whole[start..start + pixels.len()]);
    }
}

/// Captures can wait longer for a cold graphics device than canvas tiles can.
#[tear_pbt::test(runs = 8)]
fn linked_grain_agrees_across_concurrent_tile_and_capture(spot: Spot) {
    let page = grain_page();
    let scene = resolve(&page.document);
    let origin = [i32::from(spot.x) * 3, i32::from(spot.y) * 2];
    let view = ink_model::Rect {
        x: origin[0] as f32,
        y: origin[1] as f32,
        width: 97.,
        height: 81.,
    };
    let draw_tile = || tile(&scene, 1., origin, [97, 81]).unwrap().unwrap();
    let (first, capture) = std::thread::scope(|scope| {
        let capture = scope.spawn(|| raster(&page.document, &scene, view, 1.).unwrap());
        (draw_tile(), capture.join().unwrap())
    });
    prop_assert!(first == capture);
    prop_assert!(draw_tile() == first);
}

#[tear_pbt::test(runs = 8)]
fn linked_photo_size_follows_the_layer(red: u8, noise: bool) {
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    let mut shader = Shader::from_pen(json!({
        "type": "shader", "url": "detail.glsl", "uniforms": {"photo": "a.png"}
    }));
    let grain = if noise {
        "fract(sin(gl_FragCoord.x) * 13171.0)"
    } else {
        "0.5"
    };
    shader.linked_code = Some(
        format!(
            "precision highp float;
         uniform sampler2D photo;
         void main() {{
             vec2 size = vec2(textureSize(photo, 0));
             vec4 pixel = texture2D(photo, vec2(0.5) / size);
             gl_FragColor = vec4(pixel.r, size.x / 1024.0, {grain}, 1.0);
         }}"
        )
        .into(),
    );
    shader.image_uniforms = vec!["photo".into()];
    shader.images = vec![Some("a".into())];
    let mut page = Page::default();
    let mut card = node("card", Kind::Rectangle, [0., 0., 400., 300.], None);
    card.appearance.fills = vec![Paint {
        source: Source::Shader { shader },
        ..Paint::default()
    }];
    page.add(card);
    let red = red.min(252);
    let pixels = RgbaImage::from_fn(1024, 1024, |x, _| {
        Rgba([red + (x % 2) as u8 * 3, 0, 0, 255])
    });
    let mut data = Cursor::new(Vec::new());
    pixels.write_to(&mut data, ImageFormat::Png).unwrap();
    page.document.assets.insert(
        "a".into(),
        ink_model::Asset {
            mime: "image/png".into(),
            data: data.into_inner().into(),
        },
    );
    let scene = resolve(&page.document);
    for (scale, expected) in [(1., [red + 1, 128]), (2., [red, 255]), (1., [red + 1, 128])] {
        let part = tile(&scene, scale, [23, 51], [8, 8]).unwrap().unwrap();
        prop_assert_eq!(&part[..2], &expected);
    }
}

#[tear_pbt::test]
fn linked_noise_refreshes_image_channels(red: u8, green: u8) {
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    let mut shader = Shader::from_pen(json!({
        "type": "shader", "url": "photo.glsl",
        "uniforms": {"photo": "a.png", "mask": "b.png"}
    }));
    shader.linked_code = Some(
        "precision highp float;
         uniform sampler2D photo;
         uniform sampler2D mask;
         void main() {
             float grain = fract(sin(gl_FragCoord.x) * 12356.0);
             vec2 uv = gl_FragCoord.xy / vec2(8.0, 8.0);
             vec2 dims = vec2(textureSize(photo, 0));
             gl_FragColor = vec4(texture2D(photo, uv).r, texture2D(mask, uv).g, grain, dims.y / 2.0);
         }"
        .into(),
    );
    shader.image_uniforms = vec!["photo".into(), "mask".into()];
    shader.images = vec![Some("a".into()), Some("b".into())];
    let mut page = Page::default();
    let mut card = node("card", Kind::Rectangle, [0., 0., 8., 8.], None);
    card.appearance.fills = vec![Paint {
        source: Source::Shader { shader },
        ..Paint::default()
    }];
    page.add(card);
    let picture = |r: u8, g: u8| {
        let map = RgbaImage::from_fn(1, 2, |_, y| {
            if y == 0 {
                Rgba([r, g, 0, 255])
            } else {
                Rgba([255 - r, 255 - g, 0, 255])
            }
        });
        let mut out = Cursor::new(Vec::new());
        map.write_to(&mut out, ImageFormat::Png).unwrap();
        ink_model::Asset {
            mime: "image/png".into(),
            data: out.into_inner().into(),
        }
    };
    page.document.assets.insert("b".into(), picture(0, green));
    for r in [red, 255 - red] {
        page.document.assets.insert("a".into(), picture(r, 0));
        page.document.validate().unwrap();
        let scene = resolve(&page.document);
        let pixels = tile(&scene, 1., [0, 0], [8, 8]).unwrap().unwrap();
        prop_assert_eq!(&pixels[..2], &[r, green]);
        prop_assert_eq!(pixels[3], 255);
        prop_assert_eq!(&pixels[224..226], &[255 - r, 255 - green]);
    }
}
