//! Keyframes. A number that follows one of the author's tracks gets that track's own keys and
//! curves. Any other gets the values it has on each frame, without those a straight line covers.

use super::super::clock::Clock;
use ink_model::{AnimatedKind, Animation, Curve, Ease, Easing, KeyValue, Playback, Repeat, Track};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

/// Handles of a steady curve.
const STEADY: [f32; 4] = [1. / 3., 1. / 3., 2. / 3., 2. / 3.];
/// A track with more pieces than this is sampled instead.
const MOST_PIECES: usize = 20_000;
/// The part of a frame a jump takes, because two keys can't be at the same time.
const JUMP: f64 = 0.001;
/// Frames one straight line may cover.
const LONGEST_LINE: usize = 240;

/// How numbers get from one key to the next, with times in frames.
#[derive(Clone, Debug)]
pub struct Piece {
    pub from: f64,
    pub to: f64,
    a: Vec<f32>,
    b: Vec<f32>,
    curve: [f32; 4],
}

impl Piece {
    fn at(&self, frame: f64) -> Vec<f32> {
        let part = ((frame - self.from) / (self.to - self.from).max(1e-9)).clamp(0., 1.);
        let along = bend(self.curve, part as f32);
        let pairs = self.a.iter().zip(&self.b);
        pairs.map(|(a, b)| a + (b - a) * along).collect()
    }
}

