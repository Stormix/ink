//! Grid column rules shared by the Chromium importer and static paste utilities.

use ink_model::{ColumnTrack, Direction, Layout, MAX_TRACK_VALUE, MAX_TRACKS};

use super::css;

#[derive(Clone, Debug)]
pub enum Columns {
    Tracks(Vec<ColumnTrack>),
    Auto {
        minimum: f32,
        cap: Option<u16>,
        collapse: bool,
    },
}

fn arguments<'a>(value: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let body = value.strip_prefix(prefix)?.strip_suffix(')')?;
    let (a, b) = body.split_once(',')?;
    Some((a.trim(), b.trim()))
}

fn pixels(value: &str, scale: f64) -> Option<f32> {
    let px = (css::px(value)? * scale) as f32;
    (0.0..=MAX_TRACK_VALUE).contains(&px).then_some(px)
}

fn track(value: &str, scale: f64) -> Option<ColumnTrack> {
    if let Some(px) = pixels(value, scale) {
        return Some(ColumnTrack::Px(px));
    }
    let value = if let Some((min, max)) = arguments(value, "minmax(") {
        if css::px(min)? != 0. {
            return None;
        }
        max
    } else {
        value
    };
    let weight = value.strip_suffix("fr")?.parse::<f32>().ok()?;
    (weight > 0. && weight <= MAX_TRACK_VALUE).then_some(ColumnTrack::Fr(weight))
}

/// Chromium simplifies Ink's capped (100% - gaps) / count to a percentage minus pixels.
fn capped(value: &str, gap: f64) -> Option<(&str, u16)> {
    let (least, share) = arguments(value, "max(")?;
    // Paste validates the exported Tailwind class before the cascade supplies the gap.
    if let Some((available, count)) = share.split_once('/') {
        let available = available.trim().strip_prefix('(')?.strip_suffix(')')?;
        if available != "100%" {
            pixels(available.strip_prefix("100% - ")?, 1.)?;
        }
        let count = count.trim().parse::<u16>().ok()?;
        return (1..=MAX_TRACKS).contains(&count).then_some((least, count));
    }
    let (percent, offset) = share.split_once('%')?;
    let fraction = percent.parse::<f64>().ok()? / 100.;
    let count = (1. / fraction).round() as u16;
    let offset = match offset.trim() {
        "" => 0.,
        rest => css::px(rest.strip_prefix('-')?.trim())?,
    };
    let n = f64::from(count);
    if !(1..=MAX_TRACKS).contains(&count)
        || (fraction * n - 1.).abs() > 0.00001
        || (offset * n - gap * (n - 1.)).abs() > 0.1
    {
        return None;
    }
    Some((least, count))
}

fn auto(kind: &str, value: &str, scale: f64, gap: f64) -> Option<Columns> {
    let body = value.strip_prefix("minmax(")?.strip_suffix(')')?;
    let (min, max) = body.rsplit_once(',')?;
    if max.trim() != "1fr" {
        return None;
    }
    let min = min.trim();
    let (least, cap) = match arguments(min, "min(") {
        Some((least, "100%")) => (least, None),
        Some(("100%", rule)) if rule.starts_with("max(") => {
            let (least, count) = capped(rule, gap)?;
            (least, Some(count))
        }
        Some(("100%", least)) => (least, None),
        _ => (min, None),
    };
    let minimum = pixels(least, scale)?;
    (minimum > 0.).then_some(Columns::Auto {
        minimum,
        cap,
        collapse: kind == "auto-fit",
    })
}

pub fn parse(value: &str, scale: f64, gap: f64) -> Option<Columns> {
    let mut tracks = Vec::new();
    for token in css::split(value, ' ') {
        if let Some((times, body)) = arguments(token, "repeat(") {
            if matches!(times, "auto-fill" | "auto-fit") && token == value {
                return auto(times, body, scale, gap);
            }
            let count = times
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=MAX_TRACKS).contains(n))?;
            let group = css::split(body, ' ');
            if group.is_empty()
                || tracks.len() + group.len() * usize::from(count) > usize::from(MAX_TRACKS)
            {
                return None;
            }
            let start = tracks.len();
            for item in group {
                tracks.push(track(item, scale)?);
            }
            let end = tracks.len();
            for _ in 1..count {
                tracks.extend_from_within(start..end);
            }
        } else {
            if tracks.len() >= usize::from(MAX_TRACKS) {
                return None;
            }
            tracks.push(track(token, scale)?);
        }
    }
    (!tracks.is_empty()).then_some(Columns::Tracks(tracks))
}

impl Columns {
    /// Check all widths, including empty columns that have no child to compare in the scene.
    pub fn layout(&self, measured: &[f64], room: f64, gap: f64) -> Option<Layout> {
        let count = measured.len();
        if !(1..=usize::from(MAX_TRACKS)).contains(&count) {
            return None;
        }
        let usable = (room - gap * (count - 1) as f64).max(0.);
        let mut layout = Layout {
            direction: Direction::Grid,
            ..Layout::default()
        };
        match self {
            Self::Auto {
                minimum,
                cap,
                collapse,
            } => {
                // Auto-fit collapses unused columns, while auto-fill can grow more as it widens.
                let limit = if *collapse {
                    Some(cap.unwrap_or(MAX_TRACKS).min(count as u16))
                } else {
                    *cap
                };
                let most = limit.unwrap_or(MAX_TRACKS);
                let fit = ((room + gap + 0.01) / (f64::from(*minimum) + gap)).floor();
                if fit.clamp(1., f64::from(most)) as usize != count
                    || measured
                        .iter()
                        .any(|w| (w - usable / count as f64).abs() > 1.)
                {
                    return None;
                }
                layout.columns = limit;
                layout.min_column = Some(*minimum);
            }
            Self::Tracks(tracks) => {
                if tracks.len() != count {
                    return None;
                }
                let (mut fixed, mut weights) = (0., 0.);
                for track in tracks {
                    match track {
                        ColumnTrack::Px(px) => fixed += f64::from(*px),
                        ColumnTrack::Fr(fr) => weights += f64::from(*fr),
                    }
                }
                for (track, width) in tracks.iter().zip(measured) {
                    let expected = match track {
                        ColumnTrack::Px(px) => f64::from(*px),
                        ColumnTrack::Fr(fr) => (usable - fixed).max(0.) * f64::from(*fr) / weights,
                    };
                    if (width - expected).abs() > 1. {
                        return None;
                    }
                }
                if tracks.iter().all(|t| *t == ColumnTrack::Fr(1.)) {
                    layout.columns = Some(count as u16);
                } else {
                    layout.tracks = Some(tracks.clone());
                }
            }
        }
        Some(layout)
    }
}
