//! Runs a program on a block of pixels at a time.
//!
//! Each register holds one number for every pixel of a block, so an instruction is a
//! plain loop that the compiler turns into wide arithmetic. Colors are split into lanes
//! and lanes that never reach the output are dropped. Registers are reused once their
//! last reader has run, which keeps a block's memory small.

use super::{Color, Frame, Input, Math, Op, Program};
use std::{array::from_fn, collections::HashMap};

pub(super) const BLOCK: usize = 64;
/// 128 KiB for each run. Programs that need more are drawn one pixel at a time.
const MAX_REGISTERS: usize = 512;
/// An output nothing reads.
const UNUSED: u32 = u32::MAX;

pub(super) type Block = [f32; BLOCK];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    /// A lane of an instruction that `Program::start` already ran.
    Still(u16, u8),
    /// The bits of a constant.
    Fixed(u32),
    Register(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Work {
    Input(Input, u8),
    Math(Math, [Source; 3]),
    Select([Source; 3]),
    Sample(u8, [Source; 2]),
}

#[derive(Clone, Copy, Debug)]
struct Step {
    work: Work,
    /// Only a sample fills more than the first.
    out: [u32; 4],
}

#[derive(Clone, Debug)]
pub(super) struct Plan {
    steps: Vec<Step>,
    output: [Source; 4],
    registers: usize,
    pub cost: usize,
}

/// The pixels of one block, at most `BLOCK`.
pub(super) struct Span<'a> {
    pub frame: &'a Frame,
    pub still: &'a [Color],
    pub coords: &'a [[f32; 2]],
    /// Empty when the program ignores the edge distance.
    pub edges: &'a [f32],
}

impl Plan {
    pub(super) fn storage(&self) -> usize {
        self.steps.capacity() * size_of::<Step>()
    }

    pub fn new(program: &Program) -> Option<Self> {
        let needed = needed(program);
        let mut lower = Lower {
            places: vec![[Source::Fixed(0); 4]; program.ops.len()],
            steps: Vec::new(),
            known: HashMap::new(),
            registers: 0,
        };
        for (index, op) in program.ops.iter().enumerate() {
            let wanted = |lane: u8| needed[index] & (1 << lane) != 0;
            if index < program.still {
                lower.places[index] = from_fn(|lane| Source::Still(index as u16, lane as u8));
            } else if let Op::Sample(slot, at) = *op {
                if needed[index] == 0 {
                    continue;
                }
                let at = [0, 1].map(|lane| lower.at(at, lane));
                let out = from_fn(|lane| {
                    if wanted(lane as u8) {
                        lower.register()
                    } else {
                        UNUSED
                    }
                });
                lower.steps.push(Step {
                    work: Work::Sample(slot, at),
                    out,
                });
                lower.places[index] = out.map(Source::Register);
            } else {
                for lane in (0..4).filter(|lane| wanted(*lane)) {
                    lower.places[index][usize::from(lane)] = lower.lane(*op, lane)?;
                }
            }
        }
        let output = lower.places[usize::from(program.output)];
        let cost = lower.steps.iter().map(|step| step.work.cost()).sum();
        let mut plan = Self {
            steps: lower.steps,
            output,
            registers: 0,
            cost,
        };
        plan.assign(lower.registers as usize);
        (plan.registers <= MAX_REGISTERS).then_some(plan)
    }

    /// Gives registers that are never needed at the same time the same home.
    fn assign(&mut self, count: usize) {
        const KEPT: usize = usize::MAX;
        let mut last = vec![0; count];
        for (index, step) in self.steps.iter_mut().enumerate() {
            for source in step.work.sources() {
                if let Source::Register(id) = source {
                    last[*id as usize] = index;
                }
            }
        }
        for source in self.output {
            if let Source::Register(id) = source {
                last[id as usize] = KEPT;
            }
        }
        let mut homes = vec![UNUSED; count];
        let mut free = Vec::new();
        let mut used = 0;
        for (index, step) in self.steps.iter_mut().enumerate() {
            for source in step.work.sources() {
                if let Source::Register(id) = source {
                    let old = *id as usize;
                    *id = homes[old];
                    if last[old] == index {
                        // An instruction can read a register twice, but frees it once.
                        last[old] = KEPT;
                        free.push(homes[old]);
                    }
                }
            }
            for out in step.out.iter_mut().filter(|out| **out != UNUSED) {
                let home = free.pop().unwrap_or_else(|| {
                    used += 1;
                    used - 1
                });
                homes[*out as usize] = home;
                *out = home;
            }
        }
        for source in &mut self.output {
            if let Source::Register(id) = source {
                *id = homes[*id as usize];
            }
        }
        self.registers = used as usize;
    }