/// The same curve that `ink_model` plays.
fn bend([x1, y1, x2, y2]: [f32; 4], x: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x.clamp(0., 1.);
    }
    let along = |a: f32, b: f32, t: f32| {
        let rest = 1. - t;
        3. * rest * rest * t * a + 3. * rest * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..24 {
        let middle = (low + high) / 2.;
        if along(x1, x2, middle) < x {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(y1, y2, (low + high) / 2.)
}

fn numbers(value: &KeyValue) -> Vec<f32> {
    match value {
        KeyValue::Number(number) => vec![*number],
        KeyValue::Color(color) => {
            let color = crate::style::color(color);
            vec![color.red(), color.green(), color.blue(), color.alpha()]
        }
        // Shapes are written as they show, anchor by anchor.
        KeyValue::Path(_) => vec![],
    }
}

/// What a track does over an export. `None` when that is too much to write down.
pub fn pieces(animation: &Animation, track: &Track, clock: &Clock) -> Option<Vec<Piece>> {
    if track.property.kind() == AnimatedKind::Path {
        return None;
    }
    let ms = f64::from(animation.ms).max(1.);
    let begin = f64::from(animation.delay_ms);
    let times = match animation.repeat {
        Repeat::Times(times) => f64::from(times),
        Repeat::Endless(_) => f64::INFINITY,
    };
    let first = ((clock.start - begin) / ms)
        .floor()
        .clamp(0., (times - 1.).max(0.));
    let last = ((clock.end() - begin) / ms)
        .ceil()
        .min(times)
        .max(first + 1.);
    if (last - first) * track.keys.len() as f64 > MOST_PIECES as f64 {
        return None;
    }
    let mut out = Vec::new();
    for round in first as u64..last as u64 {
        let backwards = match animation.direction {
            Playback::Normal => false,
            Playback::Reverse => true,
            Playback::Alternate => round % 2 == 1,
        };
        let start = begin + round as f64 * ms;
        let mut put = |[from, to]: [f32; 2], a: Vec<f32>, b: Vec<f32>, curve: [f32; 4]| {
            let when = |at: f32| {
                let at = if backwards { 1. - at } else { at };
                clock.frame(start + f64::from(at) * ms)
            };
            let (from, to) = (when(from), when(to));
            out.push(if backwards {
                let [x1, y1, x2, y2] = curve;
                Piece {
                    from: to,
                    to: from,
                    a: b,
                    b: a,
                    curve: [1. - x2, 1. - y2, 1. - x1, 1. - y1],
                }
            } else {
                Piece {
                    from,
                    to,
                    a,
                    b,
                    curve,
                }
            });
        };
        let (head, tail) = (track.keys.first()?, track.keys.last()?);
        if head.at > 0. {
            let value = numbers(&head.value);
            put([0., head.at], value.clone(), value, STEADY);
        }
        for pair in track.keys.windows(2) {
            let (from, to) = (&pair[0], &pair[1]);
            if to.at <= from.at {
                continue;
            }
            let (a, b) = (numbers(&from.value), numbers(&to.value));
            let third = 1. / 3.;
            let ease = from.easing.unwrap_or(Ease::Named(Easing::Linear));
            match ease {
                Ease::Named(Easing::Linear) => put([from.at, to.at], a, b, STEADY),
                // These are cubic, so a curve can be exactly the same.
                Ease::Named(Easing::EaseIn) => {
                    put([from.at, to.at], a, b, [third, 0., 2. * third, 0.]);
                }
                Ease::Named(Easing::EaseOut) => {
                    put([from.at, to.at], a, b, [third, 1., 2. * third, 1.]);
                }
                Ease::Named(Easing::EaseInOut) => {
                    let half: Vec<_> = a.iter().zip(&b).map(|(a, b)| (a + b) / 2.).collect();
                    let middle = (from.at + to.at) / 2.;
                    put(
                        [from.at, middle],
                        a,
                        half.clone(),
                        [third, 0., 2. * third, 0.],
                    );
                    put([middle, to.at], half, b, [third, 1., 2. * third, 1.]);
                }
                Ease::Curve(Curve { bezier }) => put([from.at, to.at], a, b, bezier),
                // Springs have no curve of their own, so short lines follow them.
                _ => {
                    let length = f64::from(to.at - from.at) * ms * 60. / 1000.;
                    let steps = (length.ceil() as usize).clamp(1, 600);
                    let place =
                        |step: usize| from.at + (to.at - from.at) * step as f32 / steps as f32;
                    let mut last = a;
                    for step in 1..=steps {
                        let value = if step == steps {
                            b.clone()
                        } else {
                            numbers(&track.value(place(step), animation.ms)?)
                        };
                        put([place(step - 1), place(step)], last, value.clone(), STEADY);
                        last = value;
                    }
                }
            }
        }
        if tail.at < 1. {
            let value = numbers(&tail.value);
            put([tail.at, 1.], value.clone(), value, STEADY);
        }
        if out.len() > MOST_PIECES {
            return None;
        }
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    Some(out)
}

/// What a track shows on each frame, and what it was about to show where it jumps on that frame.
pub struct Guide {
    pieces: Vec<Piece>,
    shown: Vec<(Vec<f32>, Option<Vec<f32>>)>,
}

impl Guide {
    pub fn new(pieces: Vec<Piece>, frames: u32) -> Option<Self> {
        pieces.first()?;
        let shown = (0..frames).map(|frame| {
            let frame = f64::from(frame);
            // A moment at the edge of a piece can round to either side of it.
            let next = pieces.partition_point(|piece| piece.from <= frame + 1e-6);
            let index = next.saturating_sub(1);
            let is_edge = index > 0 && frame - pieces[index].from < 1e-3;
            let before = is_edge.then(|| pieces[index - 1].b.clone());
            (pieces[index].at(frame), before)
        });
        let shown = shown.collect();
        Some(Self { pieces, shown })
    }
}

/// The numbers of one property on each frame.
pub type Samples = Vec<Arc<[f32]>>;

/// What the numbers of a property are.
#[derive(Clone, Copy)]
pub enum Form {
    /// Lengths, angles and percentages.
    Numbers,
    /// Red, green and blue from 0 to 1.
    Color,
    /// Stops of a gradient, from 0 to 1.
    Ramp,
    /// Anchors with their handles, one after the other.
    Path { closed: bool },
}

impl Form {
    /// How far a written value may be from the one Ink shows.
    fn slack(self) -> f32 {
        match self {
            Self::Color | Self::Ramp => 0.0021,
            Self::Numbers | Self::Path { .. } => 0.01,
        }
    }

    fn write(self, values: &[f32]) -> Value {
        match self {
            Self::Color => {
                let mut color: Vec<_> = values.iter().map(|value| n(*value)).collect();
                color.push(1.);
                json!(color)
            }
            Self::Path { closed } => {
                let part = |from: usize| -> Vec<[f64; 2]> {
                    let points = values.chunks_exact(6);
                    points.map(|p| [n(p[from]), n(p[from + 1])]).collect()
                };
                json!({ "i": part(0), "o": part(2), "v": part(4), "c": closed })
            }
            Self::Numbers if values.len() == 1 => json!(n(values[0])),
            Self::Numbers | Self::Ramp => {
                json!(values.iter().map(|value| n(*value)).collect::<Vec<_>>())
            }
        }
    }
}

/// Shortens a number to four decimals. Adding zero turns -0 into 0.
pub fn n(value: f32) -> f64 {
    (f64::from(value) * 1e4).round() / 1e4 + 0.
}

/// A property that never moves.
pub fn fixed(value: impl Into<Value>) -> Value {
    json!({ "a": 0, "k": value.into() })
}

/// A property from its value on each frame. The flag tells whether it moves.
pub fn property(samples: &Samples, guides: &[Guide], form: Form) -> (Value, bool) {
    let first = &samples[0];
    let slack = form.slack();
    if samples
        .iter()
        .all(|now| Arc::ptr_eq(now, first) || near(now, first, slack / 4.))
    {
        return (fixed(form.write(first)), false);
    }
    let followed = guides
        .iter()
        .find_map(|guide| follow(samples, guide, slack));
    let pieces = followed.unwrap_or_else(|| lines(samples, slack));
    (json!({ "a": 1, "k": keys(&pieces, form) }), true)
}

fn near(a: &[f32], b: &[f32], slack: f32) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| (a - b).abs() <= slack + b.abs() * 1e-5)
}

/// The keys of a track, moved to the scale of the property, if it follows that track.
fn follow(samples: &Samples, guide: &Guide, slack: f32) -> Option<Vec<Piece>> {
    let width = samples[0].len();
    let channels = guide.shown[0].0.len();
    // A color is written as three numbers, and its alpha as a strength of its own.
    let channel = |index: usize| match (channels, width) {
        (1, _) => Some(0),
        (4, 1) => Some(3),
        (4, 3) => Some(index),
        _ => None,
    };
    let mut lines = Vec::with_capacity(width);
    for index in 0..width {
        let from = channel(index)?;
        let shown = || guide.shown.iter().map(|(now, _)| now[from]).enumerate();
        let low = shown().min_by(|a, b| a.1.total_cmp(&b.1))?;
        let high = shown().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let own = |frame: usize| samples[frame][index];
        let factor = if high.1 - low.1 > 1e-6 {
            (own(high.0) - own(low.0)) / (high.1 - low.1)
        } else {
            0.
        };
        lines.push((from, own(low.0) - factor * low.1, factor));
    }
    let put = |values: &[f32]| -> Vec<f32> {
        let line = lines.iter();
        line.map(|(from, base, factor)| base + factor * values[*from])
            .collect()
    };
    let fits = samples
        .iter()
        .zip(&guide.shown)
        .all(|(own, (now, before))| {
            near(own, &put(now), slack)
                || before
                    .as_ref()
                    .is_some_and(|before| near(own, &put(before), slack))
        });
    fits.then(|| {
        let pieces = guide.pieces.iter().map(|piece| Piece {
            a: put(&piece.a),
            b: put(&piece.b),
            ..piece.clone()
        });
        pieces.collect()
    })
}

/// Straight lines through what each frame shows.
fn lines(samples: &Samples, slack: f32) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut start = 0;
    while start + 1 < samples.len() {
        let from = &samples[start];
        let mut end = start + 1;
        while end + 1 < samples.len() && end - start < LONGEST_LINE {
            let to = &samples[end + 1];
            let length = (end + 1 - start) as f32;
            let is_straight = (start + 1..=end).all(|at| {
                let part = (at - start) as f32 / length;
                let mut values = samples[at].iter().zip(from.iter().zip(to.iter()));
                values.all(|(own, (a, b))| (a + (b - a) * part - own).abs() <= slack)
            });
            if !is_straight {
                break;
            }
            end += 1;
        }
        out.push(Piece {
            from: start as f64,
            to: end as f64,
            a: from.to_vec(),
            b: samples[end].to_vec(),
            curve: STEADY,
        });
        start = end;
    }
    out
}

