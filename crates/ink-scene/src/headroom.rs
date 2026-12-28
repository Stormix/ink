//! Light above white: which layers have it, the gain map beside a tile, and JPEG files with one.
//!
//! The painter works up to white. It runs a second time with every layer in the gray for its
//! stops, so shapes, clips, blurs and see-through edges come out the same in both pictures.

use crate::{Item, Scene, geometry, paint};
use ink_model::{MAX_HEADROOM, Rect, headroom_level, level_code};
use std::sync::Arc;
use tiny_skia::{Pixmap, PremultipliedColorU8, Transform};

pub(crate) const ONLY_JPEG: &str = "brightness above white was left out. JPEG keeps it";

impl Item {
    pub(crate) fn in_level(&self, level: u8) -> Self {
        let mut item = self.clone();
        item.node.paint_level(level);
        if let Some(text) = item.text.as_mut().filter(|text| !text.tints.is_empty()) {
            for tint in &mut Arc::make_mut(text).tints {
                tint.color = level_code(&tint.color, level);
            }
        }
        item
    }
}

impl Scene {
    /// A layer is as bright as the brightest of itself and what it is in.
    pub(crate) fn level_of(&self, index: usize) -> u8 {
        std::iter::successors(Some(index), |index| self.items[*index].parent_index)
            .filter_map(|index| self.items[index].node.appearance.headroom)
            .map(headroom_level)
            .max()
            .unwrap_or(0)
    }

    /// The most stops above white in some layers and what is in them. Zero for none.
    pub(crate) fn peak(&self, roots: &[usize]) -> f32 {
        let mut most: f32 = 0.;
        let mut stack = roots.to_vec();
        while let Some(index) = stack.pop() {
            let item = &self.items[index];
            if item.node.visible {
                most = most.max(item.node.appearance.headroom.unwrap_or(0.));
                stack.extend(&item.children);
            }
        }
        most
    }
}

/// The gain map of `tile`, as straight RGBA rows. Its color channels are all the stops above white,
/// from 0 to `ink_model::MAX_HEADROOM`. `None` where nothing is brighter than white.
pub fn gain_tile(
    scene: &Scene,
    scale: f32,
    [left, top]: [i32; 2],
    [width, height]: [u32; 2],
) -> Result<Option<Vec<u8>>, String> {
    let area = Rect {
        x: left as f32 / scale,
        y: top as f32 / scale,
        width: width as f32 / scale,
        height: height as f32 / scale,
    };
    paint::pixels(area, scale, f64::round)?;
    // Blurs of what is behind a layer carry light in from outside the tile.
    let near = geometry::grow(area, paint::reach_behind(scene, area, scale));
    let is_bright = |item: &Item| {
        item.visible
            && item
                .node
                .appearance
                .headroom
                .is_some_and(|stops| stops > 0.)
            && geometry::intersect(item.reach, near).is_some()
    };
    if !scene.items.iter().any(is_bright) {
        return Ok(None);
    }
    let roots: Vec<_> = (0..scene.items.len())
        .filter(|index| {
            let item = &scene.items[*index];
            item.parent_index.is_none() && geometry::intersect(item.reach, near).is_some()
        })
        .collect();
    let map = Transform::from_row(scale, 0., 0., scale, -left as f32, -top as f32);
    let pixmap = paint::render_gain(scene, &roots, area, map, [width, height], paint::TILE_WORK)?;
    let is_lit = pixmap.pixels().iter().any(|pixel| pixel.red() > 0);
    Ok(is_lit.then(|| pixmap.take_demultiplied()))
}

/// Pixels in one level that are as clear as they were.
pub(crate) fn flatten(pixmap: &mut Pixmap, level: u8) {
    for pixel in pixmap.pixels_mut() {
        let alpha = pixel.alpha();
        let gray = ((u16::from(level) * u16::from(alpha) + 127) / 255) as u8;
        *pixel = PremultipliedColorU8::from_rgba(gray, gray, gray, alpha).unwrap_or(*pixel);
    }
}

