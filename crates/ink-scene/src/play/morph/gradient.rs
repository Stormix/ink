//! Gradient styles between two others.

use super::mix::point;
use ink_model::GradientStyle;

/// Whether one style can turn into the other. Only free points move.
pub(super) fn blends(from: Option<&GradientStyle>, to: Option<&GradientStyle>) -> bool {
    let (from, to) = (from.cloned(), to.cloned());
    let (mut from, to) = (from.unwrap_or_default(), to.unwrap_or_default());
    let same = from.points.len() == to.points.len();
    from.points.clone_from(&to.points);
    same && from == to
}

pub(super) fn style(
    from: Option<&GradientStyle>,
    to: Option<&GradientStyle>,
    at: f32,
) -> Option<GradientStyle> {
    let mut style = to?.clone();
    if let Some(from) = from {
        for (to, from) in style.points.iter_mut().zip(&from.points) {
            *to = point(*from, *to, at);
        }
    }
    Some(style)
}