    pub fn run(
        &self,
        span: &Span,
        blocks: &mut Vec<Block>,
        out: &mut [Color],
        sample: &impl Fn(u8, [f32; 2]) -> Color,
    ) {
        blocks.resize(self.registers, [0.; BLOCK]);
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: this processor has AVX2.
            return unsafe { self.steps_avx2(span, blocks, out, sample) };
        }
        self.steps(span, blocks, out, sample);
    }

    /// The same code with registers twice as wide. Rust never fuses a multiply and an
    /// add by itself, so the results are the same too.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn steps_avx2(
        &self,
        span: &Span,
        blocks: &mut [Block],
        out: &mut [Color],
        sample: &impl Fn(u8, [f32; 2]) -> Color,
    ) {
        self.steps(span, blocks, out, sample);
    }

    #[inline(always)]
    fn steps(
        &self,
        span: &Span,
        blocks: &mut [Block],
        out: &mut [Color],
        sample: &impl Fn(u8, [f32; 2]) -> Color,
    ) {
        let mut spare = [[0.; BLOCK]; 3];
        let mut result = [0.; BLOCK];
        for step in &self.steps {
            let [a, b, c] = &mut spare;
            match step.work {
                Work::Input(input, lane) => {
                    for (i, (to, coord)) in result.iter_mut().zip(span.coords).enumerate() {
                        let edge = span.edges.get(i).copied().unwrap_or(0.);
                        *to = span.frame.read(input, *coord, edge)[usize::from(lane)];
                    }
                }
                Work::Math(math, [x, y, z]) => {
                    let args = [
                        load(x, span.still, blocks, a),
                        load(y, span.still, blocks, b),
                        load(z, span.still, blocks, c),
                    ];
                    math.apply(args, &mut result);
                }
                Work::Select([test, yes, no]) => {
                    let test = load(test, span.still, blocks, a);
                    let yes = load(yes, span.still, blocks, b);
                    let no = load(no, span.still, blocks, c);
                    for (((to, test), yes), no) in result.iter_mut().zip(test).zip(yes).zip(no) {
                        *to = if *test != 0. { *yes } else { *no };
                    }
                }
                Work::Sample(slot, [u, v]) => {
                    let u = load(u, span.still, blocks, a);
                    let v = load(v, span.still, blocks, b);
                    let mut lanes = [[0.; BLOCK]; 4];
                    for (i, (u, v)) in u.iter().zip(v).take(span.coords.len()).enumerate() {
                        if u.is_finite() && v.is_finite() {
                            let color = sample(slot, [*u, *v]);
                            for (lane, value) in lanes.iter_mut().zip(color) {
                                lane[i] = value;
                            }
                        }
                    }
                    for (lane, home) in lanes.iter().zip(step.out) {
                        if home != UNUSED {
                            blocks[home as usize] = *lane;
                        }
                    }
                    continue;
                }
            }
            blocks[step.out[0] as usize] = result;
        }
        let [a, b, c] = &mut spare;
        let [red, green, blue, alpha] = self.output;
        let lanes = [
            load(red, span.still, blocks, a),
            load(green, span.still, blocks, b),
            load(blue, span.still, blocks, c),
            load(alpha, span.still, blocks, &mut result),
        ];
        for (i, color) in out.iter_mut().enumerate() {
            *color = super::finish(lanes.map(|lane| lane[i]));
        }
    }
}

#[inline(always)]
fn load<'a>(
    source: Source,
    still: &[Color],
    blocks: &'a [Block],
    spare: &'a mut Block,
) -> &'a Block {
    let value = match source {
        Source::Register(home) => return &blocks[home as usize],
        Source::Still(slot, lane) => still[usize::from(slot)][usize::from(lane)],
        Source::Fixed(bits) => f32::from_bits(bits),
    };
    spare.fill(value);
    spare
}

struct Lower {
    /// Where each lane of each instruction ended up.
    places: Vec<[Source; 4]>,
    steps: Vec<Step>,
    known: HashMap<Work, Source>,
    registers: u32,
}

impl Lower {
    fn at(&self, slot: u16, lane: u8) -> Source {
        self.places[usize::from(slot)][usize::from(lane)]
    }