fn keys(pieces: &[Piece], form: Form) -> Vec<Value> {
    // By time, so that a key that takes the place of another replaces it.
    let mut out: BTreeMap<i64, Value> = BTreeMap::new();
    let tick = |frame: f64| (frame / JUMP).round() as i64;
    let time = |tick: i64| tick as f64 * JUMP;
    let start = |values: &[f32]| match form {
        Form::Numbers if values.len() == 1 => json!([n(values[0])]),
        Form::Path { .. } => json!([form.write(values)]),
        _ => form.write(values),
    };
    let mut put = |at: i64, values: &[f32], curve: [f32; 4]| {
        let handle = |x: f32, y: f32| match form {
            Form::Path { .. } => json!({ "x": n(x), "y": n(y) }),
            _ => {
                let count = values.len() + usize::from(matches!(form, Form::Color));
                json!({ "x": vec![n(x); count], "y": vec![n(y); count] })
            }
        };
        let [x1, y1, x2, y2] = curve;
        let mut key = json!({ "t": n4(time(at)), "s": start(values) });
        key["o"] = handle(x1, y1);
        key["i"] = handle(x2, y2);
        out.insert(at, key);
    };
    for (index, piece) in pieces.iter().enumerate() {
        let (from, to) = (tick(piece.from), tick(piece.to));
        if to <= from + 1 {
            continue;
        }
        put(from, &piece.a, piece.curve);
        match pieces.get(index + 1) {
            Some(next) if next.a == piece.b && tick(next.from) == to => {}
            Some(next) if tick(next.from) == to => put(to - 1, &piece.b, STEADY),
            _ => put(to, &piece.b, STEADY),
        }
    }
    let mut keys: Vec<_> = out.into_values().collect();
    if let Some(last) = keys.last_mut().and_then(Value::as_object_mut) {
        last.remove("o");
        last.remove("i");
    }
    keys
}

fn n4(value: f64) -> f64 {
    (value * 1e4).round() / 1e4 + 0.
}
