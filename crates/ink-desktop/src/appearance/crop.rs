//! Where a cropped picture lies around its layer's box.

use ink_model::{ImageCrop, Rect, Source};

use crate::state::Shown;

/// The part of the layer's own space the whole picture covers.
pub fn picture(shown: &Shown, source: &Source, [width, height]: [f32; 2]) -> Option<Rect> {
    match source {
        Source::Image { .. } => shown.scene.picture_rect(source, width, height),
        _ => None,
    }
}

/// Crops so that the whole picture covers `picture`.
pub fn set(source: &mut Source, picture: Rect, [width, height]: [f32; 2]) -> bool {
    let Source::Image { crop, .. } = source else {
        return false;
    };
    if picture.width <= 0. || picture.height <= 0. || width <= 0. || height <= 0. {
        return false;
    }
    *crop = Some(match *crop {
        Some(ImageCrop::Transform([a, b, c, d, ..])) => {
            // Handles surround the whole tilted picture. Resize its axes together
            // and keep the original corner at the same place within that outline.
            let sx = picture.width / width / (a.abs() + c.abs());
            let sy = picture.height / height / (b.abs() + d.abs());
            let left = picture.x / width - (a.min(0.) + c.min(0.)) * sx;
            let top = picture.y / height - (b.min(0.) + d.min(0.)) * sy;
            ImageCrop::Transform([a * sx, b * sy, c * sx, d * sy, left, top])
        }
        _ => ImageCrop::Rect(Rect {
            x: -picture.x / picture.width,
            y: -picture.y / picture.height,
            width: width / picture.width,
            height: height / picture.height,
        }),
    });
    true
}

/// The smallest size at which the picture still covers the box, which counts as 100%.
fn covering(shown: &Shown, source: &Source, [width, height]: [f32; 2]) -> Option<Rect> {
    let mut whole = source.clone();
    let Source::Image { fit, crop, .. } = &mut whole else {
        return None;
    };
    (*fit, *crop) = (ink_model::ImageFit::Cover, None);
    shown.scene.picture_rect(&whole, width, height)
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
