use image::{Rgb, RgbImage, RgbaImage};
use ink_model::{Document, Page, Rect};
use ink_owner::{Library, Owner, Reopen};
use serde_json::{Map, Value, json};
use tear_pbt::prelude::*;

/// Opens a design as a draft, closes it without edits and opens what is left.
fn reopened(document: Document) -> Option<Document> {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let owner = library.create(document).unwrap();
    let left = owner.close_for_restart().unwrap();
    drop(owner);
    match left {
        Reopen::Blank => None,
        Reopen::Stored(place) => Some((*library.open(&place).unwrap().snapshot().document).clone()),
        Reopen::Recovery(id) => panic!("a draft became recovery copy {id}"),
    }
}

#[path = "support/budget.rs"]
mod budget;
#[path = "drafts/chats.rs"]
mod chats;
#[path = "drafts/checkpoints.rs"]
mod checkpoints;
#[path = "drafts/grid_columns.rs"]
mod grid_columns;
#[path = "drafts/shader_batch.rs"]
mod shader_batch;
#[path = "drafts/shader_compiler.rs"]
mod shader_compiler;
#[path = "drafts/shader_controls.rs"]
mod shader_controls;
#[path = "drafts/starters.rs"]
mod starters;

/// A Pen file can hold only variables. Importing it must not lose them.
#[tear_pbt::test]
fn an_import_without_layers_is_kept(colors: Vec<[u8; 3]>) {
    let variables: Map<_, _> = colors
        .iter()
        .enumerate()
        .map(|(i, [r, g, b])| {
            let value = format!("#{r:02x}{g:02x}{b:02x}");
            (
                format!("color-{i}"),
                json!({"type": "color", "value": value}),
            )
        })
        .collect();
    let file = json!({"version": "2.9", "children": [], "variables": variables}).to_string();
    let (document, _) = ink_pen::read_pen(file.as_bytes(), "Tokens", None).unwrap();
    prop_assert_eq!(document.design.variables.len(), colors.len());
    let want = (!colors.is_empty()).then(|| document.clone());
    prop_assert_eq!(
        Owner::new(document.clone()).unwrap().dirty(),
        want.is_some()
    );
    prop_assert_eq!(reopened(document), want);
}

fn embedded(image: RgbImage) -> (String, Vec<u8>) {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::io::Cursor;

    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    (
        format!("data:image/png;base64,{}", STANDARD.encode(&png)),
        png,
    )
}

