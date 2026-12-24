//! Where a cropped picture lies around its layer's box.

use ink_model::{Rect, Source};

use crate::state::Shown;

/// The part of the layer's own space the whole picture covers.
pub fn picture(shown: &Shown, source: &Source, [width, height]: [f32; 2]) -> Option<Rect> {
    match source {
        Source::Image {
            asset, fit, crop, ..
        } => shown.scene.picture_rect(asset, *fit, *crop, width, height),
        _ => None,
    }
}

/// Crops so that the whole picture covers `picture`.
pub fn set(source: &mut Source, picture: Rect, [width, height]: [f32; 2]) -> bool {
    let Source::Image { crop, .. } = source else {
        return false;
    };
    if picture.width <= 0. || picture.height <= 0. {
        return false;
    }
    *crop = Some(Rect {
        x: -picture.x / picture.width,
        y: -picture.y / picture.height,
        width: width / picture.width,
        height: height / picture.height,
    });
    true
}

/// The smallest size at which the picture still covers the box, which counts as 100%.
fn covering(shown: &Shown, source: &Source, [width, height]: [f32; 2]) -> Option<Rect> {
    let Source::Image { asset, .. } = source else {
        return None;
    };
    let fit = ink_model::ImageFit::Cover;
    shown.scene.picture_rect(asset, fit, None, width, height)
}

pub fn scale(shown: &Shown, source: &Source, size: [f32; 2]) -> Option<f32> {
    let whole = covering(shown, source, size)?;
    Some(picture(shown, source, size)?.width / whole.width)
}

/// Scales the picture about the middle of the box.
pub fn rescale(shown: &Shown, source: &mut Source, size: [f32; 2], scale: f32) -> bool {
    let (Some(now), Some(whole)) = (picture(shown, source, size), covering(shown, source, size))
    else {
        return false;
    };
    let by = scale.clamp(0.01, 100.) * whole.width / now.width;
    let (x, y) = (size[0] / 2., size[1] / 2.);
    let next = Rect {
        x: x + (now.x - x) * by,
        y: y + (now.y - y) * by,
        width: now.width * by,
        height: now.height * by,
    };
    set(source, next, size)
}
