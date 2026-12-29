//! Compares text with what is behind it, pixel by pixel.
//!
//! The text is drawn with and without the layer, so opacity, blending, masks and everything over or
//! under it count. Its own shadow and outline go away with it, so they never help.

use super::{
    Affected, Finding, Issue, Level, Measured, Report, Role, Work, contrast_ratio, is_painted,
    luminance, plays, quoted, seconds, upwards,
};
use crate::{Item, Scene, film::FilmError, geometry, masks, paint};
use ink_model::{Appearance, Kind, Mix, Node, Paint, Point, Rect, Source};
use std::sync::Arc;
use tiny_skia::Pixmap;

/// Pixels one picture of a text may have.
const MOST_PIXELS: f32 = 800_000.;
/// How large letters are drawn, so that their strokes have pixels of their own.
const LETTER: f32 = 32.;
/// The coverage from which the color of a letter can be told from its edge pixels.
const COVERED: u8 = 153;
/// Pixels it takes to say anything.
const FEWEST: usize = 8;
/// Colors this close may be text that something covers.
const CLOSE: f32 = 12.;
/// The part of the text that may have less than the ratio said.
const STRAY: f32 = 0.05;
/// Rounding to whole colors moves a ratio by about this much.
const ROUNDING: f32 = 0.05;
/// Text that is low for a shorter time than this is passing through.
const BRIEF: f64 = 500.;
/// How far from a layer its effects can change what is behind a text.
const NEAR: f32 = 64.;
const MOST_AROUND: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct ContrastSample {
    pub id: String,
    pub run: usize,
    pub ms: f64,
    /// Missing for hidden, covered or unmeasurable marks.
    pub reading: Option<ContrastReading>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastReading {
    pub ratio: f32,
    pub needed: f32,
    pub below: f32,
    pub text: [u8; 3],
    pub behind: [u8; 3],
    pub size: f32,
    pub is_bold: bool,
}

impl ContrastReading {
    pub fn is_low(&self) -> bool {
        self.ratio + ROUNDING < self.needed
    }
}

#[derive(Clone, Copy, Debug)]
enum Look {
    /// Not there at that moment, or something covers it.
    Hidden,
    /// Too small or too thin to tell.
    Unsure,
    Read(ContrastReading),
}

pub(super) fn find(
    work: &mut Work,
    moments: &[f64],
    rests: bool,
    report: &mut Report,
) -> Result<(), FilmError> {
    let scene = work.scene;
    let mut texts: Vec<_> = (0..scene.items.len())
        .filter(|index| is_text(work, *index))
        .collect();
    if texts.is_empty() {
        return Ok(());
    }
    let most = work.limits.texts;
    if texts.len() > most {
        report.skip(format!(
            "Only the {most} largest of {} texts were measured for contrast",
            texts.len()
        ));
        let size = |index: &usize| {
            let bounds = scene.items[*index].bounds;
            bounds.width * bounds.height
        };
        texts.sort_by(|a, b| size(b).total_cmp(&size(a)));
        texts.truncate(most);
        texts.sort_unstable();
    }
    let changing = changing(scene, moments, &texts);
    let still: Vec<_> = texts
        .iter()
        .zip(&changing)
        .map(|(_, moves)| !moves)
        .collect();
    let first = moments[0];
    let (roots, options) = (work.roots, work.options);
    let mut looks: Vec<Vec<(f64, Vec<Look>)>> = vec![vec![]; texts.len()];
    let mut seen = vec![];
    let finished = work.each(
        moments,
        |now| {
            // Drawing hides and recolors one text at a time.
            let is_first = f64::from(now.seconds) * 1000. <= first + 0.5;
            let mut now = now.clone();
            let look = |(index, still): (&usize, &bool)| {
                let is_known = *still && !is_first;
                (!is_known)
                    .then(|| runs(&mut now, roots, *index, options.level, options.background))
            };
            texts.iter().zip(&still).map(look).collect::<Vec<_>>()
        },
        |ms, found| {
            seen.push(ms);
            for (known, look) in looks.iter_mut().zip(found) {
                let values = look.unwrap_or_else(|| {
                    known
                        .first()
                        .map_or_else(|| vec![Look::Unsure], |(_, first)| first.clone())
                });
                known.push((ms, values));
            }
        },
    )?;
    if !finished {
        let until = seen.last().map_or(0., |ms| *ms);
        report.skip(format!(
            "Contrast was only measured until {}, because it took too long",
            seconds(until)
        ));
    }
    report.contrast_at = seen;
    for ((index, looks), still) in texts.iter().zip(&looks).zip(&still) {
        let item = &scene.items[*index];
        let share = |reading: &ContrastReading| reading.ratio / reading.needed;
        let mut read = Vec::new();
        let mut gap = false;
        for (ms, runs) in looks {
            let mut measured = Vec::new();
            for (run, look) in runs.iter().enumerate() {
                let reading = match look {
                    Look::Read(value) => {
                        measured.push(*value);
                        Some(*value)
                    }
                    _ => None,
                };
                gap |= reading.is_none();
                report.contrast.push(ContrastSample {
                    id: item.node.id.clone(),
                    run,
                    ms: *ms,
                    reading,
                });
            }
            if let Some(worst) = measured
                .into_iter()
                .min_by(|a, b| share(a).total_cmp(&share(b)))
            {
                read.push((*ms, worst));
            }
        }
        if gap {
            report.skip(format!(
                "Some text in {} was hidden or couldn’t be measured",
                quoted(item)
            ));
        }
        if read.is_empty() {
            continue;
        }
        report.texts += 1;
        let step = match moments {
            [a, b, ..] if options.at_ms.is_empty() && !*still => Some(b - a),
            _ => None,
        };
        let last = rests.then(|| moments[moments.len() - 1]);
        report
            .findings
            .extend(finding(work, *index, &read, step, last));
    }
    Ok(())
}

fn is_text(work: &Work, index: usize) -> bool {
    let item = &work.scene.items[index];
    item.node.kind == Kind::Text
        && item.visible
        && !item.absorbed
        && masks::mode(item).is_none()
        && !item.node.text.trim().is_empty()
        && work.is_chosen(index)
}

/// Which texts could have another contrast at another moment.
fn changing(scene: &Scene, moments: &[f64], texts: &[usize]) -> Vec<bool> {
    let movers: Vec<_> = (0..scene.items.len())
        .filter(|index| scene.items[*index].visible && plays(scene, &scene.items[*index]))
        .collect();
    let mut out: Vec<_> = texts
        .iter()
        .map(|text| upwards(scene, *text).any(|at| movers.contains(&at)))
        .collect();
    if moments.len() < 2 || movers.is_empty() || out.iter().all(|moves| *moves) {
        return out;
    }
    for ms in moments {
        let now = scene.at(*ms);
        for mover in &movers {
            let reach = geometry::grow(now.items[*mover].reach, NEAR);
            for (moves, text) in out.iter_mut().zip(texts) {
                *moves |= geometry::intersect(reach, now.items[*text].bounds).is_some();
            }
        }
    }
    out
}

fn runs(
    scene: &mut Scene,
    roots: &[usize],
    index: usize,
    level: Level,
    background: [u8; 3],
) -> Vec<Look> {
    let item = &scene.items[index];
    let Some(block) = item.text.clone() else {
        return vec![Look::Unsure];
    };
    if block.contrast_runs.len() > crate::text::MAX_CONTRAST_RUNS {
        return vec![Look::Unsure];
    }
    let default = (item.node.font_size, item.node.font_weight);
    let mut measure = |outline: &tiny_skia::Path, size, weight| {
        look(scene, roots, index, level, background, outline, (size, weight))
            .unwrap_or(Look::Unsure)
    };
    let mut results = Vec::new();
    if block.contrast_runs.is_empty() {
        if let Some(outline) = &block.outline {
            results.push(measure(outline, default.0, default.1));
        }
    } else {
        for run in &block.contrast_runs {
            results.push(measure(&run.outline, run.size, run.weight));
        }
    }
    if results.is_empty() || block.missing > 0 || block.unpainted > 0 {
        results.push(Look::Unsure);
    }
    results
}

fn look(
    scene: &mut Scene,
    roots: &[usize],
    index: usize,
    level: Level,
    background: [u8; 3],
    outline: &tiny_skia::Path,
    (size, weight): (f32, u16),
) -> Result<Look, String> {
    let item = &scene.items[index];
    let is_bold = weight >= 700;
    let flat = geometry::cover(item.world, geometry::from_path(outline));
    let Some(area) = projected(scene, index, flat, None) else {
        return Ok(Look::Hidden);
    };
    let world = item.world;
    let stretch = (world.sx * world.sy - world.kx * world.ky).abs().sqrt();
    let size = size * stretch;
    let is_hidden = upwards(scene, index).any(|at| scene.items[at].node.opacity <= 0.);
    if is_hidden || !(size > 0.5 && area.width > 0. && area.height > 0.) {
        return Ok(Look::Hidden);
    }
    let room = (MOST_PIXELS / (area.width * area.height)).sqrt();
    let scale = (LETTER / size).clamp(0.5, 4.).min(room);
    let (width, height) = paint::pixels(area, scale, |side| side.ceil().max(1.))?;
    let letters = paint::render(
        &stencil(scene, index, outline),
        &[0],
        area,
        scale,
        width,
        height,
    )?;
    let draw = |scene: &Scene| paint::render(scene, roots, area, scale, width, height);

    let shown = draw(scene)?;
    scene.items[index].node.visible = false;
    let bare = draw(scene);
    scene.items[index].node.visible = true;
    let bare = bare?;

    let parts = letters.pixels().iter().map(|pixel| pixel.alpha());
    let covered = parts.enumerate().filter(|(_, part)| *part >= COVERED);
    let covered: Vec<_> = covered.collect();
    if covered.len() < FEWEST {
        return Ok(Look::Unsure);
    }
    let pairs: Vec<_> = covered
        .iter()
        .map(|(at, part)| {
            let (over, under) = (
                color(&shown, *at, background),
                color(&bare, *at, background),
            );
            let part = f32::from(*part) / 255.;
            let own = |i: usize| (under[i] + (over[i] - under[i]) / part).clamp(0., 255.);
            (std::array::from_fn::<f32, 3, _>(own), under)
        })
        .collect();
    let is_close = |(a, b): &([f32; 3], [f32; 3])| (0..3).all(|i| (a[i] - b[i]).abs() < CLOSE);
    let shows: Vec<bool> = if pairs.iter().any(is_close) {
        let kept = scene.items[index].clone();
        let mut in_color = |color: &str| {
            recolor(&mut scene.items[index], color);
            let drawn = draw(scene);
            scene.items[index] = kept.clone();
            drawn
        };
        let (light, dark) = (in_color("#FFFFFF")?, in_color("#000000")?);
        let shows = |(at, part): &(usize, u8)| {
            let (light, dark) = (
                color(&light, *at, background),
                color(&dark, *at, background),
            );
            let apart = (0..3)
                .map(|i| (light[i] - dark[i]).abs())
                .fold(0., f32::max);
            apart / f32::from(*part) >= 0.15
        };
        covered.iter().map(shows).collect()
    } else {
        vec![true; pairs.len()]
    };
    let whole = |color: [f32; 3]| color.map(|channel| channel.round() as u8);
    let mut found: Vec<_> = pairs
        .iter()
        .zip(&shows)
        .filter(|(_, shows)| **shows)
        .map(|((text, behind), _)| {
            let (text, behind) = (whole(*text), whole(*behind));
            (contrast_ratio(text, behind), text, behind)
        })
        .collect();
    if found.len() < FEWEST.max(covered.len() / 20) {
        return Ok(Look::Hidden);
    }
    let needed = level.needs(size >= 24. || (is_bold && size >= 18.66));
    let low = found.iter().filter(|(ratio, ..)| ratio + ROUNDING < needed);
    let below = low.count() as f32 / found.len() as f32;
    let place = (found.len() as f32 * STRAY) as usize;
    let (_, (ratio, text, behind), _) =
        found.select_nth_unstable_by(place, |a, b| a.0.total_cmp(&b.0));
    Ok(Look::Read(ContrastReading {
        ratio: *ratio,
        needed,
        below,
        text: *text,
        behind: *behind,
        size,
        is_bold,
    }))
}

/// Only the letters of a text, opaque, in the tilted layers around it. The painter draws both alike,
/// so each pixel has as much of the letters here as in the design.
fn stencil(scene: &Scene, text: usize, outline: &tiny_skia::Path) -> Scene {
    let mut chain: Vec<_> = upwards(scene, text)
        .filter(|at| *at == text || scene.items[*at].is_tilted())
        .collect();
    chain.reverse();
    let last = chain.len() - 1;
    let place = |(at, index): (usize, &usize)| {
        let mut item = scene.items[*index].clone();
        item.parent_index = at.checked_sub(1);
        if at == last {
            let node: &mut Node = &mut item.node;
            node.opacity = 1.;
            node.shadow = None;
            node.appearance = Appearance::default();
            let mut marks = crate::text::Block::default();
            marks.outline = Some(outline.clone());
            item.text = Some(Arc::new(marks));
            recolor(&mut item, "#000000");
        } else {
            item.children = vec![at + 1];
            *item.node = Node {
                kind: Kind::Group,
                ..Node::default()
            };
        }
        item
    };
    Scene {
        items: chain.iter().enumerate().map(place).collect(),
        depth: chain.len(),
        ..Scene::default()
    }
}

/// Where an area in the plane of a layer shows in the plane of a tilted layer around it, or on the
/// page without one. `None` when it is seen from the side.
fn projected(scene: &Scene, index: usize, area: Rect, within: Option<usize>) -> Option<Rect> {
    upwards(scene, index)
        .take_while(|at| Some(*at) != within)
        .map(|at| &scene.items[at])
        .filter(|item| item.is_tilted())
        .try_fold(area, |area, item| item.lens()?.cover(area))
}

/// A pixel over an opaque color, in 0 to 255.
fn color(pixmap: &Pixmap, at: usize, background: [u8; 3]) -> [f32; 3] {
    let pixel = pixmap.pixels()[at];
    let clear = 1. - f32::from(pixel.alpha()) / 255.;
    let own = [pixel.red(), pixel.green(), pixel.blue()];
    std::array::from_fn(|i| f32::from(own[i]) + f32::from(background[i]) * clear)
}

fn recolor(item: &mut Item, color: &str) {
    let source = Source::Solid {
        color: color.into(),
    };
    let node: &mut Node = &mut item.node;
    node.fill = None;
    node.stroke = None;
    node.appearance.fills = vec![Paint::new(source, Mix::default())];
    if let Some(text) = &mut item.text
        && !text.tints.is_empty()
    {
        for tint in &mut Arc::make_mut(text).tints {
            tint.color = color.into();
        }
    }
}

fn finding(
    work: &Work,
    index: usize,
    read: &[(f64, ContrastReading)],
    step: Option<f64>,
    last: Option<f64>,
) -> Option<Finding> {
    let low: Vec<_> = read
        .iter()
        .filter(|(_, reading)| reading.is_low())
        .collect();
    let share = |reading: &ContrastReading| reading.ratio / reading.needed;
    let (worst_ms, worst) = **low
        .iter()
        .min_by(|a, b| share(&a.1).total_cmp(&share(&b.1)))?;
    let (from_ms, to_ms) = (low[0].0, low[low.len() - 1].0);
    let total = step.map(|step| step * low.len() as f64);
    let stays = last == Some(to_ms);
    let is_brief = total.is_some_and(|ms| ms < BRIEF) && !stays && low.len() * 4 < read.len();
    let now = work.scene.at(worst_ms);
    let item = &now.items[index];
    let name = quoted(item);
    // Rounded down, so that a ratio that misses never reads as one that doesn't.
    let ratio = format!("{:.1}", (worst.ratio * 10.).floor() / 10.);
    let is_large = worst.needed == work.options.level.needs(true);
    let kind = match (is_large, worst.is_bold) {
        (true, true) => "large bold text",
        (true, false) => "large text",
        _ => "text of this size",
    };
    let mut detail = format!(
        "At {} it has {ratio} to 1 against what is behind it. WCAG {} asks for {} to 1 for {kind} \
         ({:.0} units).",
        seconds(worst_ms),
        work.options.level.name(),
        worst.needed,
        worst.size,
    );
    match total {
        Some(_) if low.len() == read.len() && read.len() > 1 => {
            detail.push_str(" It is too low at every moment Ink looked at.");
        }
        Some(_) if is_brief => {
            detail.push_str(" That is brief, as when text fades in or something passes behind it.");
        }
        Some(ms) => detail.push_str(&format!(" It is too low for about {:.1} s.", ms / 1000.)),
        None => {}
    }
    let mut layers = vec![Affected::new(item, Role::Subject)];
    let around = around(&now, index);
    layers.extend(
        around
            .iter()
            .map(|at| Affected::new(&now.items[*at], Role::Around)),
    );
    Some(Finding {
        issue: Issue::LowContrast,
        is_warning: !is_brief,
        title: format!("{name} has {ratio} to 1 contrast"),
        detail,
        advice: if luminance(worst.text) >= luminance(worst.behind) {
            "Put a darker or solid area behind the text, or change its color."
        } else {
            "Put a lighter or solid area behind the text, or change its color."
        },
        layers,
        from_ms,
        to_ms,
        worst_ms,
        measured: Measured::Contrast {
            ratio: worst.ratio,
            needed: worst.needed,
            below: worst.below,
            text: worst.text,
            behind: worst.behind,
        },
    })
}

/// What moves over or under a text, from front to back, or else what it is on.
fn around(scene: &Scene, text: usize) -> Vec<usize> {
    // Two layers on one card are compared as it lies flat. The upright boxes around what shows of
    // them can overlap when they don't.
    let both = |index: usize, area: Rect| {
        let card = upwards(scene, text).find(|at| {
            scene.items[*at].is_tilted() && upwards(scene, index).any(|around| around == *at)
        });
        let bounds = projected(scene, text, scene.items[text].bounds, card)?;
        Some((bounds, projected(scene, index, area, card)?))
    };
    let touches = |index: &usize| {
        let item = &scene.items[*index];
        let opacity: f32 = upwards(scene, *index)
            .map(|at| scene.items[at].node.opacity)
            .product();
        *index != text
            && item.visible
            && opacity > 0.05
            && is_painted(item)
            && both(*index, item.flat_reach())
                .is_some_and(|(bounds, reach)| geometry::intersect(reach, bounds).is_some())
    };
    let touching: Vec<_> = (0..scene.items.len()).rev().filter(touches).collect();
    let moves = |index: &&usize| upwards(scene, **index).any(|at| plays(scene, &scene.items[at]));
    let mut moving: Vec<_> = touching.iter().filter(moves).copied().collect();
    if moving.is_empty() {
        let is_under = |index: &&usize| {
            **index < text
                && both(**index, scene.items[**index].bounds)
                    .is_some_and(|(bounds, under)| holds(under, middle(bounds)))
        };
        moving.extend(touching.iter().find(is_under));
    }
    moving.truncate(MOST_AROUND);
    moving
}

fn middle(rect: Rect) -> Point {
    Point {
        x: rect.x + rect.width / 2.,
        y: rect.y + rect.height / 2.,
    }
}

fn holds(rect: Rect, point: Point) -> bool {
    (rect.x..=rect.x + rect.width).contains(&point.x)
        && (rect.y..=rect.y + rect.height).contains(&point.y)
}