#[tear_pbt::test]
fn shader_stacks_survive_ink_and_pen(seed: u16, first_on: bool, tint: [u8; 3]) {
    use ink_model::{Blend, EffectKind, Source};

    let [r, g, b] = tint;
    let (url, png) = embedded(RgbImage::from_pixel(1, 1, Rgb(tint)));
    let shader = |slot: u8, enabled: bool| {
        json!({
            "type": "shader",
            "code": format!("precision mediump float;\nvoid main() {{ gl_FragColor = vec4(0.{slot}, 0.3, 0.7, 1.0); }}"),
            "enabled": enabled,
            "opacity": 0.625,
            "blendMode": "multiply",
            "settings": {
                "seed": seed, "tint": format!("#{r:02X}{g:02X}{b:02X}"),
                "mirror": first_on, "origin": [0.25, 0.75],
                "amount": 3.0_f64 / 19.0
            },
            "futureField": {"passes": [{"id": slot, "input": null}]}
        })
    };
    let mut fills = [shader(1, first_on), json!("#224466"), shader(2, !first_on)];
    let mut effects = [
        shader(3, !first_on),
        json!({"type": "blur", "radius": 4}),
        shader(4, first_on),
    ];
    fills[0]["fallback"] = json!(url);
    fills[0]["images"] = json!([null, {"url": url, "wrap": "clamp"}, null, url]);
    fills[0]["mask"] = json!({"url": url, "mode":"alpha"});
    effects[2]["fallback"] = json!({"url": url});
    let file = json!({"version": ink_pen::SCHEMA, "children": [{
        "type": "rectangle", "id": "art", "width": 80, "height": 60,
        "fill": fills, "effect": effects
    }]});
    let (imported, _) = ink_pen::read_pen(file.to_string().as_bytes(), "Shaders", None).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let ink = folder.path().join("art.ink");
    let pen = folder.path().join("art.pen");
    Owner::new(imported.clone()).unwrap().save_as(&ink).unwrap();
    let opened = Owner::open(&ink).unwrap().snapshot().document;
    ink_pen::export(&opened, &pen).unwrap();
    let (saved, _) = ink_pen::import(&pen).unwrap();

    for document in [&imported, opened.as_ref(), &saved] {
        let layer = &document.nodes["art"];
        let paints = &layer.appearance.fills;
        let stack = &layer.appearance.effects;
        prop_assert_eq!(paints.len(), fills.len());
        prop_assert_eq!(stack.len(), effects.len());
        prop_assert!(matches!(&paints[1].source, Source::Solid { color } if color == "#224466"));
        prop_assert!(matches!(stack[1].kind, EffectKind::LayerBlur(blur) if blur.radius == 4.));
        let fallback = |shader: &ink_model::Shader| {
            shader
                .fallback
                .as_ref()
                .map(|id| document.assets[id].data.as_ref())
        };
        for (i, visible) in [(0, first_on), (2, !first_on)] {
            let Source::Shader { shader } = &paints[i].source else {
                panic!("missing shader fill at {i}");
            };
            prop_assert_eq!(shader.pen(), fills[i]);
            prop_assert_eq!(fallback(shader), (i == 0).then_some(png.as_slice()));
            if i == 0 {
                let image = shader.fallback.clone();
                prop_assert_eq!(
                    shader.images.clone(),
                    vec![None, image.clone(), None, image.clone()]
                );
                prop_assert_eq!(shader.mask.clone(), image);
            }
            prop_assert_eq!(paints[i].visible, visible);
            prop_assert_eq!(paints[i].opacity, 0.625);
            prop_assert_eq!(paints[i].blend, Blend::Multiply);
            let EffectKind::Shader(shader) = &stack[i].kind else {
                panic!("missing shader effect at {i}");
            };
            prop_assert_eq!(shader.pen(), effects[i]);
            prop_assert_eq!(fallback(shader), (i == 2).then_some(png.as_slice()));
            prop_assert_eq!(stack[i].visible, !visible);
            prop_assert_eq!(shader.opacity, 0.625);
            prop_assert_eq!(shader.blend, Blend::Multiply);
        }
    }
}

fn pen_picture(fill: Value, effect: Value) -> (RgbaImage, Vec<String>) {
    let file = json!({"version": ink_pen::SCHEMA, "children": [{
        "type": "rectangle", "id": "art", "width": 16, "height": 16,
        "fill": fill, "effect": effect
    }]});
    let (doc, reports) = ink_pen::read_pen(file.to_string().as_bytes(), "Picture", None).unwrap();
    let area = Rect {
        width: 16.,
        height: 16.,
        ..Rect::default()
    };
    let pixels = ink_scene::raster(&doc, &ink_scene::resolve(&doc), area, 1.).unwrap();
    (RgbaImage::from_raw(16, 16, pixels).unwrap(), reports)
}

#[tear_pbt::test]
fn shader_image_edits_survive_export(tint: [u8; 3], remove_mask: bool) {
    use ink_model::{ShaderDetail, Source};

    let (old, _) = embedded(RgbImage::from_pixel(1, 1, Rgb(tint)));
    let (new, png) = embedded(RgbImage::from_pixel(1, 1, Rgb(tint.map(|c| !c))));
    let file = json!({"version":ink_pen::SCHEMA,"children":[{
        "id":"art","type":"rectangle","width":20,"height":20,
        "fill":{"type":"shader","code":"void main(){gl_FragColor=vec4(1.);}",
            "images":[null,{"url":old,"wrap":"clamp"}],
            "mask":{"url":old,"mode":"alpha"},"fallback":new}
    }]});
    let (mut doc, _) = ink_pen::read_pen(file.to_string().as_bytes(), "Art", None).unwrap();
    let layer = doc.nodes.get_mut("art").unwrap();
    let Source::Shader { shader } = &mut layer.appearance.fills[0].source else {
        panic!("missing shader");
    };
    let replacement = shader.fallback.clone().unwrap();
    shader.detail = ShaderDetail::Light;
    prop_assert!(shader.set_channel(1, replacement.clone()));
    shader.set_mask((!remove_mask).then_some(replacement));
    let folder = tempfile::tempdir().unwrap();
    let ink = folder.path().join("art.ink");
    let pen = folder.path().join("art.pen");
    Owner::new(doc).unwrap().save_as(&ink).unwrap();
    let opened = Owner::open(&ink).unwrap().snapshot().document;
    ink_pen::export(&opened, &pen).unwrap();
    let (saved, _) = ink_pen::import(&pen).unwrap();
    for (doc, detail) in [
        (opened.as_ref(), ShaderDetail::Light),
        (&saved, ShaderDetail::Full),
    ] {
        let Source::Shader { shader } = &doc.nodes["art"].appearance.fills[0].source else {
            panic!("lost shader");
        };
        prop_assert_eq!(shader.detail, detail);
        prop_assert_eq!(&shader.pen_ref()["images"][1]["wrap"], "clamp");
        prop_assert!(shader.images[0].is_none());
        let bytes = |id: &String| doc.assets[id].data.as_ref();
        prop_assert_eq!(shader.images[1].as_ref().map(bytes), Some(png.as_slice()));
        prop_assert_eq!(
            shader.mask.as_ref().map(bytes),
            (!remove_mask).then_some(png.as_slice())
        );
    }
}

