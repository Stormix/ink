//! Motion that goes on, that is large, or that a design can't do without.

use super::{
    Affected, Finding, Issue, Measured, Report, Role, Work, has_keys, plays, quoted, seconds,
    upwards,
};
use crate::{Item, Scene, film::FilmError, geometry};
use ink_model::{Animation, Kind, Open, Rect};

/// Motion that starts by itself and goes on for longer needs a way to stop it, in WCAG 2.2.2.
const LONG: f64 = 5_000.;
/// Moments that places are compared at.
const LOOKS: u32 = 48;
/// Ink's own idea of large: across half of the frame, or a big layer that grows by half or turns
/// halfway round.
const FAR: f32 = 0.5;
const GROWS: f32 = 1.5;
const TURNS: f32 = 180.;
const BIG: f32 = 0.25;
const MOST_LAYERS: usize = 8;

pub(super) fn find(work: &Work, report: &mut Report) -> Result<(), FilmError> {
    let scene = work.scene;
    let players: Vec<_> = (0..scene.items.len())
        .filter(|index| {
            let item = &scene.items[*index];
            item.visible && plays(scene, item) && work.is_chosen(*index)
        })
        .collect();
    let mut moments = Vec::new();
    let span = report.end_ms - report.start_ms;
    let mut scenes = Vec::new();
    for look in 0..LOOKS {
        work.guard.cancelled()?;
        let ms = report.start_ms + span * f64::from(look) / f64::from(LOOKS - 1);
        moments.push(ms);
        scenes.push(places(&scene.at(ms), &players));
    }
    keep_moving(scene, &players, report);
    for (at, index) in players.iter().enumerate() {
        let path: Vec<_> = scenes.iter().map(|places| places[at]).collect();
        report.findings.extend(large(work, *index, &path, &moments));
    }
    hidden(work, report);
    Ok(())
}

/// Where a layer is at one moment, apart from what moves it from outside.
#[derive(Clone, Copy)]
struct Place {
    middle: [f32; 2],
    turn: f32,
    stretch: f32,
    size: f32,
}

fn places(scene: &Scene, players: &[usize]) -> Vec<Place> {
    let stretch = |index: usize| {
        let world = scene.items[index].world;
        (world.sx * world.sy - world.kx * world.ky).abs().sqrt()
    };
    let place = |index: &usize| {
        let item = &scene.items[*index];
        let (local, bounds) = (item.local, item.bounds);
        let around = item.parent_index.map_or(1., stretch);
        Place {
            middle: [local.x + local.width / 2., local.y + local.height / 2.],
            turn: item.node.rotation,
            stretch: stretch(*index) / around.max(1e-6),
            size: bounds.width * bounds.height,
        }
    };
    players.iter().map(place).collect()
}

fn animations(item: &Item) -> impl Iterator<Item = &Animation> {
    item.node.design.motion.values().filter_map(Open::known)
}

/// Whether it changes where or how large a layer is, and not only its colors.
fn moves(animation: &Animation) -> bool {
    let mut tracks = animation.tracks.iter();
    tracks.any(|track| {
        ["x", "y", "rotation", "scale", "width", "height"].contains(&track.property.as_str())
    })
}

/// How long some of a layer's animations run. `None` when they never stop.
fn lasts(item: &Item, which: impl Fn(&Animation) -> bool) -> Option<f64> {
    let each = animations(item).filter(|animation| which(animation));
    each.map(|animation| {
        let begins = f64::from(animation.delay_ms.max(0.));
        animation.end().map(|end| end - begins)
    })
    .try_fold(0., |most: f64, ms| Some(most.max(ms?)))
}