    fn register(&mut self) -> u32 {
        self.registers += 1;
        self.registers - 1
    }

    fn emit(&mut self, work: Work) -> Source {
        if let Some(source) = self.known.get(&work) {
            return *source;
        }
        let id = self.register();
        let source = Source::Register(id);
        self.steps.push(Step {
            work,
            out: [id, UNUSED, UNUSED, UNUSED],
        });
        self.known.insert(work, source);
        source
    }

    fn math(&mut self, math: Math, a: Source, b: Source) -> Source {
        self.emit(Work::Math(math, [a, b, a]))
    }

    /// `None` for instructions that belong elsewhere, which leaves the program scalar.
    fn lane(&mut self, op: Op, lane: u8) -> Option<Source> {
        Some(match op {
            Op::Input(input) => match (input, lane) {
                (Input::Coord, 3) => Source::Fixed(1f32.to_bits()),
                (Input::Coord | Input::Uv, 2..) => Source::Fixed(0),
                (Input::Edge, _) => self.emit(Work::Input(input, 0)),
                _ => self.emit(Work::Input(input, lane)),
            },
            Op::Pack(lanes) => {
                let (slot, lane) = lanes[usize::from(lane)];
                self.at(slot, lane)
            }
            Op::Math(math, args, width) => {
                let lane = math.lane(lane, width);
                let args = args.map(|slot| self.at(slot, lane));
                self.emit(Work::Math(math, args))
            }
            Op::Dot(a, b, width) => {
                let mut sum = self.math(Math::Mul, self.at(a, 0), self.at(b, 0));
                for lane in 1..width {
                    let term = self.math(Math::Mul, self.at(a, lane), self.at(b, lane));
                    sum = self.math(Math::Add, sum, term);
                }
                sum
            }
            Op::Select(test, yes, no) => {
                let args = [self.at(test, 0), self.at(yes, lane), self.at(no, lane)];
                self.emit(Work::Select(args))
            }
            Op::Value(_) | Op::Size(_) | Op::Sample(..) => return None,
        })
    }
}

/// The lanes of each instruction that reach the output, as bits.
fn needed(program: &Program) -> Vec<u8> {
    let mut needed = vec![0u8; program.ops.len()];
    needed[usize::from(program.output)] = 0b1111;
    for index in (program.still..program.ops.len()).rev() {
        for lane in 0..4u8 {
            if needed[index] & (1 << lane) == 0 {
                continue;
            }
            let mut read = |slot: u16, lane: u8| needed[usize::from(slot)] |= 1 << lane;
            match program.ops[index] {
                Op::Value(_) | Op::Input(_) | Op::Size(_) => {}
                Op::Pack(lanes) => {
                    let (slot, lane) = lanes[usize::from(lane)];
                    read(slot, lane);
                }
                Op::Math(math, args, width) => {
                    let lane = math.lane(lane, width);
                    args.iter().for_each(|slot| read(*slot, lane));
                }
                Op::Dot(a, b, width) => (0..width).for_each(|lane| {
                    read(a, lane);
                    read(b, lane);
                }),
                Op::Sample(_, at) => {
                    read(at, 0);
                    read(at, 1);
                }
                Op::Select(test, yes, no) => {
                    read(test, 0);
                    read(yes, lane);
                    read(no, lane);
                }
            }
        }
    }
    needed
}

impl Work {
    fn sources(&mut self) -> &mut [Source] {
        match self {
            Work::Input(..) => &mut [],
            Work::Math(_, args) | Work::Select(args) => args,
            Work::Sample(_, at) => at,
        }
    }

    /// Counted from the arithmetic of each kernel, with one `f64` as two `f32`.
    fn cost(self) -> usize {
        match self {
            Work::Input(..) | Work::Select(_) => 1,
            Work::Sample(..) => 120,
            Work::Math(math, _) => match math {
                Math::Div | Math::Sqrt | Math::Mix | Math::Clamp => 3,
                Math::Floor | Math::Ceil | Math::Trunc | Math::Fract => 6,
                Math::Round | Math::Mod | Math::Smoothstep => 10,
                Math::Rem => 30,
                Math::Exp => 50,
                Math::Sin | Math::Cos | Math::Tan | Math::Log | Math::Log2 => 60,
                Math::Asin | Math::Acos | Math::Atan | Math::Atan2 => 90,
                Math::Pow => 110,
                _ => 1,
            },
        }
    }
}