#[tear_pbt::test]
fn shader_stills_composite_only_when_available(as_effect: bool, opacity: u8) {
    let (url, _) = embedded(RgbImage::from_pixel(1, 1, Rgb([255, 0, 0])));
    let mut shader = json!({"type": "shader", "opacity": f32::from(opacity) / 255.,
        "code": "void main(){while(true){} gl_FragColor=vec4(1.0);}"});
    let draw = |shader: &Value| {
        if as_effect {
            pen_picture(json!("#0000FF"), json!([shader])).0
        } else {
            pen_picture(json!(["#0000FF", shader]), json!([])).0
        }
    };
    prop_assert!(draw(&shader).pixels().all(|p| p.0 == [0, 0, 255, 255]));
    shader["fallback"] = url.into();
    let [r, g, b, a] = draw(&shader).get_pixel(8, 8).0;
    prop_assert!(r.abs_diff(opacity) <= 1 && b.abs_diff(255 - opacity) <= 1);
    prop_assert_eq!([g, a], [0, 255]);
}

#[tear_pbt::test]
fn shader_clock_pointer_and_uniforms_use_layer_space(red: u8, green: u8, blue: u8) {
    let file = json!({"version": ink_pen::SCHEMA, "children": [{
        "type":"rectangle", "id":"art", "x":17, "y":31, "width":16, "height":16,
        "fill":{"type":"shader", "uniforms":{"blue":{"value":f32::from(blue)/255.}},
            "code":"void mainImage(out vec4 color, in vec2 coord) {
                vec2 uv = coord / iResolution.xy;
                color = vec4(iTime, iMouse.y / iResolution.y, blue, uv.x);
            }"}
    }]});
    let (doc, _) = ink_pen::read_pen(file.to_string().as_bytes(), "Preview", None).unwrap();
    let scene = ink_scene::resolve(&doc);
    prop_assert!(scene.has_motion() && scene.is_moving(2000.));
    let pointer = ink_model::Point {
        x: 17.,
        y: 47. - 16. * f32::from(green) / 255.,
    };
    let frame = scene.at_pointer(1000. * f64::from(red) / 255., Some(pointer));
    prop_assert!(!frame.damage(&scene).unwrap().is_empty());
    let pixels = ink_scene::raster(&doc, &frame, scene.get("art").unwrap().bounds, 1.).unwrap();
    let pixel = &pixels[60..64];
    for (got, want) in pixel.iter().zip([red, green, blue, 247]) {
        prop_assert!(
            got.abs_diff(want) <= 1,
            "{pixel:?} != {:?}",
            [red, green, blue, 247]
        );
    }
}

