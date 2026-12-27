#[path = "../../../crates/ink-desktop/src/chat/clipboard.rs"]
mod clipboard;
#[allow(dead_code)]
#[path = "../../../crates/ink-provider/src/picture.rs"]
mod picture;

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use picture::Picture;
use tear_pbt::prelude::*;

const EDGE: u32 = 2000;
const BYTES: usize = 3_750_000;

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
    let sent = Picture::new(data.clone()).unwrap().encode().unwrap();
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
