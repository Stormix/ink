//! Collects instructions, folding constants and sharing repeated work.

use super::{Color, Input, Math, Op, Program, batch::Plan};
use std::collections::HashMap;

pub(super) const MAX_OPS: usize = 8192;

/// Slots every graph starts with. They double as false and true.
pub(super) const ZERO: u16 = 0;
pub(super) const ONE: u16 = 1;

pub(super) struct Graph {
    ops: Vec<Op>,
    /// Slots known to hold one number in all four lanes. Every scalar does.
    flat: Vec<bool>,
    known: HashMap<Op, u16>,
}

impl Graph {
    pub fn new() -> Self {
        let mut graph = Self {
            ops: Vec::new(),
            flat: Vec::new(),
            known: HashMap::new(),
        };
        graph.value([0.; 4]);
        graph.value([1.; 4]);
        graph
    }

    pub fn is_full(&self) -> bool {
        self.ops.len() >= MAX_OPS
    }

    fn op(&self, slot: u16) -> Op {
        self.ops[usize::from(slot)]
    }

    fn flat(&self, slot: u16) -> bool {
        self.flat[usize::from(slot)]
    }

    pub fn constant(&self, slot: u16) -> Option<Color> {
        match self.op(slot) {
            Op::Value(bits) => Some(bits.map(f32::from_bits)),
            _ => None,
        }
    }

    fn is(&self, slot: u16, value: f32) -> bool {
        self.constant(slot) == Some([value; 4])
    }

    pub fn value(&mut self, color: Color) -> Option<u16> {
        self.emit(Op::Value(color.map(f32::to_bits)))
    }

    pub fn emit(&mut self, op: Op) -> Option<u16> {
        let (mut constant, mut flat) = (true, true);
        let mut read = op;
        read.operands(|slot| {
            constant &= self.constant(*slot).is_some();
            flat &= self.flat(*slot);
        });
        if constant && let Some(value) = op.pure(|slot| self.constant(slot).unwrap_or_default()) {
            return self.value(value);
        }
        if let Some(slot) = self.known.get(&op) {
            return Some(*slot);
        }
        if self.ops.len() >= MAX_OPS {
            return None;
        }
        let flat = match op {
            Op::Value(lanes) => lanes == [lanes[0]; 4],
            Op::Input(input) => {
                matches!(input, Input::Time | Input::Edge | Input::Control(_, 1))
            }
            Op::Pack(lanes) => lanes == [lanes[0]; 4],
            Op::Math(..) | Op::Select(..) => flat,
            Op::Dot(..) => true,
            Op::Size(_) | Op::Sample(..) => false,
        };
        let slot = self.ops.len() as u16;
        self.ops.push(op);
        self.flat.push(flat);
        self.known.insert(op, slot);
        Some(slot)
    }

    /// Gathers one to four lanes. A single lane fills all four.
    pub fn pack(&mut self, lanes: &[(u16, u8)]) -> Option<u16> {
        let mut out = [*lanes.first()?; 4];
        for (to, from) in out.iter_mut().zip(lanes) {
            *to = *from;
        }
        for lane in &mut out {
            if let Op::Pack(inner) = self.op(lane.0) {
                *lane = inner[usize::from(lane.1)];
            }
            if self.flat(lane.0) {
                lane.1 = 0;
            }
        }
        let slot = out[0].0;
        if self.flat(slot) && out == [(slot, 0); 4] {
            return Some(slot);
        }
        let in_place = |(i, lane): (usize, &(u16, u8))| *lane == (slot, i as u8);
        if lanes.len() > 1 && out[..lanes.len()].iter().enumerate().all(in_place) {
            return Some(slot);
        }
        self.emit(Op::Pack(out))
    }

    /// Unary functions repeat their operand.
    pub fn math(&mut self, math: Math, args: [u16; 3], width: u8) -> Option<u16> {
        let [a, b, c] = args;
        let same = match math {
            Math::Add if self.is(a, 0.) => Some(b),
            Math::Add | Math::Sub if self.is(b, 0.) => Some(a),
            Math::Mul if self.is(a, 1.) || self.is(b, 0.) => Some(b),
            Math::Mul if self.is(b, 1.) || self.is(a, 0.) => Some(a),
            Math::Div if self.is(b, 1.) => Some(a),
            Math::Or if self.is(a, 0.) || self.is(b, 1.) => Some(b),
            Math::Or if self.is(b, 0.) || self.is(a, 1.) => Some(a),
            Math::Mix if self.is(c, 0.) => Some(a),
            Math::Mix if self.is(c, 1.) => Some(b),
            _ => None,
        };
        if same.is_some() {
            return same;
        }
        let width = if args.iter().all(|slot| self.flat(*slot)) {
            1
        } else if math.per_lane() {
            width
        } else {
            4
        };
        self.emit(Op::Math(math, args, width))
    }

    pub fn select(&mut self, test: u16, yes: u16, no: u16) -> Option<u16> {
        match self.constant(test) {
            Some([test, ..]) => Some(if test != 0. { yes } else { no }),
            None => self.emit(Op::Select(test, yes, no)),
        }
    }

    pub fn and(&mut self, a: u16, b: u16) -> Option<u16> {
        self.math(Math::Mul, [a, b, a], 1)
    }

    pub fn or(&mut self, a: u16, b: u16) -> Option<u16> {
        self.math(Math::Or, [a, b, a], 1)
    }

    pub fn not(&mut self, a: u16) -> Option<u16> {
        self.math(Math::Sub, [ONE, a, ONE], 1)
    }

    /// Drops unused instructions and moves those shared by all pixels to the front.
    pub fn finish(&self, output: u16) -> Program {
        let mut live = vec![false; self.ops.len()];
        live[usize::from(output)] = true;
        for index in (0..self.ops.len()).rev() {
            if live[index] {
                let mut read = self.ops[index];
                read.operands(|slot| live[usize::from(*slot)] = true);
            }
        }
        let mut still = Vec::with_capacity(self.ops.len());
        for op in &self.ops {
            let mut fixed = !matches!(
                op,
                Op::Sample(..) | Op::Input(Input::Coord | Input::Edge | Input::Uv)
            );
            let mut read = *op;
            read.operands(|slot| fixed &= still[usize::from(*slot)]);
            still.push(fixed);
        }
        let mut program = Program {
            ops: Vec::new(),
            still: 0,
            output: 0,
            cost: 0,
            setup: 0,
            animated: false,
            edge: false,
            samplers: 0,
            controls: Vec::new(),
            plan: None,
            #[cfg(windows)]
            pixel_shader: Default::default(),
            meter: Default::default(),
        };
        let mut moved = vec![0; self.ops.len()];
        for fixed in [true, false] {
            for (index, op) in self.ops.iter().enumerate() {
                if !live[index] || still[index] != fixed {
                    continue;
                }
                let mut op = *op;
                op.operands(|slot| *slot = moved[usize::from(*slot)]);
                match op {
                    Op::Input(Input::Time | Input::Pointer) => program.animated = true,
                    Op::Input(Input::Edge) => program.edge = true,
                    Op::Sample(slot, _) | Op::Size(slot) => {
                        program.samplers |= 1 << slot;
                        program.edge |= slot == 6;
                    }
                    _ => {}
                }
                if fixed {
                    program.setup += op.cost();
                } else {
                    program.cost += op.cost();
                }
                moved[index] = program.ops.len() as u16;
                program.ops.push(op);
            }
            if fixed {
                program.still = program.ops.len();
            }
        }
        program.output = moved[usize::from(output)];
        program.plan = Plan::new(&program);
        program
    }
}
