//! Works out the rows, columns and grids of imported layers.
//!
//! The page's styles say what kind of layout a box has. Where its layers are decides whether Ink
//! can repeat it, and Ink's own layout has the last word: a frame it would lay out differently
//! keeps the positions the page gave its layers.

use std::collections::{HashMap, HashSet};

use ink_model::{Align, Direction, Document, Kind, Layout, Node, Sizing};
use serde::Deserialize;

use super::build::{Layer, TextKind, shorten};

/// How far two edges may be apart and still count as the same.
const NEAR: f64 = 1.;
/// How far Ink's layout may put a layer from where the page has it.
const CLOSE: f64 = 1.5;
/// Groups inside groups that uneven spacing may lead to.
const DEEPEST: usize = 4;
const ROUNDS: usize = 48;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Display {
    #[default]
    Block,
    Flex,
    Grid,
}

/// How a width or height is written in the page's styles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Authored {
    #[default]
    Unknown,
    Auto,
    /// All of the space around it.
    Fill,
    /// As large as what is in it.
    Content,
    Px,
    Other,
}

/// What the page's styles say about how a box lays out what is in it. Lengths are in page pixels.
#[derive(Clone, Debug, Default)]
pub struct Container {
    pub display: Display,
    /// A flex box whose layers go down.
    pub column: bool,
    pub wraps: bool,
    pub justify: Align,
    /// Where layers go across. `None` stretches them.
    pub align: Option<Align>,
    /// Between columns, and between rows.
    pub gaps: [f64; 2],
    /// Padding and border together: top, right, bottom, left.
    pub padding: [f64; 4],
    /// Widths of the columns of a grid.
    pub tracks: Vec<f64>,
    /// Whether each column takes a share of the width, has a set width, or neither.
    pub shares: Vec<Option<bool>>,
    /// The narrowest column of a grid that takes as many columns as fit.
    pub min_column: Option<f64>,
    /// The page's variables behind the gaps and the padding.
    pub gap_names: [Option<String>; 2],
    pub padding_names: [Option<String>; 4],
}

/// What the page's styles say about how a box sits among its siblings.
#[derive(Clone, Debug)]
pub struct Item {
    /// Placed by position, outside the flow of its siblings.
    pub floats: bool,
    /// The axis along which it takes the space its siblings leave.
    pub grows: Option<usize>,
    /// The size it starts from before it grows.
    pub basis: Option<f64>,
    pub size: [Authored; 2],
    pub min: [Option<f64>; 2],
    pub max: [Option<f64>; 2],
    /// Columns and rows it covers in a grid.
    pub spans: [u16; 2],
}

impl Default for Item {
    fn default() -> Self {
        Self {
            floats: false,
            grows: None,
            basis: None,
            size: [Authored::Unknown; 2],
            min: [None; 2],
            max: [None; 2],
            spans: [1; 2],
        }
    }
}

/// The box of a layer on the page.
#[derive(Clone, Copy)]
struct Span {
    start: [f64; 2],
    end: [f64; 2],
}

impl Span {
    fn size(self, axis: usize) -> f64 {
        self.end[axis] - self.start[axis]
    }
}

