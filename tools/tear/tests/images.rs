#[path = "../../../crates/ink-desktop/src/chat/clipboard.rs"]
mod clipboard;
#[path = "images/video.rs"]
mod video;
#[path = "images/blurs.rs"]
mod blurs;
#[allow(dead_code)]
#[path = "../../../crates/ink-provider/src/picture.rs"]
mod picture;

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use picture::{Picture, share};
use tear_pbt::prelude::*;

const EDGE: u32 = 2000;
const BYTES: usize = 3_750_000;

#[tear_pbt::test]
fn linear_blends_preserve_coverage(
    below: [u8; 3],
    above: [u8; 3],
    translucent: bool,
    faded: bool,
    burn: bool,
) {
    use ink_model::{Blend, Rect};
    use serde_json::json;

    let (name, blend) = if burn {
        ("linearBurn", Blend::LinearBurn)
    } else {
        ("linearDodge", Blend::LinearDodge)
    };
    let color = |[r, g, b]: [u8; 3]| format!("#{r:02X}{g:02X}{b:02X}");
    let a: f32 = if translucent { 0.5 } else { 1. };
    let b: f32 = if faded { 0.5 } else { 1. };
    let file = json!({"version": ink_pen::SCHEMA, "children": [
        {"type": "rectangle", "id": "base", "width": 4, "height": 4,
         "fill": color(below), "opacity": a},
        {"type": "rectangle", "id": "top", "width": 4, "height": 4,
         "fill": {"type": "color", "color": color(above), "blendMode": name}, "opacity": b}
    ]});
    let (mut doc, _) = ink_pen::read_pen(file.to_string().as_bytes(), "Blends", None).unwrap();
    prop_assert_eq!(doc.nodes["top"].appearance.fill.blend, blend);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("blend.pen");
    ink_pen::export(&doc, &path).unwrap();
    let (saved, _) = ink_pen::import(&path).unwrap();
    prop_assert_eq!(saved.nodes["top"].appearance.fill.blend, blend);

    let view = Rect {
        x: 1.,
        y: 1.,
        width: 1.,
        height: 1.,
    };
    for whole_layer in [false, true] {
        if whole_layer {
            let appearance = &mut doc.nodes.get_mut("top").unwrap().appearance;
            appearance.fill.blend = Blend::Normal;
            appearance.blend = blend;
        }
        let scene = ink_scene::resolve(&doc);
        let pixel = ink_scene::raster(&doc, &scene, view, 1.).unwrap();
        let alpha = a + b - a * b;
        prop_assert!(pixel[3].abs_diff((alpha * 255.).round() as u8) <= 1);
        for i in 0..3 {
            let d = f32::from(below[i]);
            let s = f32::from(above[i]);
            let mixed = if burn {
                (d + s - 255.).max(0.)
            } else {
                (d + s).min(255.)
            };
            let expected = (a * (1. - b) * d + b * (1. - a) * s + a * b * mixed) / alpha;
            // Each surface rounds premultiplied bytes before the final unpremultiply.
            prop_assert!(pixel[i].abs_diff(expected.round() as u8) <= 4);
        }
        let svg = ink_scene::svg(&doc, &scene, None).unwrap();
        let html = ink_scene::html(&doc, &scene, &[]).unwrap();
        for markup in [&svg, &html.markup] {
            prop_assert!(markup.contains("data:image/png;base64,"));
            prop_assert!(!markup.contains("mix-blend-mode:linear-"));
        }
    }
}

/// Noise that PNG can't compress, or a flat color.
fn drawn(width: u32, height: u32, noisy: bool, clear: bool) -> DynamicImage {
    let mut seed = 0x9E37_79B9_u32;
    RgbaImage::from_fn(width, height, |_, _| {
        if noisy {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
        }
        let [r, g, b, a] = seed.to_le_bytes();
        Rgba([r, g, b, if clear { a } else { 255 }])
    })
    .into()
}

/// Every provider can read what Ink sends, and a small image arrives untouched.
#[tear_pbt::test]
fn pictures_fit_every_provider(
    long: u16,
    short: u16,
    tall: bool,
    noisy: bool,
    clear: bool,
    kind: u8,
) {
    let (long, short) = (u32::from(long % 2600) + 1, u32::from(short % 600) + 1);
    let (width, height) = if tall { (short, long) } else { (long, short) };
    let format = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP][usize::from(kind % 3)];
    let mut image = drawn(width, height, noisy, clear);
    if format == ImageFormat::Jpeg {
        image = image.to_rgb8().into();
    }
    let mut data = Vec::new();
    image.write_to(&mut Cursor::new(&mut data), format).unwrap();
    let small = width.max(height) <= EDGE && data.len() <= BYTES;
    let sent = Picture::new(data.clone()).unwrap().encode(1).unwrap();
    prop_assert_eq!(sent.len(), 1);
    let sent = &sent[0];
    prop_assert!(sent.data.len() <= BYTES);
    prop_assert_eq!(
        image::guess_format(&sent.data).unwrap().to_mime_type(),
        sent.mime
    );
    if small {
        prop_assert_eq!(&sent.data, &data);
    } else {
        let seen = image::load_from_memory(&sent.data).unwrap();
        prop_assert!(seen.width().max(seen.height()) <= EDGE);
        // Rounding a side to whole pixels moves it by less than one.
        let scale = f64::from(seen.width().max(seen.height())) / f64::from(width.max(height));
        for (got, side) in [(seen.width(), width), (seen.height(), height)] {
            prop_assert!((f64::from(got) - f64::from(side) * scale).abs() <= 1.);
        }
    }
}

