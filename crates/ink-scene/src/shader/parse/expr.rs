//! Expressions, constructors and function calls.

use super::{
    BOOL, Call, INT, Kind, MAX_CALLS, MAX_DEPTH, Parser, Pass, Reg, Target, Type, diagnose, float,
    lanes, ty, widens,
};
use crate::shader::{
    Math, Op,
    graph::{ONE, ZERO},
};
use std::mem::replace;

fn rank(op: &str) -> Option<u8> {
    Some(match op {
        "||" => 1,
        "^^" => 2,
        "&&" => 3,
        "==" | "!=" => 4,
        "<" | ">" | "<=" | ">=" => 5,
        "+" | "-" => 6,
        "*" | "/" | "%" => 7,
        _ => return None,
    })
}

const UNARY: u8 = 8;

impl<'a> Parser<'a> {
    pub(super) fn expr(&mut self, precedence: u8) -> Option<Reg> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let token = self.next()?;
        let mut left = match token {
            "(" => {
                let inner = self.expr(0)?;
                self.expect(")")?;
                inner
            }
            "-" => {
                let value = self.expr(UNARY)?;
                self.arith(
                    "-",
                    Reg {
                        slot: ZERO,
                        ty: INT,
                    },
                    value,
                )?
            }
            "+" => self.expr(UNARY)?,
            "!" => {
                let value = self.expr(UNARY)?;
                (value.ty == BOOL).then_some(())?;
                let slot = self.graph.not(value.slot)?;
                Reg { slot, ty: BOOL }
            }
            "true" => Reg {
                slot: ONE,
                ty: BOOL,
            },
            "false" => Reg {
                slot: ZERO,
                ty: BOOL,
            },
            _ if token.starts_with(|c: char| c.is_ascii_digit() || c == '.') => {
                self.number(token)?
            }
            _ if crate::shader::lex::identifier(token) => {
                if self.eat("(") {
                    self.apply(token)?
                } else {
                    self.variable(token)?
                }
            }
            _ => return None,
        };
        loop {
            if self.eat(".") {
                let suffix = self.name()?;
                if left.ty.kind == Kind::Mat {
                    return None;
                }
                let picked = lanes(suffix, left.ty.width)?;
                left = self.pick(left, &picked[..suffix.len()])?;
            } else if self.eat("[") {
                left = self.index(left)?;
            } else {
                break;
            }
        }
        while let Some(op) = self.peek() {
            let Some(rank) = rank(op).filter(|rank| *rank > precedence) else {
                break;
            };
            self.next()?;
            left = match op {
                "&&" | "||" => {
                    (left.ty == BOOL).then_some(())?;
                    let reached = if op == "&&" {
                        left.slot
                    } else {
                        self.graph.not(left.slot)?
                    };
                    let right = self.under(reached, rank)?;
                    (right.ty == BOOL).then_some(())?;
                    let slot = if op == "&&" {
                        self.graph.and(left.slot, right.slot)?
                    } else {
                        self.graph.or(left.slot, right.slot)?
                    };
                    Reg { slot, ty: BOOL }
                }
                _ => {
                    let right = self.expr(rank)?;
                    if rank < 6 {
                        self.compare(op, left, right)?
                    } else {
                        self.arith(op, left, right)?
                    }
                }
            };
        }
        if precedence == 0 && self.eat("?") {
            (left.ty == BOOL).then_some(())?;
            let mut yes = self.under(left.slot, 0)?;
            self.expect(":")?;
            let other = self.graph.not(left.slot)?;
            let mut no = self.under(other, 0)?;
            if widens(yes.ty, no.ty) {
                yes.ty = no.ty;
            } else {
                no = self.coerce(no, yes.ty)?;
            }
            let slot = self.graph.select(left.slot, yes.slot, no.slot)?;
            left = Reg { slot, ty: yes.ty };
        }
        self.depth -= 1;
        Some(left)
    }

    /// Reads an operand that only some pixels reach, in case it calls a function that
    /// writes to its arguments.
    fn under(&mut self, test: u16, precedence: u8) -> Option<Reg> {
        let reached = self.graph.and(self.mask, test)?;
        let outer = replace(&mut self.mask, reached);
        let value = self.expr(precedence)?;
        self.mask = outer;
        Some(value)
    }

    fn number(&mut self, token: &str) -> Option<Reg> {
        let value: f32 = token.trim_end_matches(['f', 'F']).parse().ok()?;
        if !value.is_finite() {
            return None;
        }
        let whole = token.bytes().all(|b| b.is_ascii_digit());
        Some(Reg {
            slot: self.graph.value([value; 4])?,
            ty: if whole { INT } else { float(1) },
        })
    }

    pub(super) fn pick(&mut self, from: Reg, lanes: &[u8]) -> Option<Reg> {
        let mut all = [(from.slot, 0); 4];
        for (to, lane) in all.iter_mut().zip(lanes) {
            to.1 = *lane;
        }
        Some(Reg {
            slot: self.graph.pack(&all[..lanes.len()])?,
            ty: Type {
                width: lanes.len() as u8,
                ..from.ty
            },
        })
    }

    fn whole(&self, reg: Reg) -> Option<u8> {
        let [value, ..] = self.graph.constant(reg.slot)?;
        (reg.ty == INT && (0.0..4.0).contains(&value)).then_some(value as u8)
    }

    fn index(&mut self, from: Reg) -> Option<Reg> {
        let at = self.expr(0)?;
        let at = self.whole(at)?;
        self.expect("]")?;
        if from.ty.kind == Kind::Mat {
            (at < 2).then_some(())?;
            let column = Reg {
                ty: float(4),
                ..from
            };
            return self.pick(column, &[at * 2, at * 2 + 1]);
        }
        (at < from.ty.width).then_some(())?;
        self.pick(from, &[at])
    }

    fn compare(&mut self, op: &str, a: Reg, b: Reg) -> Option<Reg> {
        let flags = [a, b].map(|reg| reg.ty.kind == Kind::Bool);
        let (math, swap, on_flags) = match op {
            "<" => (Math::Lt, false, false),
            ">" => (Math::Lt, true, false),
            "<=" => (Math::Le, false, false),
            ">=" => (Math::Le, true, false),
            "==" => (Math::Eq, false, flags[0]),
            "!=" => (Math::Ne, false, flags[0]),
            _ => (Math::Ne, false, true),
        };
        if a.ty.width != 1 || b.ty.width != 1 || flags != [on_flags; 2] {
            return self.refuse_pair(op, a, b);
        }
        let (a, b) = if swap { (b, a) } else { (a, b) };
        Some(Reg {
            slot: self.graph.math(math, [a.slot, b.slot, a.slot], 1)?,
            ty: BOOL,
        })
    }

    pub(super) fn arith(&mut self, op: &str, a: Reg, b: Reg) -> Option<Reg> {
        let kinds = [a.ty.kind, b.ty.kind];
        if kinds.contains(&Kind::Bool) {
            return self.refuse_pair(op, a, b);
        }
        let mat = kinds.contains(&Kind::Mat);
        if op == "*" && mat && a.ty.width > 1 && b.ty.width > 1 {
            return self.product(a, b);
        }
        let width = a.ty.width.max(b.ty.width);
        let single = a.ty.width == 1 || b.ty.width == 1;
        let alike = a.ty.width == b.ty.width && (!mat || kinds[0] == kinds[1]);
        if !single && !alike {
            return self.refuse_pair(op, a, b);
        }
        let whole = kinds == [Kind::Int; 2];
        let math = match op {
            "+" => Math::Add,
            "-" => Math::Sub,
            "*" => Math::Mul,
            "/" => Math::Div,
            "%" if whole => Math::Rem,
            _ => return self.refuse_pair(op, a, b),
        };
        let mut slot = self.graph.math(math, [a.slot, b.slot, a.slot], width)?;
        if whole && op == "/" {
            slot = self.graph.math(Math::Trunc, [slot; 3], width)?;
        }
        let kind = if mat {
            Kind::Mat
        } else if whole {
            Kind::Int
        } else {
            Kind::Float
        };
        Some(Reg {
            slot,
            ty: Type { kind, width },
        })
    }

    /// Multiplies a `mat2` by a vector or another `mat2`.
    fn product(&mut self, a: Reg, b: Reg) -> Option<Reg> {
        let (m, n) = (a.slot, b.slot);
        let (terms, ty) = match (a.ty.kind, b.ty.kind, a.ty.width, b.ty.width) {
            (Kind::Mat, Kind::Mat, ..) => (
                [
                    [(m, 0), (m, 1), (m, 0), (m, 1)],
                    [(n, 0), (n, 0), (n, 2), (n, 2)],
                    [(m, 2), (m, 3), (m, 2), (m, 3)],
                    [(n, 1), (n, 1), (n, 3), (n, 3)],
                ],
                a.ty,
            ),
            (Kind::Mat, _, _, 2) => (
                [
                    [(m, 0), (m, 1), (m, 0), (m, 1)],
                    [(n, 0); 4],
                    [(m, 2), (m, 3), (m, 2), (m, 3)],
                    [(n, 1); 4],
                ],
                float(2),
            ),
            (_, Kind::Mat, 2, _) => (
                [
                    [(m, 0); 4],
                    [(n, 0), (n, 2), (n, 0), (n, 2)],
                    [(m, 1); 4],
                    [(n, 1), (n, 3), (n, 1), (n, 3)],
                ],
                float(2),
            ),
            _ => return self.refuse_pair("*", a, b),
        };
        let mut packed = [ZERO; 4];
        for (slot, lanes) in packed.iter_mut().zip(&terms) {
            *slot = self.graph.pack(lanes)?;
        }
        let [a, b, c, d] = packed;
        let left = self.graph.math(Math::Mul, [a, b, a], ty.width)?;
        let right = self.graph.math(Math::Mul, [c, d, c], ty.width)?;
        Some(Reg {
            slot: self.graph.math(Math::Add, [left, right, left], ty.width)?,
            ty,
        })
    }

    /// Applies a name whose opening bracket was read.
    fn apply(&mut self, name: &'a str) -> Option<Reg> {
        if self.functions.contains_key(name) {
            return self.invoke(name)?;
        }
        if matches!(name, "texture" | "texture2D" | "textureSize") {
            let name_of = self.name()?;
            let Some(sampler) = self.sampler(name_of) else {
                return self.refuse_sampler(name_of);
            };
            self.expect(",")?;
            let at = self.expr(0)?;
            self.expect(")")?;
            let (op, ty) = if name == "textureSize" {
                (self.whole(at)? == 0).then_some(())?;
                let ty = Type { width: 2, ..INT };
                (Op::Size(sampler), ty)
            } else {
                let at = self.coerce(at, float(2))?;
                (Op::Sample(sampler, at.slot), float(4))
            };
            let slot = self.graph.emit(op)?;
            return Some(Reg { slot, ty });
        }
        let mut args = Vec::with_capacity(4);
        loop {
            if args.len() == 4 {
                return None;
            }
            args.push(self.expr(0)?);
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        let made = match ty(name) {
            Some(ty) => self.construct(ty, &args),
            None => self.builtin(name, &args),
        };
        made.or_else(|| self.refuse_call(name, &args))
    }

    fn construct(&mut self, ty: Type, args: &[Reg]) -> Option<Reg> {
        if let [only] = args
            && only.ty.width == 1
            && ty.kind == Kind::Mat
        {
            let on = (only.slot, 0);
            let slot = self.graph.pack(&[on, (ZERO, 0), (ZERO, 0), on])?;
            return Some(Reg { slot, ty });
        }
        if args.iter().any(|arg| arg.ty.kind == Kind::Mat) {
            return None;
        }
        let mut all = [(args[0].slot, 0); 4];
        let single = args.len() == 1 && args[0].ty.width == 1;
        if !single {
            let mut filled = 0;
            for arg in args {
                if filled == ty.width {
                    return None;
                }
                for lane in 0..arg.ty.width.min(ty.width - filled) {
                    all[usize::from(filled)] = (arg.slot, lane);
                    filled += 1;
                }
            }
            if filled != ty.width {
                return None;
            }
        }
        let mut slot = self.graph.pack(&all[..usize::from(ty.width)])?;
        if ty.kind == Kind::Int && args.iter().any(|arg| arg.ty.kind == Kind::Float) {
            slot = self.graph.math(Math::Trunc, [slot; 3], ty.width)?;
        } else if ty.kind == Kind::Bool && args[0].ty.kind != Kind::Bool {
            slot = self.graph.math(Math::Ne, [slot, ZERO, slot], 1)?;
        }
        Some(Reg { slot, ty })
    }

    fn builtin(&mut self, name: &str, args: &[Reg]) -> Option<Reg> {
        let whole = args.iter().all(|arg| arg.ty.kind == Kind::Int);
        let width = args.iter().map(|arg| arg.ty.width).max()?;
        let full = |arg: &Reg| arg.ty.width == width;
        let numeric = |arg: &Reg| matches!(arg.ty.kind, Kind::Float | Kind::Int);
        if !args
            .iter()
            .all(|arg| numeric(arg) && (full(arg) || arg.ty.width == 1))
        {
            return None;
        }
        let slots = [0usize, 1, 2].map(|i| args.get(i).unwrap_or(&args[0]).slot);
        let [a, b, _] = slots;
        let all_full = args.iter().all(full);
        let graph = &mut self.graph;
        let scalar = |slot| Reg { slot, ty: float(1) };
        let vector = |slot| Reg {
            slot,
            ty: float(width),
        };
        match (name, args.len()) {
            ("dot", 2) if all_full => return graph.emit(Op::Dot(a, b, width)).map(scalar),
            ("length", 1) | ("normalize", 1) | ("distance", 2) if all_full => {
                let along = if name == "distance" {
                    graph.math(Math::Sub, [a, b, a], width)?
                } else {
                    a
                };
                let square = graph.emit(Op::Dot(along, along, width))?;
                let length = graph.math(Math::Sqrt, [square; 3], 1)?;
                if name != "normalize" {
                    return Some(scalar(length));
                }
                return graph.math(Math::Div, [a, length, a], width).map(vector);
            }
            ("reflect", 2) if all_full => {
                let along = graph.emit(Op::Dot(b, a, width))?;
                let twice = graph.math(Math::Add, [along; 3], 1)?;
                let back = graph.math(Math::Mul, [b, twice, b], width)?;
                return graph.math(Math::Sub, [a, back, a], width).map(vector);
            }
            ("cross", 2) if all_full && width == 3 => {
                let turn = |slot, by: u8| [0u8, 1, 2].map(|i| (slot, (i + by) % 3));
                let [a1, b2, a2, b1] = [
                    graph.pack(&turn(a, 1))?,
                    graph.pack(&turn(b, 2))?,
                    graph.pack(&turn(a, 2))?,
                    graph.pack(&turn(b, 1))?,
                ];
                let left = graph.math(Math::Mul, [a1, b2, a1], 3)?;
                let right = graph.math(Math::Mul, [a2, b1, a2], 3)?;
                return graph.math(Math::Sub, [left, right, left], 3).map(vector);
            }
            ("radians" | "degrees", 1) => {
                let scale = if name == "radians" {
                    1f32.to_radians()
                } else {
                    1f32.to_degrees()
                };
                let scale = graph.value([scale; 4])?;
                return graph.math(Math::Mul, [a, scale, a], width).map(vector);
            }
            ("inversesqrt", 1) => {
                let root = graph.math(Math::Sqrt, [a; 3], width)?;
                return graph.math(Math::Div, [ONE, root, ONE], width).map(vector);
            }
            ("exp2", 1) => {
                let two = graph.value([2.; 4])?;
                return graph.math(Math::Pow, [two, a, two], width).map(vector);
            }
            _ => {}
        }
        // The last value lists the arguments that may be one number for a wider result.
        let (math, loose): (Math, &[usize]) = match (name, args.len()) {
            ("abs", 1) => (Math::Abs, &[]),
            ("sign", 1) => (Math::Sign, &[]),
            ("floor", 1) => (Math::Floor, &[]),
            ("ceil", 1) => (Math::Ceil, &[]),
            ("round", 1) => (Math::Round, &[]),
            ("trunc", 1) => (Math::Trunc, &[]),
            ("fract", 1) => (Math::Fract, &[]),
            ("sqrt", 1) => (Math::Sqrt, &[]),
            ("sin", 1) => (Math::Sin, &[]),
            ("cos", 1) => (Math::Cos, &[]),
            ("tan", 1) => (Math::Tan, &[]),
            ("asin", 1) => (Math::Asin, &[]),
            ("acos", 1) => (Math::Acos, &[]),
            ("atan", 1) => (Math::Atan, &[]),
            ("exp", 1) => (Math::Exp, &[]),
            ("log", 1) => (Math::Log, &[]),
            ("log2", 1) => (Math::Log2, &[]),
            ("atan", 2) => (Math::Atan2, &[]),
            ("pow", 2) => (Math::Pow, &[]),
            ("min", 2) => (Math::Min, &[1]),
            ("max", 2) => (Math::Max, &[1]),
            ("mod", 2) => (Math::Mod, &[1]),
            ("step", 2) => (Math::Step, &[0]),
            ("mix", 3) => (Math::Mix, &[2]),
            ("clamp", 3) => (Math::Clamp, &[1, 2]),
            ("smoothstep", 3) => (Math::Smoothstep, &[0, 1]),
            _ => return None,
        };
        let strict = |(i, arg): (usize, &Reg)| full(arg) || loose.contains(&i);
        if !args.iter().enumerate().all(strict) {
            return None;
        }
        if let [first, second] = loose
            && args[*first].ty.width != args[*second].ty.width
        {
            return None;
        }
        let whole = whole && matches!(name, "abs" | "sign" | "min" | "max" | "clamp");
        let kind = if whole { Kind::Int } else { Kind::Float };
        Some(Reg {
            slot: graph.math(math, slots, width)?,
            ty: Type { kind, width },
        })
    }

    /// Expands a function whose opening bracket was read. The inner value is empty for
    /// functions that return nothing.
    pub(super) fn invoke(&mut self, name: &str) -> Option<Option<Reg>> {
        let function = self.functions.get(name)?.clone();
        let mut values = Vec::with_capacity(function.params.len());
        let mut targets: Vec<(usize, Target)> = Vec::new();
        for (index, param) in function.params.iter().enumerate() {
            if index > 0 {
                self.expect(",")?;
            }
            if param.pass == Pass::In {
                let value = self.expr(0)?;
                values.push(self.coerce(value, param.ty)?);
                continue;
            }
            let target = self.target()?;
            if target.ty != param.ty {
                let [want, got] = [param.ty, target.ty].map(diagnose::label);
                return self.refuse(format!("Expected {want}, but this is {got}"));
            }
            values.push(if param.pass == Pass::InOut {
                self.load(&target)?
            } else {
                Reg {
                    slot: ZERO,
                    ty: param.ty,
                }
            });
            targets.push((index, target));
        }
        self.expect(")")?;
        self.calls += 1;
        if self.calls > MAX_CALLS {
            return self.refuse_calls();
        }

        let first = self.vars.len();
        let base = replace(&mut self.base, first);
        let scope = replace(&mut self.scope, first);
        for (param, value) in function.params.iter().zip(values) {
            self.declare(param.name, value, false)?;
        }
        let call = replace(&mut self.call, Call::new(function.ret));
        let skipped = self.skipped.take();
        let (rest, mask, depth, exits) = (self.rest, self.mask, self.depth, self.exits);
        self.rest = function.body;
        self.depth = 0;
        self.block()?;
        let outputs: Vec<Reg> = targets
            .iter()
            .map(|(index, _)| self.vars[first + index].reg)
            .collect();
        self.vars.truncate(first);
        (self.rest, self.mask, self.depth, self.exits) = (rest, mask, depth, exits);
        (self.base, self.scope, self.skipped) = (base, scope, skipped);
        self.calls -= 1;
        let call = replace(&mut self.call, call);
        for ((_, target), value) in targets.iter().zip(outputs) {
            self.store(target, value)?;
        }
        let Some(ty) = function.ret else {
            return Some(None);
        };
        // No pixel reached the call, so nothing reads its value.
        let slot = if mask == ZERO { ZERO } else { call.result? };
        Some(Some(Reg { slot, ty }))
    }
}