fn span(layer: &Layer) -> Span {
    let half = [
        f64::from(layer.node.width) / 2.,
        f64::from(layer.node.height) / 2.,
    ];
    let center = [layer.center.0, layer.center.1];
    Span {
        start: [center[0] - half[0], center[1] - half[1]],
        end: [center[0] + half[0], center[1] + half[1]],
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= NEAR
}

/// Start and end of the padding along an axis.
fn sides(padding: [f64; 4], axis: usize) -> [f64; 2] {
    match axis {
        0 => [padding[3], padding[1]],
        _ => [padding[0], padding[2]],
    }
}

fn mode(layer: &Layer, axis: usize) -> Sizing {
    match axis {
        0 => layer.node.width_mode,
        _ => layer.node.height_mode,
    }
}

/// Whether a layer holds others that a layout could place.
pub fn holds(layer: &Layer) -> bool {
    !layer.children.is_empty() && !layer.drawing && layer.text.is_none()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seat {
    Spans,
    Start,
    Center,
    End,
    Other,
}

impl Seat {
    fn of(layer: Span, axis: usize, from: f64, to: f64) -> Self {
        let (starts, ends) = (near(layer.start[axis], from), near(layer.end[axis], to));
        let middle = near(layer.start[axis] + layer.end[axis], from + to);
        match (starts, ends) {
            (true, true) => Self::Spans,
            (true, _) => Self::Start,
            (_, true) => Self::End,
            _ if middle => Self::Center,
            _ => Self::Other,
        }
    }

    fn suits(self, align: Align) -> bool {
        match self {
            Self::Spans => true,
            Self::Start => align == Align::Start,
            Self::Center => align == Align::Center,
            Self::End => align == Align::End,
            Self::Other => false,
        }
    }
}

/// The alignment most of these fit, with the page's own choice first.
fn choose(seats: &[Seat], said: Option<Align>) -> Align {
    let count = |align: Align| seats.iter().filter(|seat| seat.suits(align)).count();
    let mut options = vec![Align::Start, Align::Center, Align::End];
    if let Some(said) = said.filter(|said| options.contains(said)) {
        options.retain(|option| *option != said);
        options.insert(0, said);
    }
    let mut best = options[0];
    for option in options {
        if count(option) > count(best) {
            best = option;
        }
    }
    best
}

struct Arranger<'a> {
    layers: &'a mut Vec<Layer>,
    /// Frames that may still be added to hold uneven spacing.
    spare: usize,
}

/// Gives every frame under `root` a row, a column or a grid where its layers form one.
pub fn arrange(layers: &mut Vec<Layer>, root: usize) {
    let spare = layers.len() / 2 + 8;
    let mut arranger = Arranger { layers, spare };
    arranger.fix(root, 0);
    if holds(&arranger.layers[root]) {
        arranger.fit(root, 1);
    }
    arranger.solve(root);
}

impl Arranger<'_> {
    fn span(&self, index: usize) -> Span {
        span(&self.layers[index])
    }

    fn set(&mut self, index: usize, axis: usize, mode: Sizing, soft: bool) {
        let layer = &mut self.layers[index];
        match axis {
            0 => layer.node.width_mode = mode,
            _ => layer.node.height_mode = mode,
        }
        layer.soft[axis] = soft;
    }

    fn fix(&mut self, index: usize, axis: usize) {
        self.set(index, axis, Sizing::Fixed, false);
    }

    /// As large as its content, unless its own layout finds otherwise.
    fn fit(&mut self, index: usize, axis: usize) {
        self.set(index, axis, Sizing::Fit, true);
    }

    /// Whether the size along an axis comes from outside the layer.
    fn firm(&self, index: usize, axis: usize) -> bool {
        mode(&self.layers[index], axis) != Sizing::Fit
    }

    fn authored(&self, index: usize, axis: usize) -> Authored {
        let item = self.layers[index].item.as_ref();
        item.map_or(Authored::Unknown, |item| item.size[axis])
    }

    /// The smallest or largest size the page gives a layer, when it has just that size.
    fn bound(&self, index: usize, axis: usize, largest: bool) -> Option<f64> {
        let item = self.layers[index].item.as_ref()?;
        let limit = if largest { item.max[axis] } else { item.min[axis] }?;
        near(limit, self.span(index).size(axis)).then_some(limit)
    }

    fn limit(&mut self, index: usize, axis: usize, largest: bool, value: f64) {
        let flow = &mut self.layers[index].node.flow;
        let slot = match (axis, largest) {
            (0, false) => &mut flow.min_width,
            (0, true) => &mut flow.max_width,
            (_, false) => &mut flow.min_height,
            (_, true) => &mut flow.max_height,
        };
        *slot = Some(value as f32);
    }

    /// A layer that keeps the place the page gave it.
    fn loosen(&mut self, index: usize) {
        if holds(&self.layers[index]) {
            self.fix(index, 0);
            self.fit(index, 1);
            return;
        }
        for axis in 0..2 {
            if mode(&self.layers[index], axis) == Sizing::Fill {
                self.fix(index, axis);
            }
        }
    }

    fn solve(&mut self, index: usize) {
        if !holds(&self.layers[index]) {
            return;
        }
        if let Err(reason) = self.plan(index) {
            self.free(index, reason);
        }
        for child in self.layers[index].children.clone() {
            self.solve(child);
        }
    }

    /// Leaves the layers of a frame where the page has them.
    fn free(&mut self, index: usize, reason: String) {
        let layer = &mut self.layers[index];
        layer.node.layout = Layout::default();
        layer.fixed = Some(reason);
        for axis in 0..2 {
            if mode(&self.layers[index], axis) == Sizing::Fit {
                self.fix(index, axis);
            }
        }
        for child in self.layers[index].children.clone() {
            self.layers[child].node.flow.absolute = false;
            self.loosen(child);
        }
    }

    fn name(&self, index: usize) -> String {
        let name = &self.layers[index].node.name;
        if name.is_empty() {
            "a layer".into()
        } else {
            format!("\"{}\"", shorten(name))
        }
    }

    fn plan(&mut self, index: usize) -> Result<(), String> {
        if let Some(reason) = self.layers[index].fixed.clone() {
            return Err(reason);
        }
        if self.layers[index].angle != 0. {
            return Err("it is rotated".into());
        }
        let children = self.layers[index].children.clone();
        let floats = |layer: &Layer| layer.item.as_ref().is_some_and(|item| item.floats);
        let (afloat, flow): (Vec<usize>, Vec<usize>) = children
            .iter()
            .partition(|child| floats(&self.layers[**child]));
        if flow.is_empty() {
            return Err("its layers are placed by position on the page".into());
        }
        let frame = self.span(index);
        for child in &flow {
            let layer = &self.layers[*child];
            if layer.angle != 0. {
                return Err(format!("{} is rotated", self.name(*child)));
            }
            if layer.text == Some(TextKind::Piece) {
                return Err("its text has pieces that Ink cannot join".into());
            }
            let at = span(layer);
            if (0..2).any(|axis| {
                at.start[axis] < frame.start[axis] - NEAR || at.end[axis] > frame.end[axis] + NEAR
            }) {
                return Err(format!("{} reaches outside it", self.name(*child)));
            }
        }
        for (place, first) in flow.iter().enumerate() {
            let a = self.span(*first);
            for second in &flow[place + 1..] {
                let b = self.span(*second);
                if (0..2).all(|axis| a.start[axis] < b.end[axis] - NEAR && b.start[axis] < a.end[axis] - NEAR)
                {
                    return Err(format!(
                        "{} and {} overlap",
                        self.name(*first),
                        self.name(*second)
                    ));
                }
            }
        }

        let facts = self.layers[index].container.clone();
        let made = if let Some(facts) = facts.as_ref().filter(|facts| facts.display == Display::Grid)
            && self.grid(index, &flow, facts)
        {
            self.layers[index].children.clone()
        } else {
            let down = facts.as_ref().is_none_or(|facts| match facts.display {
                Display::Flex => facts.column,
                Display::Block | Display::Grid => true,
            });
            // One box as wide as the page lets it be stays in the middle when its frame grows.
            let centered = flow.len() == 1
                && self.bound(flow[0], 0, true).is_some()
                && self.firm(index, 0);
            let first = usize::from(down && !centered);
            if self.stacked(&flow, first) {
                self.line(index, flow.clone(), first, 0)?
            } else if self.stacked(&flow, 1 - first) {
                self.line(index, flow.clone(), 1 - first, 0)?
            } else if let Some(bands) = self.bands(&flow) {
                self.lines(index, bands)?
            } else {
                return Err("its layers form neither rows nor columns".into());
            }
        };

        for child in &afloat {
            self.layers[*child].node.flow.absolute = true;
            self.loosen(*child);
        }
        // Layers that do not overlap can change places without changing what is in front.
        let mut placed = made.into_iter();
        let mut order = Vec::new();
        for child in children {
            if afloat.contains(&child) {
                order.push(child);
            } else {
                order.extend(placed.next());
            }
        }
        order.extend(placed);
        self.layers[index].children = order;
        self.layers[index].fixed = None;
        Ok(())
    }

    /// Whether layers follow each other along an axis without overlapping.
    fn stacked(&self, flow: &[usize], axis: usize) -> bool {
        let mut spans: Vec<_> = flow.iter().map(|index| self.span(*index)).collect();
        spans.sort_by(|a, b| a.start[axis].total_cmp(&b.start[axis]));
        spans
            .windows(2)
            .all(|pair| pair[1].start[axis] >= pair[0].end[axis] - NEAR)
    }

    /// The layers as lines from top to bottom, each from left to right.
    fn bands(&self, flow: &[usize]) -> Option<Vec<Vec<usize>>> {
        let mut sorted = flow.to_vec();
        sorted.sort_by(|a, b| self.span(*a).start[1].total_cmp(&self.span(*b).start[1]));
        let mut bands: Vec<Vec<usize>> = Vec::new();
        let mut bottom = f64::NEG_INFINITY;
        for index in sorted {
            let at = self.span(index);
            match bands.last_mut() {
                Some(band) if at.start[1] < bottom - NEAR => band.push(index),
                _ => bands.push(vec![index]),
            }
            bottom = bottom.max(at.end[1]);
        }
        for band in &mut bands {
            if !self.stacked(band, 0) {
                return None;
            }
            band.sort_by(|a, b| self.span(*a).start[0].total_cmp(&self.span(*b).start[0]));
        }
        Some(bands)
    }

    /// A new frame around some layers of another.
    fn group(&mut self, members: Vec<usize>, start: [f64; 2], end: [f64; 2]) -> Option<usize> {
        self.spare = self.spare.checked_sub(1)?;
        self.layers.push(Layer {
            node: Node {
                name: "Group".into(),
                kind: Kind::Frame,
                width: (end[0] - start[0]) as f32,
                height: (end[1] - start[1]) as f32,
                ..Node::default()
            },
            center: ((start[0] + end[0]) / 2., (start[1] + end[1]) / 2.),
            children: members,
            container: Some(Container::default()),
            made: true,
            ..Layer::default()
        });
        Some(self.layers.len() - 1)
    }

    /// Room between the content of a box and the end of its padding. A box that a row made taller
    /// than its content has more of it than its neighbors.
    fn slack(&self, index: usize) -> f64 {
        let layer = &self.layers[index];
        let Some(facts) = layer.container.as_ref().filter(|_| holds(layer)) else {
            return 0.;
        };
        let lowest = layer
            .children
            .iter()
            .filter(|child| !self.layers[**child].item.as_ref().is_some_and(|item| item.floats))
            .map(|child| self.span(*child).end[1])
            .fold(f64::NEG_INFINITY, f64::max);
        if lowest.is_finite() {
            (span(layer).end[1] - facts.padding[2] - lowest).max(0.)
        } else {
            0.
        }
    }

    /// Which of the layers in one line were made as tall as the line.
    fn stretched(&self, line: &[usize], from: f64, to: f64) -> HashSet<usize> {
        let full: Vec<_> = line
            .iter()
            .filter(|index| Seat::of(self.span(**index), 1, from, to) == Seat::Spans)
            .collect();
        let least = full
            .iter()
            .map(|index| self.slack(**index))
            .fold(f64::INFINITY, f64::min);
        full.into_iter()
            .filter(|index| {
                holds(&self.layers[**index])
                    && !matches!(self.authored(**index, 1), Authored::Px | Authored::Other)
                    && self.slack(**index) - least > 2. * NEAR
            })
            .copied()
            .collect()
    }

    /// The size a layer has along an axis when nothing stretches it.
    fn own(&mut self, index: usize, axis: usize, main: bool, spans: bool) {
        let layer = &self.layers[index];
        let authored = self.authored(index, axis);
        match layer.text {
            Some(TextKind::Hug) => self.set(index, axis, Sizing::Fit, false),
            Some(TextKind::Block) if axis == 1 => self.set(index, axis, Sizing::Fit, false),
            Some(_) => self.fix(index, axis),
            None if !holds(layer) => self.fix(index, axis),
            None => {
                let fits = match (axis, authored) {
                    (1, Authored::Px | Authored::Other | Authored::Fill) => false,
                    (1, _) => true,
                    (_, Authored::Content) => true,
                    (_, Authored::Auto) => main || !spans,
                    _ => false,
                };
                if fits {
                    self.fit(index, axis);
                } else {
                    self.fix(index, axis);
                }
            }
        }
    }

    /// Whether a layer that reaches both edges across a line takes that width because of the line.
    fn fills_across(&self, index: usize) -> bool {
        let layer = &self.layers[index];
        let authored = self.authored(index, 0);
        match layer.text {
            Some(TextKind::Block) => !matches!(authored, Authored::Px | Authored::Other),
            Some(_) => false,
            None if holds(layer) => {
                matches!(authored, Authored::Auto | Authored::Fill | Authored::Unknown)
            }
            None => matches!(authored, Authored::Auto | Authored::Fill),
        }
    }

    /// Lays out one row or column. Returns its layers in their new order.
    fn line(
        &mut self,
        index: usize,
        mut flow: Vec<usize>,
        main: usize,
        depth: usize,
    ) -> Result<Vec<usize>, String> {
        let cross = 1 - main;
        let frame = self.span(index);
        let facts = self.layers[index].container.clone();
        flow.sort_by(|a, b| self.span(*a).start[main].total_cmp(&self.span(*b).start[main]));

        // Across: the room the layers have, and where each sits in it.
        let spans: Vec<_> = flow.iter().map(|child| self.span(*child)).collect();
        let lowest = spans.iter().map(|at| at.start[cross]).fold(f64::INFINITY, f64::min);
        let highest = spans.iter().map(|at| at.end[cross]).fold(f64::NEG_INFINITY, f64::max);
        let (mut from, mut to, mut measured) = (lowest, highest, true);
        if let Some(facts) = &facts {
            let [before, after] = sides(facts.padding, cross);
            let (inner, outer) = (frame.start[cross] + before, frame.end[cross] - after);
            if lowest >= inner - NEAR && highest <= outer + NEAR {
                (from, to, measured) = (inner, outer, false);
            }
        }
        // Margins leave the same room on both sides as centering does. A box of no set width
        // fills what its margins leave.
        let inset = !measured && (lowest - from > NEAR || to - highest > NEAR);
        let reaches = |at: &Span| near(at.start[cross], lowest) && near(at.end[cross], highest);
        let pushed = cross == 0
            && inset
            && flow.iter().zip(&spans).all(|(child, at)| {
                let free = self.fills_across(*child) && self.bound(*child, 0, true).is_none();
                !reaches(at) || free
            })
            && spans.iter().any(reaches);
        if pushed {
            (from, to, measured) = (lowest, highest, true);
        }
        let mut seats: Vec<_> = spans
            .iter()
            .map(|at| Seat::of(*at, cross, from, to))
            .collect();
        let stretched = if cross == 1 {
            self.stretched(&flow, from, to)
        } else {
            HashSet::new()
        };
        let mut filling = vec![false; flow.len()];
        for (place, child) in flow.iter().enumerate() {
            filling[place] = seats[place] == Seat::Spans
                && match cross {
                    0 => self.firm(index, 0) && self.fills_across(*child),
                    _ => stretched.contains(child),
                };
        }
        let others: Vec<_> = (0..flow.len())
            .filter(|place| !filling[*place])
            .map(|place| seats[place])
            .collect();
        let flex = facts
            .as_ref()
            .filter(|facts| facts.display == Display::Flex && usize::from(facts.column) == main);
        let align = choose(&others, flex.and_then(|facts| facts.align));

        // Along: which layers take what is left.
        let single = flow.len() == 1;
        let held = self.bound(index, main, false);
        let definite = self.firm(index, main) || held.is_some();
        let mut growing = vec![false; flow.len()];
        let mut capped = vec![None; flow.len()];
        // The columns of a grid that Ink has no grid for still say which layers share the width.
        let tracks = facts
            .as_ref()
            .filter(|facts| facts.display == Display::Grid && main == 0)
            .map(|facts| facts.shares.clone())
            .filter(|shares| shares.len() == flow.len());
        let track = |place: usize| tracks.as_ref().and_then(|shares| shares[place]);
        for (place, child) in flow.iter().enumerate() {
            let item = self.layers[*child].item.clone().unwrap_or_default();
            let open = !matches!(item.size[main], Authored::Px | Authored::Other);
            let shares = item.grows == Some(main) || track(place) == Some(true);
            growing[place] = definite && shares && open;
            if main == 0 && definite && single && open && self.fills_across(*child) {
                capped[place] = self.bound(*child, 0, true);
            }
        }
        // Ink shares what is left evenly, so layers that grew to different sizes keep theirs.
        let grown: Vec<_> = (0..flow.len())
            .filter(|place| growing[*place])
            .map(|place| spans[place].size(main))
            .collect();
        let wraps = main == 0 && facts.as_ref().is_some_and(|facts| facts.wraps);
        if grown.windows(2).any(|pair| !near(pair[0], pair[1])) {
            growing.fill(false);
        }

        // Layers that sit apart from the rest across the line get a frame of their own.
        for place in 0..flow.len() {
            // A box that stops growing at some width stays in the middle of a frame of its own,
            // which can get narrower than that width.
            let stops = cross == 0
                && seats[place] == Seat::Center
                && self.firm(index, 0)
                && self.fills_across(flow[place])
                && self.bound(flow[place], 0, true).is_some();
            if filling[place] || seats[place].suits(align) && !stops {
                continue;
            }
            if growing[place] {
                return Err(format!("{} sits apart from the layers beside it", self.name(flow[place])));
            }
            let at = spans[place];
            let (mut start, mut end) = (at.start, at.end);
            (start[cross], end[cross]) = (from, to);
            let Some(wrapper) = self.group(vec![flow[place]], start, end) else {
                return Err(format!("{} sits apart from the layers beside it", self.name(flow[place])));
            };
            flow[place] = wrapper;
            seats[place] = Seat::Spans;
            filling[place] = cross == 0 && self.firm(index, 0);
        }
        let spans: Vec<_> = flow.iter().map(|child| self.span(*child)).collect();

        // Uneven spaces: the layers that are closest go into a group of their own.
        let gaps: Vec<_> = spans
            .windows(2)
            .map(|pair| (pair[1].start[main] - pair[0].end[main]).max(0.))
            .collect();
        let least = gaps.iter().copied().fold(f64::INFINITY, f64::min);
        let most = gaps.iter().copied().fold(0., f64::max);
        if !gaps.is_empty() && most - least > NEAR {
            if depth >= DEEPEST {
                return Err("the spaces between its layers are too uneven".into());
            }
            let mut runs: Vec<Vec<usize>> = vec![vec![0]];
            for (place, gap) in gaps.iter().enumerate() {
                match runs.last_mut() {
                    Some(run) if *gap <= least + NEAR => run.push(place + 1),
                    _ => runs.push(vec![place + 1]),
                }
            }
            let mut next = Vec::new();
            for run in runs {
                if let [only] = run[..] {
                    next.push(flow[only]);
                    continue;
                }
                let mut start = [f64::INFINITY; 2];
                let mut end = [f64::NEG_INFINITY; 2];
                for place in &run {
                    for axis in 0..2 {
                        start[axis] = start[axis].min(spans[*place].start[axis]);
                        end[axis] = end[axis].max(spans[*place].end[axis]);
                    }
                }
                let members = run.iter().map(|place| flow[*place]).collect();
                let group = self
                    .group(members, start, end)
                    .ok_or("the spaces between its layers are too uneven")?;
                next.push(group);
            }
            return self.line(index, next, main, depth + 1);
        }

        // Along: padding, the space between, and where the layers gather.
        let count = flow.len();
        let lead = (spans[0].start[main] - frame.start[main]).max(0.);
        let trail = (frame.end[main] - spans[count - 1].end[main]).max(0.);
        let mean = if gaps.is_empty() {
            0.
        } else {
            gaps.iter().sum::<f64>() / gaps.len() as f64
        };
        let flexes = facts
            .as_ref()
            .is_some_and(|facts| facts.display != Display::Block);
        let set_gap = facts
            .as_ref()
            .filter(|_| flexes)
            .map(|facts| facts.gaps[main]);
        let mut gap = match set_gap {
            Some(set) if count > 1 && near(set, mean) => set,
            _ => (mean * 100.).round() / 100.,
        };
        let known = facts
            .as_ref()
            .map(|facts| sides(facts.padding, main))
            .filter(|[before, after]| lead >= before - NEAR && trail >= after - NEAR);
        let takes_rest = (0..count).any(|place| growing[place]);
        let along = flex.map(|facts| facts.justify);
        let blocks = facts
            .as_ref()
            .is_some_and(|facts| facts.display == Display::Block);
        let middles = along == Some(Align::Center)
            || blocks && main == 0
            || capped.iter().any(Option::is_some);
        let ends = along == Some(Align::End) || blocks && main == 0;
        let mut justify = Align::Start;
        let mut padding = [lead, trail];
        if let Some([before, after]) = known.filter(|_| !takes_rest) {
            let (first, last) = (lead - before, trail - after);
            let set = set_gap.unwrap_or(0.);
            if along == Some(Align::SpaceBetween) && count > 1 && near(first, 0.) && near(last, 0.) {
                (justify, padding, gap) = (Align::SpaceBetween, [before, after], set.min(gap));
            } else if along == Some(Align::SpaceAround)
                && first > NEAR
                && near(first, last)
                && (count == 1 || (mean - set - 2. * first).abs() <= 2. * NEAR)
            {
                (justify, padding, gap) = (Align::SpaceAround, [before, after], set);
            } else if middles && first > NEAR && (first - last).abs() <= 1.5 * NEAR {
                (justify, padding) = (Align::Center, [before, after]);
            } else if ends && first > NEAR && near(last, 0.) {
                (justify, padding) = (Align::End, [before, after]);
            } else if definite && last > NEAR {
                padding = [lead, after];
            }
        }

        // The frame itself.
        let hugs = justify == Align::Start && padding[1] == trail && !takes_rest;
        // Text sits a fraction of a pixel inside its line, which is not padding.
        if let Some(set) = known {
            for side in 0..2 {
                if near(padding[side], set[side]) {
                    padding[side] = set[side];
                }
            }
        }
        if gap < 0.5 && set_gap.is_none() {
            gap = 0.;
        }
        if mode(&self.layers[index], main) == Sizing::Fit && !hugs {
            match held {
                Some(least) => {
                    self.limit(index, main, false, least);
                    self.set(index, main, Sizing::Fit, false);
                }
                None => self.fix(index, main),
            }
        }
        let driven = (0..count).any(|place| !filling[place] && seats[place] == Seat::Spans);
        if mode(&self.layers[index], cross) == Sizing::Fit && !measured && !driven {
            match self.bound(index, cross, false) {
                Some(least) => {
                    self.limit(index, cross, false, least);
                    self.set(index, cross, Sizing::Fit, false);
                }
                None => self.fix(index, cross),
            }
        }
        if wraps && mode(&self.layers[index], 0) == Sizing::Fit {
            self.fix(index, 0);
        }

        // The layers.
        for (place, child) in flow.iter().enumerate() {
            let item = self.layers[*child].item.clone().unwrap_or_default();
            if growing[place] {
                self.set(*child, main, Sizing::Fill, false);
                let least = [item.basis, item.min[main]].into_iter().flatten().fold(0., f64::max);
                if least > 0. && least <= spans[place].size(main) + NEAR {
                    self.limit(*child, main, false, least);
                }
            } else if let Some(most) = capped[place] {
                self.set(*child, main, Sizing::Fill, false);
                self.limit(*child, main, true, most);
            } else if track(place) == Some(false) {
                self.fix(*child, main);
            } else {
                self.own(*child, main, true, false);
            }
            if filling[place] {
                self.set(*child, cross, Sizing::Fill, false);
            } else {
                self.own(*child, cross, false, seats[place] == Seat::Spans);
            }
        }

        let before = (from - frame.start[cross]).max(0.);
        let after = (frame.end[cross] - to).max(0.);
        let mut sides = match main {
            0 => [before, padding[1], after, padding[0]],
            _ => [padding[0], after, padding[1], before],
        };
        let mut names = Vec::new();
        if let Some(facts) = &facts {
            if count > 1 && set_gap == Some(gap) {
                let name = facts.gap_names[main].clone();
                names.extend(name.map(|name| ("layout.gap".to_owned(), name)));
            }
            for (side, name) in facts.padding_names.iter().enumerate() {
                if let Some(name) = name.clone()
                    && (sides[side] - facts.padding[side]).abs() < 0.01
                {
                    sides[side] = facts.padding[side];
                    names.push((format!("layout.padding.{side}"), name));
                }
            }
        }
        let line_gap = facts
            .as_ref()
            .filter(|_| wraps)
            .map(|facts| facts.gaps[1])
            .filter(|rows| !near(*rows, gap));
        let layer = &mut self.layers[index];
        layer.node.layout = Layout {
            direction: if main == 0 { Direction::Row } else { Direction::Column },
            gap: gap as f32,
            padding: sides.map(|side| side as f32),
            justify,
            align,
            wrap: wraps,
            line_gap: line_gap.map(|gap| gap as f32),
            ..Layout::default()
        };
        layer.bound.extend(names);
        Ok(flow)
    }

    /// Lays out several lines of layers, as a row that wraps or as rows in a column.
    fn lines(&mut self, index: usize, bands: Vec<Vec<usize>>) -> Result<Vec<usize>, String> {
        let frame = self.span(index);
        let facts = self.layers[index].container.clone();
        let all: Vec<usize> = bands.iter().flatten().copied().collect();
        let left = all.iter().map(|child| self.span(*child).start[0]).fold(f64::INFINITY, f64::min);
        let right = all.iter().map(|child| self.span(*child).end[0]).fold(f64::NEG_INFINITY, f64::max);
        let (mut from, mut to) = (left, right);
        if let Some(facts) = &facts {
            let (inner, outer) = (frame.start[0] + facts.padding[3], frame.end[0] - facts.padding[1]);
            if left >= inner - NEAR && right <= outer + NEAR {
                (from, to) = (inner, outer);
            }
        }
        let edges: Vec<[f64; 2]> = bands
            .iter()
            .map(|band| {
                let top = band.iter().map(|child| self.span(*child).start[1]).fold(f64::INFINITY, f64::min);
                let bottom = band.iter().map(|child| self.span(*child).end[1]).fold(f64::NEG_INFINITY, f64::max);
                [top, bottom]
            })
            .collect();
        if let Some(order) = self.wrapping(index, &bands, &edges, from, to) {
            return Ok(order);
        }

        // Rows of their own, in a column.
        let mut flow = Vec::new();
        for (band, [top, bottom]) in bands.into_iter().zip(edges) {
            if let [only] = band[..] {
                flow.push(only);
                continue;
            }
            let row = self
                .group(band, [from, top], [to, bottom])
                .ok_or("its layers form too many rows")?;
            flow.push(row);
        }
        self.line(index, flow, 1, 0)
    }

    /// A row that wraps, if Ink would break it into the same lines.
    fn wrapping(
        &mut self,
        index: usize,
        bands: &[Vec<usize>],
        edges: &[[f64; 2]],
        from: f64,
        to: f64,
    ) -> Option<Vec<usize>> {
        let frame = self.span(index);
        let facts = self.layers[index].container.clone();
        let room = to - from;
        let mut between = Vec::new();
        for band in bands {
            for pair in band.windows(2) {
                between.push((self.span(pair[1]).start[0] - self.span(pair[0]).end[0]).max(0.));
            }
        }
        let rows: Vec<_> = edges.windows(2).map(|pair| (pair[1][0] - pair[0][1]).max(0.)).collect();
        let even = |gaps: &[f64]| {
            let least = gaps.iter().copied().fold(f64::INFINITY, f64::min);
            gaps.is_empty() || gaps.iter().copied().fold(0., f64::max) - least <= NEAR
        };
        if !even(&between) || !even(&rows) {
            return None;
        }
        let mean = |gaps: &[f64]| match gaps.len() {
            0 => 0.,
            count => gaps.iter().sum::<f64>() / count as f64,
        };
        let flexes = facts.as_ref().filter(|facts| facts.display != Display::Block);
        let settle = |measured: f64, set: Option<f64>, any: bool| match set {
            Some(set) if !any || near(set, measured) => set,
            _ => (measured * 100.).round() / 100.,
        };
        let gap = settle(mean(&between), flexes.map(|facts| facts.gaps[0]), !between.is_empty());
        let line_gap = settle(mean(&rows), flexes.map(|facts| facts.gaps[1]), true);

        // Where each line starts decides how the lines gather.
        let ends: Vec<[f64; 2]> = bands
            .iter()
            .map(|band| {
                let first = self.span(band[0]).start[0] - from;
                let last = to - self.span(band[band.len() - 1]).end[0];
                [first, last]
            })
            .collect();
        let justify = if ends.iter().all(|[first, _]| near(*first, 0.)) {
            Align::Start
        } else if ends.iter().all(|[first, last]| (first - last).abs() <= 1.5 * NEAR) {
            Align::Center
        } else if ends.iter().all(|[_, last]| near(*last, 0.)) {
            Align::End
        } else {
            return None;
        };

        // A layer that grows needs a smallest width to move to the next line.
        let least = |layer: &Layer| {
            let item = layer.item.as_ref()?;
            let least = [item.basis, item.min[0]].into_iter().flatten().fold(0., f64::max);
            (item.grows == Some(0) && least > 0.).then_some(least)
        };
        let widths: Vec<Vec<(f64, bool)>> = bands
            .iter()
            .map(|band| {
                band.iter()
                    .map(|child| match least(&self.layers[*child]) {
                        Some(least) if least <= self.span(*child).size(0) + NEAR => (least, true),
                        _ => (self.span(*child).size(0), false),
                    })
                    .collect()
            })
            .collect();
        // Layers that share a line evenly only match the page when they are equally wide.
        for (band, widths) in bands.iter().zip(&widths) {
            let grown: Vec<_> = band
                .iter()
                .zip(widths)
                .filter(|(_, (_, grows))| *grows)
                .map(|(child, _)| self.span(*child).size(0))
                .collect();
            if grown.windows(2).any(|pair| !near(pair[0], pair[1])) {
                return None;
            }
        }
        let mut used = 0.;
        let mut broken = vec![0_usize];
        for (width, _) in widths.iter().flatten() {
            let needed = if *broken.last()? == 0 { *width } else { used + gap + width };
            if needed > room + 0.01 && *broken.last()? > 0 {
                broken.push(1);
                used = *width;
            } else {
                *broken.last_mut()? += 1;
                used = needed;
            }
        }
        if broken != bands.iter().map(Vec::len).collect::<Vec<_>>() {
            return None;
        }

        // Across each line.
        let mut seats = Vec::new();
        let mut filling = HashSet::new();
        for (band, [top, bottom]) in bands.iter().zip(edges) {
            filling.extend(self.stretched(band, *top, *bottom));
            for child in band {
                if !filling.contains(child) {
                    seats.push(Seat::of(self.span(*child), 1, *top, *bottom));
                }
            }
        }
        let said = facts.as_ref().and_then(|facts| facts.align);
        let align = choose(&seats, said);
        let mut order = Vec::new();
        for (band, [top, bottom]) in bands.iter().zip(edges) {
            for child in band {
                let at = self.span(*child);
                if filling.contains(child) || Seat::of(at, 1, *top, *bottom).suits(align) {
                    order.push(*child);
                    continue;
                }
                let wrapper = self.group(vec![*child], [at.start[0], *top], [at.end[0], *bottom])?;
                self.layers[wrapper].item = self.layers[*child].item.clone();
                filling.insert(wrapper);
                order.push(wrapper);
            }
        }

        if mode(&self.layers[index], 0) == Sizing::Fit {
            self.fix(index, 0);
        }
        let grows: Vec<_> = widths.iter().flatten().copied().collect();
        for (child, (least, grows)) in order.iter().zip(grows) {
            if grows {
                self.set(*child, 0, Sizing::Fill, false);
                self.limit(*child, 0, false, least);
            } else if self.layers[*child].made {
                self.fit(*child, 0);
            } else {
                self.own(*child, 0, true, false);
            }
            if filling.contains(child) {
                self.set(*child, 1, Sizing::Fill, false);
            } else {
                self.own(*child, 1, false, false);
            }
        }
        let top = (edges[0][0] - frame.start[1]).max(0.);
        let bottom = (frame.end[1] - edges[edges.len() - 1][1]).max(0.);
        let sides = [top, frame.end[0] - to, bottom, from - frame.start[0]];
        let layer = &mut self.layers[index];
        layer.node.layout = Layout {
            direction: Direction::Row,
            gap: gap as f32,
            padding: sides.map(|side| side.max(0.) as f32),
            justify,
            align,
            wrap: true,
            line_gap: (!near(line_gap, gap)).then_some(line_gap as f32),
            ..Layout::default()
        };
        if let Some(facts) = flexes {
            let name = facts.gap_names[0].clone().filter(|_| facts.gaps[0] == gap);
            layer.bound.extend(name.map(|name| ("layout.gap".to_owned(), name)));
        }
        Some(order)
    }

    /// A grid of equal columns, if that is what the page has. Sets the order of the layers.
    fn grid(&mut self, index: usize, flow: &[usize], facts: &Container) -> bool {
        let tracks: Vec<_> = facts.tracks.iter().copied().filter(|track| *track > 0.).collect();
        let Some(width) = tracks.first().copied().filter(|_| tracks.len() > 1) else {
            return false;
        };
        if tracks.iter().any(|track| (track - width).abs() > 0.5) {
            return false;
        }
        let count = tracks.len();
        let frame = self.span(index);
        let [gap, line_gap] = facts.gaps;
        let from = frame.start[0] + facts.padding[3];
        let room = frame.size(0) - facts.padding[3] - facts.padding[1];
        // Ink's columns share the whole width.
        if !near((room - gap * (count - 1) as f64) / count as f64, width) {
            return false;
        }
        let step = width + gap;
        let Some(bands) = self.bands_of_cells(flow) else {
            return false;
        };
        let mut across = Vec::new();
        let mut seats = Vec::new();
        let mut cells = HashMap::new();
        for child in flow {
            let at = self.span(*child);
            let column = ((at.start[0] - from + NEAR) / step).floor().max(0.);
            let covers = ((at.size(0) + gap) / step).round().max(1.);
            let start = from + column * step;
            let end = start + covers * width + (covers - 1.) * gap;
            if column + covers > count as f64 + 0.5 || at.end[0] > end + NEAR {
                return false;
            }
            let seat = Seat::of(at, 0, start, end);
            let fills = seat == Seat::Spans;
            if !fills {
                across.push(seat);
            }
            cells.insert(*child, (covers as u16, fills));
        }
        let justify = choose(&across, None);
        if !across.iter().all(|seat| seat.suits(justify)) {
            return false;
        }
        let tall = flow.iter().any(|child| {
            self.layers[*child].item.as_ref().is_some_and(|item| item.spans[1] > 1)
        });
        let mut filling = HashSet::new();
        for (band, [top, bottom]) in &bands {
            if !tall {
                filling.extend(self.stretched(band, *top, *bottom));
            }
            for child in band {
                if !filling.contains(child) {
                    seats.push(Seat::of(self.span(*child), 1, *top, *bottom));
                }
            }
        }
        let align = choose(&seats, facts.align);
        if !tall && !seats.iter().all(|seat| seat.suits(align)) {
            return false;
        }

        if mode(&self.layers[index], 0) == Sizing::Fit {
            self.fix(index, 0);
        }
        let mut order = Vec::new();
        for (band, _) in &bands {
            for child in band {
                let (covers, fills) = cells[child];
                if fills {
                    self.set(*child, 0, Sizing::Fill, false);
                } else {
                    self.own(*child, 0, false, false);
                }
                if filling.contains(child) {
                    self.set(*child, 1, Sizing::Fill, false);
                } else {
                    self.own(*child, 1, false, false);
                }
                let rows = self.layers[*child].item.as_ref().map_or(1, |item| item.spans[1]);
                let flow = &mut self.layers[*child].node.flow;
                flow.column_span = covers.clamp(1, 100);
                flow.row_span = rows.clamp(1, 100);
                order.push(*child);
            }
        }
        let top = (bands[0].1[0] - frame.start[1]).max(0.);
        let bottom = (frame.end[1] - bands[bands.len() - 1].1[1]).max(0.);
        let sides = [top, facts.padding[1], bottom, facts.padding[3]];
        let layer = &mut self.layers[index];
        layer.node.layout = Layout {
            direction: Direction::Grid,
            gap: gap as f32,
            padding: sides.map(|side| side as f32),
            justify,
            align,
            line_gap: (!near(line_gap, gap)).then_some(line_gap as f32),
            columns: Some(count as u16),
            min_column: facts
                .min_column
                .filter(|least| *least <= width + NEAR)
                .map(|least| least as f32),
            ..Layout::default()
        };
        let name = facts.gap_names[0].clone();
        layer.bound.extend(name.map(|name| ("layout.gap".to_owned(), name)));
        if layer.node.layout.line_gap.is_some() {
            let name = facts.gap_names[1].clone();
            layer.bound.extend(name.map(|name| ("layout.line_gap".to_owned(), name)));
        }
        layer.children = order;
        true
    }

    /// The rows of a grid by where their layers start, with the top and bottom of each.
    fn bands_of_cells(&self, flow: &[usize]) -> Option<Vec<(Vec<usize>, [f64; 2])>> {
        let mut sorted = flow.to_vec();
        sorted.sort_by(|a, b| self.span(*a).start[1].total_cmp(&self.span(*b).start[1]));
        let mut bands: Vec<(Vec<usize>, [f64; 2])> = Vec::new();
        for index in sorted {
            let at = self.span(index);
            let rows = self.layers[index].item.as_ref().map_or(1, |item| item.spans[1]);
            match bands.last_mut() {
                Some((band, [top, bottom])) if at.start[1] < *top + NEAR => {
                    band.push(index);
                    if rows == 1 {
                        *bottom = bottom.max(at.end[1]);
                    }
                }
                _ => bands.push((vec![index], [at.start[1], at.end[1]])),
            }
        }
        for (band, _) in &mut bands {
            if !self.stacked(band, 0) {
                return None;
            }
            band.sort_by(|a, b| self.span(*a).start[0].total_cmp(&self.span(*b).start[0]));
        }
        Some(bands)
    }
}