/// Every row has a shade that tells how far down it is.
fn ruler(width: u32, height: u32) -> DynamicImage {
    RgbaImage::from_fn(width, height, |_, y| {
        let shade = (y * 256 / height) as u8;
        Rgba([shade, shade, shade, 255])
    })
    .into()
}

/// A tall picture arrives in parts from top to bottom that leave nothing out, share a little and
/// stay within the limits. A message never has more images than the provider takes.
#[tear_pbt::test]
fn tall_pictures_arrive_whole(shapes: Vec<(u16, u16)>, room: u8) {
    let mut pictures = Vec::new();
    for &(width, height) in shapes.iter().take(3) {
        let (width, height) = (u32::from(width % 300) + 20, u32::from(height % 9000) + 1);
        let mut data = Vec::new();
        ruler(width, height)
            .write_to(&mut Cursor::new(&mut data), ImageFormat::Png)
            .unwrap();
        pictures.push((Picture::new(data).unwrap(), width, height));
    }
    let all: Vec<_> = pictures
        .iter()
        .map(|(picture, ..)| picture.clone())
        .collect();
    let most = all.len() + usize::from(room % 12);
    let parts = share(&all, most);
    prop_assert_eq!(parts.len(), all.len());
    prop_assert!(parts.iter().sum::<usize>() <= most);
    // Room that is left over means that nobody needed it.
    let enough = parts.iter().sum::<usize>() < most;

    for ((picture, width, height), parts) in pictures.iter().zip(parts) {
        let tall = *height > EDGE && *height > width * 5 / 2;
        prop_assert!(parts >= 1);
        prop_assert!(tall || parts == 1);
        let sent = picture.encode(parts).unwrap();
        prop_assert_eq!(sent.len(), parts);
        let mut covered = 0.;
        for (index, part) in sent.iter().enumerate() {
            prop_assert!(part.data.len() <= BYTES);
            let seen = image::load_from_memory(&part.data).unwrap().into_luma8();
            prop_assert!(seen.width().max(seen.height()) <= EDGE);
            prop_assert!(!(tall && enough) || seen.width() == *width);
            // The shade tells the row, to within one of its 256 steps and the scaling.
            let row = |y: u32| f64::from(seen.get_pixel(0, y).0[0]) / 256. * f64::from(*height);
            let slack = f64::from(*height) / 100. + 2.;
            let (top, bottom) = (row(0), row(seen.height() - 1));
            prop_assert!(top <= covered + slack);
            prop_assert!(index == 0 || top + slack > covered - f64::from(*height) / 4.);
            prop_assert!(bottom + slack >= covered);
            covered = bottom;
        }
        prop_assert!(covered + f64::from(*height) / 100. + 2. >= f64::from(*height) * 255. / 256.);
    }
}

#[tear_pbt::test]
fn damaged_pictures_are_refused(bytes: Vec<u8>) {
    prop_assert!(Picture::new(bytes.clone()).is_err());
    let cut = [&b"\x89PNG\r\n\x1a\n"[..], &bytes].concat();
    prop_assert!(Picture::new(cut).is_err());
}

/// Office apps put a picture of copied text on the clipboard. The words must win.
#[tear_pbt::test]
fn words_stay_text_and_lone_images_attach(words: Vec<u8>, breaks: u8, names: Vec<u8>) {
    let name = |byte: u8| format!("Screen {byte}.png");
    let names: Vec<_> = names.into_iter().map(name).collect();
    let copied = names.join(["\n", "\r\n"][usize::from(breaks % 2)]);
    prop_assert!(clipboard::is_image(&copied, None, &names));

    let address = "https://example.com/cover.png";
    let lone = format!("<meta charset='utf-8'><!--StartFragment--><IMG\n src=\"{address}\"/> \n");
    prop_assert!(clipboard::is_image(address, Some(&lone), &[]));
    prop_assert!(clipboard::is_image("", None, &[]));

    let words: String = words.iter().map(|b| char::from(b'a' + b % 26)).collect();
    if !words.is_empty() {
        let page = format!("<p>{words}</p>{lone}");
        prop_assert!(!clipboard::is_image(&words, Some(&page), &names));
        prop_assert!(!clipboard::is_image(
            &words,
            Some(&format!("<b>{words}</b>")),
            &[]
        ));
        prop_assert!(!clipboard::is_image(
            &format!("{copied}\n{words}"),
            None,
            &names
        ));
    }
}

/// The text and the agent tell images apart by name alone.
#[tear_pbt::test]
fn images_never_share_a_name(files: Vec<Option<String>>, again: u8) {
    let mut names: Vec<String> = Vec::new();
    for file in &files {
        for _ in 0..=again % 3 {
            let taken: Vec<_> = names.iter().map(String::as_str).collect();
            let name = clipboard::name(file.as_deref(), &taken);
            prop_assert!(!taken.contains(&name.as_str()));
            prop_assert!(!name.is_empty() && name.trim() == name);
            prop_assert!(!name.contains(char::is_control));
            prop_assert!(name.chars().count() <= 40);
            names.push(name);
        }
    }
}