fn keep_moving(scene: &Scene, players: &[usize], report: &mut Report) {
    let is_long = |ms: Option<f64>| ms.is_none_or(|ms| ms > LONG);
    let (mut moving, mut changing) = (vec![], vec![]);
    for index in players {
        let item = &scene.items[*index];
        let paints = scene.shaders.moves(item)
            || item
                .node
                .images()
                .any(|asset| scene.videos.iter().any(|video| video == asset));
        let ms = if paints { None } else { lasts(item, moves) };
        if is_long(ms) {
            moving.push((*index, ms));
            continue;
        }
        let ms = lasts(item, |_| true);
        if is_long(ms) {
            changing.push((*index, ms));
        }
    }
    for (layers, is_warning) in [(moving, true), (changing, false)] {
        let Some((first, _)) = layers.first() else {
            continue;
        };
        let longest = layers.iter().map(|(_, ms)| *ms);
        let longest = longest.reduce(|a, b| Some(a?.max(b?))).flatten();
        let name = quoted(&scene.items[*first]);
        let who = match layers.len() {
            1 => name,
            2 => format!("{name} and 1 more layer"),
            count => format!("{name} and {} more layers", count - 1),
        };
        let one = layers.len() == 1;
        let what = match (is_warning, longest, one) {
            (true, None, true) => "never stops moving".to_owned(),
            (true, None, false) => "never stop moving".to_owned(),
            (false, None, true) => "never stops changing color or opacity".to_owned(),
            (false, None, false) => "never stop changing color or opacity".to_owned(),
            (true, Some(ms), true) => format!("moves for {}", seconds(ms)),
            (true, Some(ms), false) => format!("move for up to {}", seconds(ms)),
            (false, Some(ms), true) => format!("changes color or opacity for {}", seconds(ms)),
            (false, Some(ms), false) => {
                format!("change color or opacity for up to {}", seconds(ms))
            }
        };
        report.findings.push(Finding {
            issue: Issue::KeepsMoving,
            is_warning,
            title: format!("{who} {what}"),
            detail: "It starts by itself. WCAG 2.2.2 asks for a way to pause, stop or hide motion \
                     beside other content that goes on for more than 5 seconds."
                .into(),
            advice: "Let it end within 5 seconds, or add a way to pause it. Show the layers at \
                     rest when the system asks for reduced motion.",
            layers: named(scene, layers.iter().map(|(index, _)| *index)),
            from_ms: report.start_ms,
            to_ms: report.end_ms,
            worst_ms: report.start_ms,
            measured: Measured::Motion { ms: longest },
        });
    }
}

fn named(scene: &Scene, layers: impl Iterator<Item = usize>) -> Vec<Affected> {
    layers
        .take(MOST_LAYERS)
        .map(|index| Affected::new(&scene.items[index], Role::Subject))
        .collect()
}

/// The frame a layer is on, or else the layer itself.
fn screen(work: &Work, index: usize) -> Rect {
    let scene = work.scene;
    let frame = upwards(scene, index).filter(|at| scene.items[*at].node.kind == Kind::Frame);
    frame
        .last()
        .map_or(scene.items[index].reach, |at| scene.items[at].bounds)
}

fn large(work: &Work, index: usize, path: &[Place], moments: &[f64]) -> Option<Finding> {
    let item = &work.scene.items[index];
    if !has_keys(item) {
        return None;
    }
    let screen = screen(work, index);
    let short = screen.width.min(screen.height).max(1.);
    let spread = |read: fn(&Place) -> f32| {
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for place in path {
            (low, high) = (low.min(read(place)), high.max(read(place)));
        }
        [low, high]
    };
    let [left, right] = spread(|place| place.middle[0]);
    let [top, bottom] = spread(|place| place.middle[1]);
    let [little, much] = spread(|place| place.stretch);
    let [back, on] = spread(|place| place.turn);
    let [_, size] = spread(|place| place.size);
    let is_big = size >= BIG * screen.width * screen.height;
    let travel = (right - left).hypot(bottom - top);
    let what = if travel >= FAR * short {
        format!(
            "moves {travel:.0} units on a frame of {:.0} × {:.0}",
            screen.width, screen.height
        )
    } else if is_big && much >= GROWS * little.max(0.01) {
        format!("grows from {:.0}% to {:.0}%", little * 100., much * 100.)
    } else if is_big && on - back >= TURNS {
        format!("turns by {:.0}°", on - back)
    } else {
        return None;
    };
    // The moment it is furthest from where it began.
    let away = |place: &Place| {
        let from = &path[0];
        (place.middle[0] - from.middle[0]).hypot(place.middle[1] - from.middle[1]) / short
            + (place.stretch - from.stretch).abs()
            + (place.turn - from.turn).abs() / 360.
    };
    let far = path.iter().zip(moments);
    let (_, worst) = far.max_by(|a, b| away(a.0).total_cmp(&away(b.0)))?;
    Some(Finding {
        issue: Issue::LargeMovement,
        is_warning: false,
        title: format!("{} {what}", quoted(item)),
        detail: "Some people ask their device for less motion. Large movement is what they most \
                 often want to go without. This is Ink’s own measure, not a WCAG limit."
            .into(),
        advice: "For reduced motion, show the layer at rest or fade it in place.",
        layers: vec![Affected::new(item, Role::Subject)],
        from_ms: moments[0],
        to_ms: moments[moments.len() - 1],
        worst_ms: *worst,
        measured: Measured::Motion {
            ms: lasts(item, moves),
        },
    })
}