/// Where a layer goes in its parent: the corner of its box before rotation, and its angle there.
pub fn seat(layers: &[Layer], index: usize, parent: Option<usize>) -> (f64, f64, f64) {
    let layer = &layers[index];
    let size = (f64::from(layer.node.width), f64::from(layer.node.height));
    let Some(parent) = parent.map(|parent| &layers[parent]) else {
        return (0., 0., layer.angle);
    };
    let around = (f64::from(parent.node.width), f64::from(parent.node.height));
    let offset = (
        layer.center.0 - parent.center.0,
        layer.center.1 - parent.center.1,
    );
    let (x, y) = super::build::turn(offset, -parent.angle);
    (
        x + around.0 / 2. - size.0 / 2.,
        y + around.1 / 2. - size.1 / 2.,
        layer.angle - parent.angle,
    )
}

/// The layers as plain boxes, to see where Ink's layout puts them. Text has the size the page
/// gave it, because another font must not decide whether a row is a row.
fn boxes(layers: &[Layer], root: usize) -> Document {
    let mut document = Document::default();
    let mut waiting = vec![(root, None)];
    while let Some((index, parent)) = waiting.pop() {
        let layer = &layers[index];
        let (x, y, rotation) = seat(layers, index, parent);
        let inner = holds(layer);
        let text = layer.node.kind == Kind::Text;
        let stiff = |mode: Sizing| match mode {
            Sizing::Fit if text || !inner => Sizing::Fixed,
            mode => mode,
        };
        let children = if inner { layer.children.clone() } else { Vec::new() };
        let id = format!("n{index}");
        document.nodes.insert(
            id.clone(),
            Node {
                id: id.clone(),
                kind: if inner { Kind::Frame } else { Kind::Rectangle },
                children: children.iter().map(|child| format!("n{child}")).collect(),
                x: x as f32,
                y: y as f32,
                width: layer.node.width,
                height: layer.node.height,
                rotation: rotation as f32,
                layout: if inner { layer.node.layout } else { Layout::default() },
                width_mode: stiff(layer.node.width_mode),
                height_mode: stiff(layer.node.height_mode),
                flow: layer.node.flow,
                ..Node::default()
            },
        );
        if parent.is_none() {
            document.roots.push(id);
        }
        waiting.extend(children.into_iter().map(|child| (child, Some(index))));
    }
    document
}