const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

fn segment(marker: u8, body: &[u8]) -> Result<Vec<u8>, String> {
    let length = u16::try_from(body.len() + 2).map_err(|_| "The metadata is too long")?;
    Ok([&[0xFF, marker][..], &length.to_be_bytes(), body].concat())
}

fn description(attributes: &str, content: &str) -> Result<Vec<u8>, String> {
    let packet = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF \
         xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description \
         xmlns:hdrgm=\"http://ns.adobe.com/hdr-gain-map/1.0/\" hdrgm:Version=\"1.0\"{attributes}>\
         {content}</rdf:Description></rdf:RDF></x:xmpmeta>"
    );
    segment(0xE1, &[XMP, packet.as_bytes()].concat())
}

/// Where a JPEG takes more metadata: after its start and the JFIF segment, which has to be first.
fn opening(jpeg: &[u8]) -> Result<usize, String> {
    match jpeg {
        [0xFF, 0xD8, 0xFF, 0xE0, high, low, ..] => {
            Ok(4 + usize::from(u16::from_be_bytes([*high, *low])))
        }
        [0xFF, 0xD8, ..] => Ok(2),
        _ => Err("Could not add HDR to the image".into()),
    }
}

/// Puts a gain map behind an SDR JPEG, as Adobe's gain map format and Ultra HDR 1.0 do. Readers
/// that don't know it show the first picture. `peak` is the most stops in the map.
pub(crate) fn join(base: &[u8], gain: &[u8], peak: f32) -> Result<Vec<u8>, String> {
    let at = opening(gain)?;
    let about = format!(
        " hdrgm:GainMapMin=\"0\" hdrgm:GainMapMax=\"{MAX_HEADROOM}\" hdrgm:Gamma=\"1\" \
         hdrgm:OffsetSDR=\"0\" hdrgm:OffsetHDR=\"0\" hdrgm:HDRCapacityMin=\"0\" \
         hdrgm:HDRCapacityMax=\"{peak}\" hdrgm:BaseRenditionIsHDR=\"False\""
    );
    let gain = [&gain[..at], &description(&about, "")?, &gain[at..]].concat();

    let at = opening(base)?;
    let item = |attributes: &str| {
        format!(
            "<rdf:li rdf:parseType=\"Resource\"><Container:Item {attributes} \
             Item:Mime=\"image/jpeg\"/></rdf:li>"
        )
    };
    let list = format!(
        "<Container:Directory><rdf:Seq>{}{}</rdf:Seq></Container:Directory>",
        item("Item:Semantic=\"Primary\""),
        item(&format!(
            "Item:Semantic=\"GainMap\" Item:Length=\"{}\"",
            gain.len()
        )),
    );
    let names = " xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" \
                 xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\"";
    let xmp = description(names, &list)?;

    // The index of CIPA DC-007. Offsets count from its byte order mark, after 8 bytes of segment.
    const INDEX: usize = 82;
    let mark = at + xmp.len() + 8;
    let first = mark + INDEX + base.len() - at;
    let number = |value: usize| u32::try_from(value).map_err(|_| "The image is too large");
    let mut index = b"MPF\0MM\0\x2A\0\0\0\x08\0\x03".to_vec();
    index.extend(b"\xB0\0\0\x07\0\0\0\x040100");
    index.extend(b"\xB0\x01\0\x04\0\0\0\x01\0\0\0\x02");
    index.extend(b"\xB0\x02\0\x07\0\0\0\x20\0\0\0\x32\0\0\0\0");
    for [kind, length, offset] in [
        [0x0003_0000, number(first)?, 0],
        [0, number(gain.len())?, number(first - mark)?],
    ] {
        index.extend([kind, length, offset, 0].map(u32::to_be_bytes).concat());
    }
    debug_assert_eq!(index.len(), INDEX + 4);
    let index = segment(0xE2, &index)?;
    Ok([&base[..at], &xmp, &index, &base[at..], &gain].concat())
}
