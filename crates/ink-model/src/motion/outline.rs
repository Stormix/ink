//! A path as a value of its own, written as SVG path data.

use super::*;
use std::{fmt::Write, sync::Arc};

/// The most anchors in one path that a key or a route holds.
pub const MOST_ANCHORS: usize = 10_000;
/// The furthest a coordinate can be from the origin.
const FURTHEST: f64 = 10_000_000.;

/// The contours of a path without what only matters while someone edits it, so that equal shapes
/// are equal values. A copy shares its anchors.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Outline(Arc<PathData>);

impl Outline {
    pub fn new(path: &PathData) -> Self {
        let contours = path.contours.iter();
        let contours = contours.filter(|contour| contour.anchors.len() > 1);
        let mut path = PathData {
            contours: contours.cloned().collect(),
        };
        for anchor in path.contours.iter_mut().flat_map(|own| &mut own.anchors) {
            anchor.smooth = false;
        }
        Self(Arc::new(path))
    }

    pub fn path(&self) -> &PathData {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.contours.is_empty()
    }

    /// Whether text could be path data and not a color.
    pub(super) fn is_written(text: &str) -> bool {
        text.trim_start().starts_with(['M', 'm'])
    }
}

impl TryFrom<String> for Outline {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let path = Reader::read(&text)?;
        if path.contours.is_empty() {
            return Err("the path draws nothing".into());
        }
        Ok(Self(Arc::new(path)))
    }
}

impl From<Outline> for String {
    fn from(outline: Outline) -> Self {
        outline.to_string()
    }
}

impl std::fmt::Display for Outline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = String::new();
        let put = |out: &mut String, letter: char, points: &[Point]| {
            out.push(letter);
            for (index, point) in points.iter().enumerate() {
                let gap = if index == 0 { "" } else { " " };
                // Adding zero turns -0 into 0.
                let _ = write!(out, "{gap}{} {}", point.x + 0., point.y + 0.);
            }
        };
        for contour in &self.0.contours {
            let anchors = &contour.anchors;
            put(&mut out, 'M', &[anchors[0].position]);
            let back = contour.closed.then_some(&anchors[0]);
            for (index, to) in anchors.iter().skip(1).chain(back).enumerate() {
                let from = &anchors[index];
                if from.outgoing.is_some() || to.incoming.is_some() {
                    let a = from.outgoing.unwrap_or(from.position);
                    let b = to.incoming.unwrap_or(to.position);
                    put(&mut out, 'C', &[a, b, to.position]);
                } else if index + 1 < anchors.len() {
                    put(&mut out, 'L', &[to.position]);
                }
            }
            if contour.closed {
                out.push('Z');
            }
        }
        f.write_str(&out)
    }
}

type P = [f64; 2];

fn point([x, y]: P) -> Point {
    Point {
        x: x as f32,
        y: y as f32,
    }
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    out: Vec<Contour>,
    /// Whether the last contour still takes segments.
    open: bool,
    start: P,
    now: P,
    /// The last handle, which the short forms of curves mirror, and whether it was a quadratic one.
    handle: Option<(P, bool)>,
    anchors: usize,
}

impl<'a> Reader<'a> {
    fn read(text: &'a str) -> Result<PathData, String> {
        let mut reader = Self {
            text: text.as_bytes(),
            at: 0,
            out: Vec::new(),
            open: false,
            start: [0.; 2],
            now: [0.; 2],
            handle: None,
            anchors: 0,
        };
        reader.all()?;
        reader.out.retain(|contour| contour.anchors.len() > 1);
        Ok(PathData {
            contours: reader.out,
        })
    }