/// Whether some of a layer is there to see.
fn shows(scene: &Scene, index: usize) -> bool {
    let item = &scene.items[index];
    let opacity: f32 = upwards(scene, index)
        .map(|at| scene.items[at].node.opacity)
        .product();
    let mut seen = Some(item.bounds);
    for at in upwards(scene, index).skip(1) {
        let around = &scene.items[at];
        if around.node.clip {
            seen = seen.and_then(|seen| geometry::intersect(seen, around.bounds));
        }
    }
    let is_there = seen.is_some_and(|seen| seen.width > 0. && seen.height > 0.);
    item.visible && opacity > 0.05 && is_there
}

/// Text and pictures that only motion brings in.
fn hidden(work: &Work, report: &mut Report) {
    let scene = work.scene;
    let is_content =
        |item: &Item| item.node.kind == Kind::Text || item.node.images().next().is_some();
    let missing: Vec<_> = (0..scene.items.len())
        .filter(|index| {
            let mut around = upwards(scene, *index);
            is_content(&scene.items[*index])
                && scene.items[*index].visible
                && work.is_chosen(*index)
                && around.any(|at| has_keys(&scene.items[at]))
                && !shows(scene, *index)
        })
        .collect();
    if missing.is_empty() {
        return;
    }
    let mut first = vec![None; missing.len()];
    let span = report.end_ms - report.start_ms;
    let mut last = vec![false; missing.len()];
    let mut count = vec![0; missing.len()];
    for look in 0..LOOKS {
        let ms = report.start_ms + span * f64::from(look) / f64::from(LOOKS - 1);
        let now = scene.at(ms);
        for (at, index) in missing.iter().enumerate() {
            last[at] = shows(&now, *index);
            if last[at] {
                first[at].get_or_insert(ms);
                count[at] += 1;
            }
        }
    }
    let layers = missing.iter().enumerate();
    // Something that only flies past is not missed.
    let layers = layers.filter(|(at, _)| last[*at] || count[*at] * 2 >= LOOKS);
    let layers: Vec<_> = layers
        .filter_map(|(at, index)| Some((*index, first[at]?)))
        .collect();
    let Some((index, from)) = layers.first().copied() else {
        return;
    };
    let name = quoted(&scene.items[index]);
    let title = match layers.len() {
        1 => format!("{name} is hidden when motion is off"),
        2 => format!("{name} and 1 more layer are hidden when motion is off"),
        count => format!(
            "{name} and {} more layers are hidden when motion is off",
            count - 1
        ),
    };
    report.findings.push(Finding {
        issue: Issue::HiddenAtRest,
        is_warning: true,
        title,
        detail: format!(
            "It shows from {}, but only an animation brings it in. Without motion, a layer keeps \
             its own position and opacity.",
            seconds(from)
        ),
        advice: "Give the layer the look it should end with, and let the animation start from the \
                 hidden one.",
        layers: named(scene, layers.iter().map(|(index, _)| *index)),
        from_ms: from,
        to_ms: report.end_ms,
        worst_ms: report.start_ms,
        measured: Measured::Hidden,
    });
}