enum Fault {
    /// The frame does not come out as large as its content along this axis.
    Size(usize),
    /// Its layout puts a layer elsewhere.
    Place(String),
}

/// Compares Ink's layout with the page and takes back what does not match, deepest frames first.
pub fn settle(layers: &mut Vec<Layer>, root: usize) {
    let mut eased = HashSet::new();
    for round in 0..ROUNDS {
        let document = boxes(layers, root);
        let scene = ink_scene::resolve(&document);
        let found = |index: usize| scene.get(&format!("n{index}")).map(|item| item.local);
        let mut faults: HashMap<usize, Fault> = HashMap::new();
        let mut parents = HashMap::new();
        let mut waiting = vec![root];
        while let Some(index) = waiting.pop() {
            let layer = &layers[index];
            if !holds(layer) {
                continue;
            }
            let Some(own) = found(index) else { continue };
            let sizes = [
                (f64::from(own.width), f64::from(layer.node.width)),
                (f64::from(own.height), f64::from(layer.node.height)),
            ];
            let arranged = layer.node.layout.direction != Direction::Free;
            for child in &layer.children {
                parents.insert(*child, index);
                waiting.push(*child);
                if !arranged || layers[*child].node.flow.absolute || faults.contains_key(&index) {
                    continue;
                }
                let Some(at) = found(*child) else { continue };
                let (x, y, _) = seat(layers, *child, Some(index));
                let wanted = &layers[*child].node;
                let moved = (f64::from(at.x) - x).abs().max((f64::from(at.y) - y).abs());
                let sized = (f64::from(at.width - wanted.width))
                    .abs()
                    .max(f64::from(at.height - wanted.height).abs());
                // A layer that fits its content is as large as that content makes it, which is
                // for the layer itself to get right.
                let fills = (0..2).any(|axis| mode(&layers[*child], axis) == Sizing::Fill);
                let off = if moved > CLOSE {
                    moved
                } else if fills && sized > CLOSE {
                    sized
                } else {
                    continue;
                };
                let name = shorten(&layers[*child].node.name);
                let kind = match layer.node.layout.direction {
                    Direction::Row => "row",
                    Direction::Column => "column",
                    Direction::Grid | Direction::Free => "grid",
                };
                faults.insert(
                    index,
                    Fault::Place(format!(
                        "Ink's {kind} would put \"{name}\" {} px from where the page has it",
                        off.round()
                    )),
                );
            }
            if !faults.contains_key(&index) {
                for (axis, (now, wanted)) in sizes.into_iter().enumerate() {
                    if mode(layer, axis) == Sizing::Fit && (now - wanted).abs() > CLOSE {
                        faults.insert(index, Fault::Size(axis));
                    }
                }
            }
        }
        if faults.is_empty() {
            return;
        }
        // A frame is only judged once everything in it is right.
        let mut above = HashSet::new();
        for index in faults.keys() {
            let mut at = *index;
            while let Some(parent) = parents.get(&at) {
                above.insert(*parent);
                at = *parent;
            }
        }
        let last = round + 2 >= ROUNDS;
        for (index, fault) in faults {
            if above.contains(&index) && !last {
                continue;
            }
            match fault {
                Fault::Size(axis) => {
                    let layer = &mut layers[index];
                    match axis {
                        0 => layer.node.width_mode = Sizing::Fixed,
                        _ => layer.node.height_mode = Sizing::Fixed,
                    }
                    layer.soft[axis] = false;
                }
                Fault::Place(reason) => {
                    let filling: Vec<_> = layers[index]
                        .children
                        .iter()
                        .copied()
                        .filter(|child| {
                            (0..2).any(|axis| mode(&layers[*child], axis) == Sizing::Fill)
                        })
                        .collect();
                    // First without layers that share the space, which keeps the row.
                    if eased.insert(index) && !filling.is_empty() && !last {
                        for child in filling {
                            let node = &mut layers[child].node;
                            for mode in [&mut node.width_mode, &mut node.height_mode] {
                                if *mode == Sizing::Fill {
                                    *mode = Sizing::Fixed;
                                }
                            }
                        }
                        continue;
                    }
                    let layers = &mut *layers;
                    Arranger { layers, spare: 0 }.free(index, reason);
                }
            }
        }
    }
}

/// Puts text that no layout places back where the page has its line, in a box that grows with it.
pub fn loose_text(layers: &mut [Layer], root: usize) {
    let mut waiting = vec![(root, false)];
    while let Some((index, placed)) = waiting.pop() {
        let layer = &mut layers[index];
        if let Some(tight) = layer.tight.take().filter(|_| !placed) {
            layer.center = tight.center;
            layer.node.width = tight.width;
            layer.node.width_mode = Sizing::Fit;
            layer.node.typography.align = ink_model::TextAlign::Start;
            layer.text = Some(TextKind::Hug);
        }
        let arranges = holds(layer) && layer.node.layout.direction != Direction::Free;
        let layer = &layers[index];
        if holds(layer) {
            for child in &layer.children {
                waiting.push((*child, arranges && !layers[*child].node.flow.absolute));
            }
        }
    }
}