    fn skip(&mut self) {
        while self
            .text
            .get(self.at)
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b',')
        {
            self.at += 1;
        }
    }

    fn digits(&mut self) -> bool {
        let from = self.at;
        while self.text.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        self.at > from
    }

    fn number(&mut self) -> Result<f64, String> {
        self.skip();
        let from = self.at;
        if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let mut any = self.digits();
        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            any |= self.digits();
        }
        let whole = self.at;
        if any && matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !self.digits() {
                self.at = whole;
            }
        }
        let text = std::str::from_utf8(&self.text[from..self.at]).unwrap_or_default();
        match text.parse::<f64>() {
            Ok(number) if any && number.abs() <= FURTHEST => Ok(number),
            Ok(_) if any => Err("the path has a coordinate that is out of range".into()),
            _ => Err(format!("the path needs a number at character {}", from + 1)),
        }
    }

    /// The flags of an arc can stand right next to each other.
    fn flag(&mut self) -> Result<bool, String> {
        self.skip();
        let flag = self.text.get(self.at).copied();
        self.at += 1;
        match flag {
            Some(b'0') => Ok(false),
            Some(b'1') => Ok(true),
            _ => Err(format!("the path needs 0 or 1 at character {}", self.at)),
        }
    }

    fn place(&mut self, relative: bool) -> Result<P, String> {
        let base = if relative { self.now } else { [0.; 2] };
        Ok([self.number()? + base[0], self.number()? + base[1]])
    }

    fn all(&mut self) -> Result<(), String> {
        let mut last = None;
        loop {
            self.skip();
            let Some(byte) = self.text.get(self.at).copied() else {
                return Ok(());
            };
            let command = if byte.is_ascii_alphabetic() {
                self.at += 1;
                byte
            } else {
                // Numbers without a letter repeat the command, and a move goes on as lines.
                match last {
                    Some(b'M') => b'L',
                    Some(b'm') => b'l',
                    Some(b'Z' | b'z') | None => {
                        return Err(format!("the path needs a command at {}", self.at + 1));
                    }
                    Some(command) => command,
                }
            };
            if last.is_none() && !matches!(command, b'M' | b'm') {
                return Err("the path has to start with M".into());
            }
            self.command(command)?;
            last = Some(command);
            if self.anchors > MOST_ANCHORS {
                return Err(format!("a path can have up to {MOST_ANCHORS} anchors"));
            }
        }
    }

    fn command(&mut self, command: u8) -> Result<(), String> {
        let relative = command.is_ascii_lowercase();
        let handle = self.handle.take();
        let mirrored = |now: P, quadratic: bool| match handle {
            Some((at, kind)) if kind == quadratic => [now[0] * 2. - at[0], now[1] * 2. - at[1]],
            _ => now,
        };
        match command.to_ascii_uppercase() {
            b'M' => {
                self.now = self.place(relative)?;
                self.start = self.now;
                self.open = false;
            }
            b'Z' => self.close(),
            b'L' => {
                let to = self.place(relative)?;
                self.line(to);
            }
            b'H' => {
                let base = if relative { self.now[0] } else { 0. };
                let to = [self.number()? + base, self.now[1]];
                self.line(to);
            }
            b'V' => {
                let base = if relative { self.now[1] } else { 0. };
                let to = [self.now[0], self.number()? + base];
                self.line(to);
            }
            b'C' => {
                let (a, b) = (self.place(relative)?, self.place(relative)?);
                let to = self.place(relative)?;
                self.curve(a, b, to);
                self.handle = Some((b, false));
            }
            b'S' => {
                let a = mirrored(self.now, false);
                let (b, to) = (self.place(relative)?, self.place(relative)?);
                self.curve(a, b, to);
                self.handle = Some((b, false));
            }
            b'Q' => {
                let (by, to) = (self.place(relative)?, self.place(relative)?);
                self.quadratic(by, to);
            }
            b'T' => {
                let by = mirrored(self.now, true);
                let to = self.place(relative)?;
                self.quadratic(by, to);
            }
            b'A' => {
                let radii = [self.number()?.abs(), self.number()?.abs()];
                let turn = self.number()?.to_radians();
                let (large, sweep) = (self.flag()?, self.flag()?);
                let to = self.place(relative)?;
                self.arc(radii, turn, large, sweep, to);
            }
            _ => {
                return Err(format!(
                    "the path has an unknown command {}",
                    char::from(command)
                ));
            }
        }
        Ok(())
    }

    /// The anchors that a segment from here goes on.
    fn contour(&mut self) -> &mut Vec<Anchor> {
        if !self.open {
            self.open = true;
            self.anchors += 1;
            self.out.push(Contour {
                anchors: vec![Anchor {
                    position: point(self.now),
                    ..Anchor::default()
                }],
                closed: false,
            });
        }
        &mut self.out.last_mut().expect("just added").anchors
    }

    fn add(&mut self, handles: Option<[P; 2]>, to: P) {
        let anchors = self.contour();
        if let (Some([a, _]), Some(last)) = (handles, anchors.last_mut()) {
            last.outgoing = Some(point(a));
        }
        anchors.push(Anchor {
            position: point(to),
            incoming: handles.map(|[_, b]| point(b)),
            ..Anchor::default()
        });
        self.anchors += 1;
        self.now = to;
    }

    fn line(&mut self, to: P) {
        self.add(None, to);
    }

    fn curve(&mut self, a: P, b: P, to: P) {
        self.add(Some([a, b]), to);
    }

    fn quadratic(&mut self, by: P, to: P) {
        let toward = |from: P| [0, 1].map(|axis| from[axis] + (by[axis] - from[axis]) * 2. / 3.);
        self.curve(toward(self.now), toward(to), to);
        self.handle = Some((by, true));
    }

    fn close(&mut self) {
        if self.open
            && let Some(contour) = self.out.last_mut()
        {
            contour.closed = true;
            // A last anchor on top of the first is the same place.
            if let [first, .., last] = &mut contour.anchors[..]
                && first.position == last.position
            {
                first.incoming = last.incoming;
                contour.anchors.pop();
            }
        }
        self.open = false;
        self.now = self.start;
    }

    /// An arc as curves of a quarter turn at most, from the notes of the SVG standard.
    fn arc(&mut self, [mut rx, mut ry]: P, turn: f64, large: bool, sweep: bool, to: P) {
        let from = self.now;
        if from == to {
            return;
        }
        if rx < 1e-9 || ry < 1e-9 {
            return self.line(to);
        }
        let (sin, cos) = turn.sin_cos();
        let half = [(from[0] - to[0]) / 2., (from[1] - to[1]) / 2.];
        let x = cos * half[0] + sin * half[1];
        let y = cos * half[1] - sin * half[0];
        let over = (x / rx).powi(2) + (y / ry).powi(2);
        if over > 1. {
            // Too small to reach both ends, so it grows until it does.
            (rx, ry) = (rx * over.sqrt(), ry * over.sqrt());
        }
        let below = (rx * y).powi(2) + (ry * x).powi(2);
        let far = (((rx * ry).powi(2) - below).max(0.) / below).sqrt();
        let far = if large == sweep { -far } else { far };
        let (cx, cy) = (far * rx * y / ry, -far * ry * x / rx);
        let middle = [
            cos * cx - sin * cy + (from[0] + to[0]) / 2.,
            sin * cx + cos * cy + (from[1] + to[1]) / 2.,
        ];
        let begin = ((y - cy) / ry).atan2((x - cx) / rx);
        let end = ((-y - cy) / ry).atan2((-x - cx) / rx);
        let whole = std::f64::consts::TAU;
        let mut angle = (end - begin).rem_euclid(whole);
        if !sweep {
            angle -= whole;
        }
        let parts = (angle.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
            .ceil()
            .max(1.);
        let step = angle / parts;
        let reach = 4. / 3. * (step / 4.).tan();
        let place = |angle: f64, along: f64| {
            let (s, c) = angle.sin_cos();
            let (x, y) = (rx * (c - s * along), ry * (s + c * along));
            [cos * x - sin * y + middle[0], sin * x + cos * y + middle[1]]
        };
        for part in 0..parts as u32 {
            let first = begin + step * f64::from(part);
            let last = first + step;
            let end = if part + 1 == parts as u32 {
                to
            } else {
                place(last, 0.)
            };
            self.curve(place(first, reach), place(last, -reach), end);
        }
    }
}