#[tear_pbt::test]
fn shader_reads_layer_backdrop_channel_and_alpha_mask(blue: u8) {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let (url, _) = embedded(RgbImage::from_pixel(1, 1, Rgb([0, 0, blue])));
    let mask = RgbaImage::from_fn(16, 16, |x, _| {
        image::Rgba([255, 255, 255, if x < 8 { 0 } else { 255 }])
    });
    let mut png = Vec::new();
    mask.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let mask = format!("data:image/png;base64,{}", STANDARD.encode(png));
    let file = json!({"version": ink_pen::SCHEMA, "children":[
        {"type":"rectangle","id":"back","width":16,"height":16,"fill":"#00FF00"},
        {"type":"rectangle","id":"front","width":16,"height":16,"fill":"#FF0000",
        "effect":[{"type":"shader", "images":[null,null,null,url], "mask":mask,
            "code":"precision mediump float; varying vec2 vUv;
                void main() {
                    vec4 a = texture2D(uLayer, vUv);
                    vec4 b = texture2D(uBackdrop, vUv);
                    gl_FragColor = vec4(a.r, b.g, texture(iChannel3,vUv).b, 1.);
                }"}]}
    ]});
    let (doc, _) = ink_pen::read_pen(file.to_string().as_bytes(), "Inputs", None).unwrap();
    let scene = ink_scene::resolve(&doc);
    let pixels = ink_scene::raster(&doc, &scene, scene.get("front").unwrap().bounds, 1.).unwrap();
    prop_assert_eq!(&pixels[8..12], &[255, 0, 0, 255]);
    prop_assert_eq!(&pixels[48..52], &[255, 255, blue, 255]);
}

#[tear_pbt::test]
fn shader_limits_fall_back_without_losing_other_fills(depth: u8) {
    let (url, _) = embedded(RgbImage::from_pixel(1, 1, Rgb([255, 0, 0])));
    let n = 25 + usize::from(depth);
    for code in [
        format!(
            "void main(){{gl_FragColor=vec4({}1.0{});}}",
            "(".repeat(n),
            ")".repeat(n)
        ),
        format!(
            "void main(){{gl_FragColor=vec4({}1.0);}}",
            "1.0+".repeat(1100)
        ),
        format!(
            "{}void main(){{gl_FragColor=vec4(1.0);}}",
            " ".repeat(16384)
        ),
        "void main(){gl_FragColor=texture(iChannel2,vUv);}".into(),
    ] {
        let (image, _) = pen_picture(
            json!([{"type":"shader", "code":code, "fallback":url}]),
            json!([]),
        );
        prop_assert_eq!(image.get_pixel(8, 8).0, [255, 0, 0, 255]);
    }
}

#[tear_pbt::test]
fn rounded_shader_edges_follow_the_corner_at_every_zoom(size: u8, zoom: bool) {
    let dir = tempfile::tempdir().unwrap();
    let code = r#"
        /** @sdf */ uniform sampler2D field;
        void main() {
            vec3 corner = texture2D(field, vec2(0.125)).rgb;
            gl_FragColor = vec4(corner.r / 32.0, corner.gb, 1.0);
        }
    "#;
    std::fs::write(dir.path().join("field.glsl"), code).unwrap();
    let side = 64 + u32::from(size) / 2;
    let file = json!({"version":ink_pen::SCHEMA,"children":[{
        "type":"rectangle","id":"art","width":side,"height":side,"cornerRadius":side as f32 / 4.,
        "fill":{"type":"shader","url":"field.glsl"}
    }]});
    let (doc, warnings) =
        ink_pen::read_pen(file.to_string().as_bytes(), "Edge", Some(dir.path())).unwrap();
    prop_assert!(warnings.is_empty(), "{warnings:?}");
    let scene = ink_scene::resolve(&doc);
    let scale = if zoom { 2. } else { 1. };
    let pixels = ink_scene::raster(&doc, &scene, scene.get("art").unwrap().bounds, scale).unwrap();
    let width = side as usize * scale as usize;
    let center = (width / 2 * width + width / 2) * 4;
    let depth = side as f32 * (0.25 - std::f32::consts::SQRT_2 / 8.);
    let pixel = &pixels[center..center + 4];
    for (got, want) in pixel
        .iter()
        .zip([(depth * 255. / 32.).round() as u8, 180, 180, 255])
    {
        prop_assert!(got.abs_diff(want) <= 1, "{pixel:?} at {side}, {scale}x");
    }
}

#[tear_pbt::test]
fn linked_fills_overlay_but_effects_replace(alpha: u8) {
    let dir = tempfile::tempdir().unwrap();
    let code = r#"
        /** @content */ uniform sampler2D art;
        void main() { gl_FragColor = texture2D(art, vec2(0.5)); }
    "#;
    std::fs::write(dir.path().join("sample.glsl"), code).unwrap();
    let paint = json!({"type":"shader","url":"sample.glsl"});
    let base = format!("#ffffff{alpha:02x}");
    for effect in [true, false] {
        let mut layer = json!({"type":"rectangle","id":"art","width":16,"height":16,"fill":base});
        if effect {
            layer["effect"] = paint.clone();
        } else {
            layer["fill"] = json!([base, paint]);
        }
        let file = json!({"version":ink_pen::SCHEMA,"children":[layer]});
        let (doc, warnings) =
            ink_pen::read_pen(file.to_string().as_bytes(), "Overlay", Some(dir.path())).unwrap();
        prop_assert!(warnings.is_empty(), "{warnings:?}");
        let scene = ink_scene::resolve(&doc);
        let pixels = ink_scene::raster(&doc, &scene, scene.get("art").unwrap().bounds, 1.).unwrap();
        let a = f32::from(alpha);
        let expected = if effect {
            alpha
        } else {
            (a + a * (1. - a / 255.)).round() as u8
        };
        prop_assert!(
            pixels[3].abs_diff(expected) <= 1,
            "effect={effect}, alpha={alpha}, got {}",
            pixels[3]
        );
    }
}

#[tear_pbt::test]
fn linked_shaders_travel_with_their_images(blue: u8, alternate: bool) {
    use ink_model::Source;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let code = r#"
        /** @resolution */ uniform vec2 extent;
        /** @time */ uniform float seconds;
        /** @default #ff0000 */ uniform vec3 tint;
        uniform float mode;
        uniform sampler2D photo;
        void main() {
            vec2 uv = gl_FragCoord.xy / extent;
            vec4 value = texture2D(photo, uv);
            float gain = 0., offset = 0.;
            if (mode < 0.5) { gain = 1.; } else { offset = 1.; }
            if (seconds > 0.5) gain = 0.;
            value.rg = vec2(gain * tint.r, offset);
            gl_FragColor = value;
        }"#;
    let (_, png) = embedded(RgbImage::from_pixel(1, 1, Rgb([0, 0, blue])));
    std::fs::write(base.join("sample.glsl"), code).unwrap();
    std::fs::write(base.join("source.png"), &png).unwrap();
    let shader = json!({"type":"shader","url":"sample.glsl",
        "uniforms":{"photo":"source.png","mode":u8::from(alternate)}});
    let file = json!({"version":ink_pen::SCHEMA,"children":[{
        "type":"rectangle","id":"art","width":16,"height":16,
        "fill":[shader,shader]
    }]});
    let (doc, warnings) =
        ink_pen::read_pen(file.to_string().as_bytes(), "Linked", Some(base)).unwrap();
    prop_assert!(warnings.is_empty(), "{warnings:?}");
    let original = base.join("art.ink");
    Owner::new(doc).unwrap().save_as(&original).unwrap();
    let opened = Owner::open(&original).unwrap().snapshot().document;
    let copy = base.join("copy.pen");
    ink_pen::export(&opened, &copy).unwrap();
    let paper: Value = serde_json::from_slice(&std::fs::read(&copy).unwrap()).unwrap();
    let paints = &paper["children"][0]["children"][0]["fill"];
    prop_assert_eq!(&paints[0]["url"], &paints[1]["url"]);
    prop_assert!(paints[0]["url"].as_str().unwrap().ends_with(".glsl"));
    prop_assert_ne!(&paints[0]["uniforms"]["photo"], "source.png");
    let (saved, _) = ink_pen::import(&copy).unwrap();
    for doc in [opened.as_ref(), &saved] {
        let Source::Shader { shader } = &doc.nodes["art"].appearance.fills[0].source else {
            panic!("expected a shader")
        };
        prop_assert_eq!(shader.linked_code.as_deref(), Some(code));
        prop_assert_eq!(&shader.image_uniforms, &["photo"]);
        prop_assert_eq!(
            doc.assets[shader.images[0].as_ref().unwrap()].data.as_ref(),
            png.as_slice()
        );
        let scene = ink_scene::resolve(doc);
        prop_assert!(scene.has_motion());
        for ms in [0., 1000.] {
            let pixels =
                ink_scene::raster(doc, &scene.at(ms), scene.get("art").unwrap().bounds, 1.)
                    .unwrap();
            let red = if alternate || ms > 0. { 0 } else { 255 };
            prop_assert_eq!(
                &pixels[..4],
                &[red, if alternate { 255 } else { 0 }, blue, 255]
            );
        }
    }
}

#[tear_pbt::test]
fn repeated_shader_placements_share_compilation(red: u8) {
    let shader = json!({"type":"shader", "code":"void main() { gl_FragColor = vec4(amount, iTime, 0., 1.); }", "uniforms":{"amount":0.}});
    let stack = vec![shader.clone(); 32];
    let mut children: Vec<_> = (0..32)
        .map(|i| {
            json!({
                "id":format!("row{i}"), "type":"rectangle", "x":i*8,
                "width":8, "height":8, "fill":stack
            })
        })
        .collect();
    let mut last = shader;
    last["uniforms"]["amount"] = json!(f32::from(red) / 255.);
    children.push(
        json!({"id":"last", "type":"rectangle", "x":256, "width":8, "height":8, "fill":last}),
    );
    let file = json!({"version":ink_pen::SCHEMA, "children":children});
    let (doc, _) = ink_pen::read_pen(file.to_string().as_bytes(), "Repeats", None).unwrap();
    let scene = ink_scene::resolve(&doc).at(1000.);
    let pixels = ink_scene::raster(&doc, &scene, scene.get("last").unwrap().bounds, 1.).unwrap();
    prop_assert_eq!(&pixels[..4], &[red, 255, 0, 255]);
}

#[tear_pbt::test]
fn unavailable_shader_sources_keep_their_references(extra: u8) {
    use ink_model::Source;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("inside");
    std::fs::create_dir(&base).unwrap();
    std::fs::write(dir.path().join("outside.glsl"), "void main(){}").unwrap();
    std::fs::write(
        base.join("oversize.glsl"),
        vec![b'x'; ink_model::MAX_SHADER_BYTES + 1 + usize::from(extra)],
    )
    .unwrap();
    std::fs::write(base.join("other.txt"), "not a shader").unwrap();
    for url in [
        "../outside.glsl",
        "%2e%2e/outside.glsl",
        "oversize.glsl",
        "other.txt",
        "https://example.invalid/x.glsl",
        "missing.glsl",
    ] {
        let file = json!({"version":ink_pen::SCHEMA,"children":[{
            "type":"rectangle","id":"art","width":10,"height":10,"fill":{"type":"shader","url":url}
        }]});
        let (doc, warnings) =
            ink_pen::read_pen(file.to_string().as_bytes(), "Missing", Some(&base)).unwrap();
        let Source::Shader { shader } = &doc.nodes["art"].appearance.fills[0].source else {
            panic!("expected a shader")
        };
        prop_assert!(!warnings.is_empty() && shader.linked_code.is_none());
        prop_assert_eq!(&shader.pen_ref()["url"], url);
    }
}

#[tear_pbt::test]
fn pen_crops_map_each_quadrant_and_clip_the_picture(blue: u8) {
    let colors = [
        [0, 0, blue],
        [255, 0, blue],
        [0, 255, blue],
        [255, 255, blue],
    ];
    let (url, _) = embedded(RgbImage::from_fn(16, 16, |x, y| {
        Rgb(colors[(x / 8 + 2 * (y / 8)) as usize])
    }));
    let draw = |transform: [f32; 6]| {
        pen_picture(
            json!([{"type": "image", "mode": "stretch", "url": url, "transform": transform}]),
            json!([]),
        )
    };
    let quadrants = [(4, 4), (12, 4), (4, 12), (12, 12)];
    for (transform, order) in [
        ([-1., 0., 0., 1., 1., 0.], [1, 0, 3, 2]),
        ([0., 1., -1., 0., 1., 0.], [2, 0, 3, 1]),
    ] {
        let (image, reports) = draw(transform);
        prop_assert!(reports.is_empty(), "{reports:?}");
        for ((x, y), i) in quadrants.into_iter().zip(order) {
            let [r, g, b] = colors[i];
            prop_assert_eq!(image.get_pixel(x, y).0, [r, g, b, 255]);
        }
    }

    let (tilted, reports) = draw([0.7, 0.7, -0.7, 0.7, 0.5, -0.2]);
    prop_assert!(reports.is_empty(), "{reports:?}");
    for (x, y) in [(0, 0), (0, 15), (15, 0), (15, 15)] {
        prop_assert_eq!(tilted.get_pixel(x, y)[3], 0);
    }
    prop_assert_eq!(tilted.get_pixel(8, 8)[3], 255);

    let (uncropped, reports) = draw([1., 1., 1., 1., 0., 0.]);
    prop_assert!(
        reports
            .iter()
            .any(|note| note.contains("Invalid image crop"))
    );
    for ((x, y), [r, g, b]) in quadrants.into_iter().zip(colors) {
        prop_assert_eq!(uncropped.get_pixel(x, y).0, [r, g, b, 255]);
    }
}

/// Only a new design is blank, whatever it is called.
#[tear_pbt::test]
fn pages_without_layers_are_kept(extra: u8, renamed: bool, name: u8) {
    let extra = extra % 3;
    let mut document = Document {
        name: format!("Design {name}"),
        ..Document::default()
    };
    if renamed {
        document.pages[0].name = "Cover".into();
    }
    document.pages.extend((0..extra).map(|i| Page {
        id: format!("extra-{i}"),
        name: format!("Extra {i}"),
    }));
    let want = (renamed || extra > 0).then(|| document.clone());
    prop_assert_eq!(reopened(document), want);
}

#[tear_pbt::test]
fn decisions_reopen_without_becoming_directions() {
    use ink_model::{Comment, Decision, Node};
    let mut doc = Document::default();
    doc.roots.push("card".into());
    doc.nodes.insert(
        "card".into(),
        Node {
            id: "card".into(),
            ..Default::default()
        },
    );
    for guidance in [true, false] {
        let mut note = Comment {
            id: format!("note-{guidance}"),
            session: "human".into(),
            author: "Designer".into(),
            text: "Direction: annual price first".into(),
            node_id: Some("card".into()),
            resolved: true,
            decision: Some(Decision {
                rationale: "Teams budget by year".into(),
                guidance,
                source: Some("feedback".into()),
            }),
            ..Default::default()
        };
        assert!(!note.is_direction());
        assert!(note.validate().is_ok());
        doc.comments.push(note.clone());
        note.session = "agent".into();
        assert!(note.validate().is_err());
    }
    let saved = reopened(doc.clone()).unwrap();
    assert_eq!(saved.comments, doc.comments);
    assert_eq!(saved.directions().count(), 0);
}

#[tear_pbt::test]
fn canvas_comments_keep_their_anchor_and_history() {
    budget::check(
        (
            bool::arbitrary(),
            <[i16; 2]>::arbitrary(),
            u8::arbitrary(),
            bool::arbitrary(),
        ),
        check_comments,
    );
}

fn check_comments((on_layer, position, save_after, assigned): (bool, [i16; 2], u8, bool)) {
    use ink_model::{Batch, Command, Comment, Node, Point};
    use ink_owner::Place;

    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(&folder.path().join("library")).unwrap();
    let file = folder.path().join("review.ink");
    let layer = Node {
        id: "cover".into(),
        x: 120.,
        y: 80.,
        ..Default::default()
    };
    let request = Comment {
        id: "request".into(),
        node_id: Some(layer.id.clone()),
        author: "Designer".into(),
        session: "human".into(),
        text: "Check the contrast".into(),
        request_to: Some(if assigned { "agent" } else { "" }.into()),
        ..Default::default()
    };
    let mut owner = library
        .create(Document {
            roots: vec![layer.id.clone()],
            nodes: [(layer.id.clone(), layer)].into(),
            comments: vec![request.clone()],
            ..Default::default()
        })
        .unwrap();
    let added = Comment {
        id: "local".into(),
        node_id: on_layer.then(|| "cover".into()),
        position: Point {
            x: f32::from(position[0]) / 4.,
            y: f32::from(position[1]) / 4.,
        },
        author: "Designer".into(),
        session: "human".into(),
        text: "Review the heading".into(),
        created_at: 1,
        updated_at: 1,
        ..Default::default()
    };
    let edited = Comment {
        text: "Review the heading\nand subtitle".into(),
        updated_at: 2,
        ..added.clone()
    };
    let resolved = Comment {
        resolved: true,
        updated_at: 3,
        ..edited.clone()
    };
    let states = [
        vec![request.clone()],
        vec![request.clone(), added],
        vec![request.clone(), edited],
        vec![request, resolved],
    ];
    for (i, label) in ["Add comment", "Edit comment", "Resolve comment"]
        .into_iter()
        .enumerate()
    {
        let expected = &states[i + 1];
        owner
            .apply(Batch {
                author: "human".into(),
                request_id: label.into(),
                base_revision: owner.revision(),
                label: label.into(),
                commands: vec![Command::SetDocument {
                    patch: [("comments".into(), json!(expected))].into_iter().collect(),
                }],
            })
            .unwrap();
        if i == usize::from(save_after % 3) {
            owner.save_as(&file).unwrap();
            drop(owner);
            owner = library.open(&Place::File(file.clone())).unwrap();
        }
        let doc = owner.snapshot().document;
        prop_assert_eq!(&doc.comments, expected);
        prop_assert!(doc.comments[0].offered_to("agent"));
        prop_assert!(!doc.comments[1].pending_request());
        prop_assert!(!doc.comments[1].offered_to("agent"));
    }
    for (i, expected) in states.iter().enumerate().rev().skip(1) {
        owner
            .undo("human", &format!("undo-{i}"), None, true)
            .unwrap();
        prop_assert_eq!(&owner.snapshot().document.comments, expected);
    }
    for (i, expected) in states.iter().enumerate().skip(1) {
        owner
            .redo("human", &format!("redo-{i}"), None, true)
            .unwrap();
        prop_assert_eq!(&owner.snapshot().document.comments, expected);
    }
}

#[tear_pbt::test]
fn browser_capture_for_chat_preserves_requests(stale: bool, width: u16) {
    use ink_model::{Batch, Command, Comment, DEFAULT_PAGE, Node};
    let existing = Node {
        id: "cover".into(),
        ..Default::default()
    };
    let pin = Comment {
        id: "pin".into(),
        page_id: DEFAULT_PAGE.into(),
        node_id: Some(existing.id.clone()),
        author: "Designer".into(),
        session: "user".into(),
        text: "Review this".into(),
        request_to: Some(String::new()),
        ..Default::default()
    };
    let owner = Owner::new(Document {
        id: "board".into(),
        roots: vec![existing.id.clone()],
        nodes: [(existing.id.clone(), existing)].into(),
        comments: vec![pin.clone()],
        ..Default::default()
    })
    .unwrap();
    let batch = |id: &str, commands| Batch {
        author: "user".into(),
        request_id: id.into(),
        base_revision: 0,
        label: id.into(),
        commands,
    };
    let create = |id: &str| Command::Create {
        node: Node {
            id: id.into(),
            width: f32::from(width % 4096 + 1),
            ..Default::default()
        },
        parent: None,
        index: None,
    };
    if stale {
        owner
            .apply(batch("concurrent", vec![create("other")]))
            .unwrap();
    }
    let edit = batch("share", vec![create("capture")]);
    let result = owner.apply_current(DEFAULT_PAGE, edit, None);
    prop_assert_eq!(result.is_err(), stale);
    let doc = owner.snapshot().document;
    prop_assert_eq!(doc.page_of("capture"), (!stale).then_some(DEFAULT_PAGE));
    prop_assert_eq!(doc.comments.as_slice(), std::slice::from_ref(&pin));
    if !stale {
        owner.undo("user", "undo", None, true).unwrap();
    }
    let doc = owner.snapshot().document;
    prop_assert_eq!(doc.comments.as_slice(), std::slice::from_ref(&pin));
    prop_assert_eq!(doc.page_of("capture"), None);
    prop_assert_eq!(doc.nodes.contains_key("other"), stale);
}

#[tear_pbt::test]
fn preview_addresses_require_one_origin(port: u16) {
    use ink_agent::web::canvas::Site;
    let port = port.max(1);
    let local = Site::parse(&format!("localhost:{port}/checkout?x=1")).unwrap();
    prop_assert_eq!(local.origin(), format!("http://localhost:{port}"));
    prop_assert!(Site::parse("https://example.com").is_ok());
    for bad in [
        "file:///tmp/site",
        "http://example.com",
        "https://user@example.com",
        "https://*.example.com",
        "https://192.168.1.1",
        "javascript:alert(1)",
        "*",
    ] {
        prop_assert!(Site::parse(bad).is_err());
    }
}
