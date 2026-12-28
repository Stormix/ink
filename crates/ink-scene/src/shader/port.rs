//! Writes a compiled program as shading language source.
//!
//! The instructions are already free of loops, branches and helper functions, so every
//! language gets the same arithmetic. Where languages disagree about a function, such as
//! `mod` or `pow` of a negative number, the output defines its own to match the canvas.
//!
//! The code expects these names around it: `ink_point`, `ink_size`, `ink_pointer`, `ink_time`,
//! `ink_corner`, one `u_name` for each setting, and `ink_layer` when it reads the layer. It
//! leaves the unmultiplied colour in `ink_result`.

use super::{Input, Math, Op, Program};
use std::collections::{BTreeMap, BTreeSet};

/// Longer expressions get a line of their own.
const INLINE: usize = 56;
const LANES: [char; 4] = ['x', 'y', 'z', 'w'];
/// The slot of the sampler that holds the distance to the outline.
const FIELD: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// GLSL ES 3.00.
    Glsl,
    /// The runtime effects of Skia, which AGSL shares.
    Sksl,
    Metal,
    Hlsl,
}

pub(crate) struct Port {
    /// Functions the body calls, to put before the entry point.
    pub helpers: String,
    pub body: String,
}

/// What the entry point has to supply. Settings that made no difference are left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reads {
    pub layer: bool,
    pub backdrop: bool,
    pub images: bool,
    pub outline: bool,
    pub pointer: bool,
    pub time: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Helper {
    Mod,
    Rem,
    Round,
    Trunc,
    Smoothstep,
    Pow,
    Atan2,
    Inside,
    Field,
}

#[derive(Clone)]
struct Expr {
    text: String,
    /// Needs brackets before a swizzle or beside an operator.
    loose: bool,
}

impl Expr {
    fn tight(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            loose: false,
        }
    }

    fn loose(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            loose: true,
        }
    }

    fn atom(self) -> String {
        if self.loose {
            format!("({})", self.text)
        } else {
            self.text
        }
    }
}

struct Writer<'a> {
    program: &'a Program,
    dialect: Dialect,
    /// The number of lanes each instruction is written with.
    widths: Vec<u8>,
    uses: Vec<usize>,
    made: Vec<Expr>,
    names: usize,
    helpers: BTreeSet<(Helper, u8)>,
    body: String,
}

impl Program {
    pub(crate) fn reads(&self) -> Reads {
        let has = |wanted: Input| self.ops.contains(&Op::Input(wanted));
        Reads {
            layer: self.uses_sampler(0),
            backdrop: self.uses_sampler(1),
            images: (2..FIELD).any(|slot| self.uses_sampler(slot)),
            outline: self.edge,
            pointer: has(Input::Pointer),
            time: has(Input::Time),
        }
    }

    /// The settings the result still depends on, by their place in `controls`.
    pub(crate) fn live(&self) -> Vec<usize> {
        let mut live: Vec<_> = self
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Input(Input::Control(index, _)) => Some(usize::from(*index)),
                _ => None,
            })
            .collect();
        live.sort_unstable();
        live
    }

    /// Why a graphics processor could not repeat the result, when that is known in advance.
    pub(crate) fn unportable(&self) -> Option<&'static str> {
        let widths = widths(self);
        // Lanes past the width of a value hold leftovers.
        let has = |slot: usize, odd: fn(f32) -> bool| match self.ops[slot] {
            Op::Value(bits) => bits[..usize::from(widths[slot])]
                .iter()
                .any(|bits| odd(f32::from_bits(*bits))),
            _ => false,
        };
        self.ops
            .iter()
            .enumerate()
            .find_map(|(index, op)| match op {
                Op::Value(_) if has(index, |value| !value.is_finite()) => {
                    Some("It uses a number that is infinite or undefined")
                }
                Op::Math(Math::Div | Math::Mod | Math::Rem, [_, by, _], _)
                    if has(usize::from(*by), |value| value == 0.) =>
                {
                    Some("It divides by zero")
                }
                _ => None,
            })
    }

    /// Whether noise comes from the last digits of a sine, which differ between processors.
    pub(crate) fn sine_noise(&self) -> bool {
        self.ops.iter().any(|op| {
            let Op::Math(Math::Fract, [of, ..], _) = op else {
                return false;
            };
            let Op::Math(Math::Mul, [a, b, _], _) = self.ops[usize::from(*of)] else {
                return false;
            };
            let sine = |slot: u16| {
                matches!(
                    self.ops[usize::from(slot)],
                    Op::Math(Math::Sin | Math::Cos, ..)
                )
            };
            let large = |slot: u16| match self.ops[usize::from(slot)] {
                Op::Value(bits) => f32::from_bits(bits[0]).abs() >= 1000.,
                _ => false,
            };
            (sine(a) && large(b)) || (sine(b) && large(a))
        })
    }

    pub(crate) fn port(&self, dialect: Dialect) -> Port {
        let widths = widths(self);
        let mut writer = Writer {
            uses: uses(self),
            program: self,
            dialect,
            widths,
            made: Vec::with_capacity(self.ops.len()),
            names: 0,
            helpers: BTreeSet::new(),
            body: String::new(),
        };
        for index in 0..self.ops.len() {
            writer.write(index);
        }
        let result = writer.wide(self.output, 4).text;
        let vec4 = vector(dialect, 4);
        let (low, high) = if dialect == Dialect::Hlsl {
            ("0.0".into(), "1.0".into())
        } else {
            (format!("{vec4}(0.0)"), format!("{vec4}(1.0)"))
        };
        writer.body.push_str(&format!(
            "    {vec4} ink_result = clamp({result}, {low}, {high});\n"
        ));
        Port {
            helpers: helpers(dialect, &writer.helpers),
            body: writer.body,
        }
    }
}

/// Slots that hold one number in every lane, found the same way as while compiling.
fn flat(program: &Program) -> Vec<bool> {
    let mut flat: Vec<bool> = Vec::with_capacity(program.ops.len());
    for op in &program.ops {
        let at = |slot: u16| flat[usize::from(slot)];
        let is = match *op {
            Op::Value(lanes) => lanes == [lanes[0]; 4],
            Op::Input(input) => {
                matches!(input, Input::Time | Input::Edge | Input::Control(_, 1))
            }
            Op::Pack(lanes) => lanes == [lanes[0]; 4],
            Op::Math(_, args, _) => args.into_iter().all(at),
            Op::Select(test, yes, no) => at(test) && at(yes) && at(no),
            Op::Dot(..) => true,
            Op::Size(_) | Op::Sample(..) => false,
        };
        flat.push(is);
    }
    flat
}

fn arity(math: Math) -> usize {
    match math {
        Math::Add
        | Math::Sub
        | Math::Mul
        | Math::Div
        | Math::Rem
        | Math::Mod
        | Math::Min
        | Math::Max
        | Math::Or
        | Math::Step
        | Math::Lt
        | Math::Le
        | Math::Eq
        | Math::Ne
        | Math::Atan2
        | Math::Pow => 2,
        Math::Clamp | Math::Mix | Math::Smoothstep => 3,
        _ => 1,
    }
}

/// How many lanes of each instruction something reads, counted from the output back.
fn widths(program: &Program) -> Vec<u8> {
    let flat = flat(program);
    let mut needed = vec![1u8; program.ops.len()];
    needed[usize::from(program.output)] = 4;
    for index in (0..program.ops.len()).rev() {
        let own = needed[index];
        let mut need = |slot: u16, lanes: u8| {
            let slot = usize::from(slot);
            needed[slot] = needed[slot].max(lanes);
        };
        match program.ops[index] {
            Op::Value(_) | Op::Input(_) | Op::Size(_) => {}
            Op::Pack(lanes) => {
                for (slot, lane) in &lanes[..usize::from(own)] {
                    need(*slot, lane + 1);
                }
            }
            Op::Math(math, args, _) => {
                for slot in &args[..arity(math)] {
                    need(*slot, own);
                }
            }
            Op::Dot(a, b, width) => {
                need(a, width);
                need(b, width);
            }
            Op::Sample(_, at) => need(at, 2),
            Op::Select(test, yes, no) => {
                need(test, 1);
                need(yes, own);
                need(no, own);
            }
        }
    }
    for (index, width) in needed.iter_mut().enumerate() {
        if flat[index] {
            *width = 1;
        } else if matches!(program.ops[index], Op::Sample(..)) {
            *width = 4;
        }
    }
    needed
}

/// How often the text of each instruction would be repeated.
fn uses(program: &Program) -> Vec<usize> {
    let mut uses = vec![0; program.ops.len()];
    uses[usize::from(program.output)] = 1;
    for op in &program.ops {
        let mut add = |slot: u16| uses[usize::from(slot)] += 1;
        match *op {
            Op::Value(_) | Op::Input(_) | Op::Size(_) => {}
            Op::Pack(lanes) => {
                let first = lanes[0].0;
                if lanes.iter().all(|(slot, _)| *slot == first) {
                    add(first);
                } else {
                    lanes.iter().for_each(|(slot, _)| add(*slot));
                }
            }
            Op::Math(math, args, _) => args[..arity(math)].iter().copied().for_each(add),
            Op::Dot(a, b, _) => [a, b].into_iter().for_each(add),
            Op::Sample(_, at) => add(at),
            Op::Select(test, yes, no) => [test, yes, no].into_iter().for_each(add),
        }
    }
    uses
}

fn vector(dialect: Dialect, width: u8) -> String {
    match (dialect, width) {
        (_, 1) => "float".into(),
        (Dialect::Metal | Dialect::Hlsl, _) => format!("float{width}"),
        _ => format!("vec{width}"),
    }
}

fn number(dialect: Dialect, value: f32) -> Expr {
    // Debug output always has a point or an exponent, which every language reads as a float.
    let mut text = format!("{value:?}");
    if dialect == Dialect::Metal {
        text.push('f');
    }
    Expr {
        loose: value.is_sign_negative(),
        text,
    }
}

impl Writer<'_> {
    fn op(&self, slot: u16) -> Op {
        self.program.ops[usize::from(slot)]
    }

    fn vector(&self, width: u8) -> String {
        vector(self.dialect, width)
    }

    /// One lane of an earlier instruction.
    fn lane(&self, slot: u16, lane: u8) -> Expr {
        if let Op::Value(bits) = self.op(slot) {
            return number(self.dialect, f32::from_bits(bits[usize::from(lane)]));
        }
        let made = self.made[usize::from(slot)].clone();
        if self.widths[usize::from(slot)] == 1 {
            return made;
        }
        Expr::tight(format!("{}.{}", made.atom(), LANES[usize::from(lane)]))
    }

    /// The first lanes of an earlier instruction. One number fills them all.
    fn wide(&self, slot: u16, width: u8) -> Expr {
        let own = self.widths[usize::from(slot)];
        if width == 1 {
            return self.lane(slot, 0);
        }
        if let Op::Value(bits) = self.op(slot) {
            let parts = &bits[..usize::from(width)];
            let same = self.dialect != Dialect::Hlsl && parts.iter().all(|bits| *bits == parts[0]);
            let parts: Vec<_> = parts[..if same { 1 } else { parts.len() }]
                .iter()
                .map(|bits| number(self.dialect, f32::from_bits(*bits)).text)
                .collect();
            return Expr::tight(format!("{}({})", self.vector(width), parts.join(", ")));
        }
        let made = self.made[usize::from(slot)].clone();
        if own == width {
            return made;
        }
        if own == 1 {
            if self.dialect == Dialect::Hlsl {
                return Expr::tight(format!("(({})({}))", self.vector(width), made.text));
            }
            return Expr::tight(format!("{}({})", self.vector(width), made.text));
        }
        let suffix: String = LANES[..usize::from(width)].iter().collect();
        Expr::tight(format!("{}.{suffix}", made.atom()))
    }

    /// An operand that may stay one number beside a vector.
    fn beside(&self, slot: u16, width: u8) -> String {
        let one = self.widths[usize::from(slot)] == 1;
        self.wide(slot, if one { 1 } else { width }).atom()
    }

    /// Joins lanes from any instructions, using swizzles for neighbours from the same one.
    fn pack(&self, lanes: &[(u16, u8)]) -> Expr {
        let width = lanes.len() as u8;
        if let [(slot, lane)] = lanes {
            return self.lane(*slot, *lane);
        }
        let mut parts: Vec<String> = Vec::new();
        let mut rest = lanes;
        while let Some((slot, _)) = rest.first().copied() {
            let whole =
                matches!(self.op(slot), Op::Value(_)) || self.widths[usize::from(slot)] == 1;
            let run = if whole {
                1
            } else {
                rest.iter().take_while(|(other, _)| *other == slot).count()
            };
            let (now, later) = rest.split_at(run);
            rest = later;
            if whole {
                parts.push(self.lane(slot, now[0].1).text);
                continue;
            }
            let suffix: String = now
                .iter()
                .map(|(_, lane)| LANES[usize::from(*lane)])
                .collect();
            let made = self.made[usize::from(slot)].clone().atom();
            let identity: String = LANES[..now.len()].iter().collect();
            let own = usize::from(self.widths[usize::from(slot)]);
            parts.push(if own == now.len() && suffix == identity {
                made
            } else {
                format!("{made}.{suffix}")
            });
            if run == lanes.len() {
                return Expr::tight(parts.remove(0));
            }
        }
        Expr::tight(format!("{}({})", self.vector(width), parts.join(", ")))
    }

    fn help(&mut self, helper: Helper, width: u8, args: &[String]) -> Expr {
        self.helpers.insert((helper, width));
        Expr::tight(format!("{}({})", helper.name(), args.join(", ")))
    }

    fn write(&mut self, index: usize) {
        let width = self.widths[index];
        let op = self.program.ops[index];
        let expr = match op {
            Op::Value(_) => Expr::tight(""),
            Op::Input(input) => self.input(input, width),
            Op::Size(slot @ 2..=5) if self.dialect == Dialect::Hlsl => {
                let name = format!("image_size[{}]", slot - 2);
                let lanes = &"xyzw"[..usize::from(width)];
                Expr::tight(format!("{name}.{lanes}"))
            }
            Op::Size(_) => match width {
                1 => Expr::tight("ink_size.x"),
                2 => Expr::tight("ink_size"),
                _ => {
                    let rest = ", 0.0".repeat(usize::from(width) - 2);
                    Expr::tight(format!("{}(ink_size{rest})", self.vector(width)))
                }
            },
            Op::Pack(lanes) => self.pack(&lanes[..usize::from(width)]),
            Op::Math(math, args, _) => self.math(math, args, width),
            // Metal has no `dot` of single numbers.
            Op::Dot(a, b, 1) => Expr::loose(format!(
                "{} * {}",
                self.lane(a, 0).atom(),
                self.lane(b, 0).atom()
            )),
            Op::Dot(a, b, lanes) => Expr::tight(format!(
                "dot({}, {})",
                self.wide(a, lanes).text,
                self.wide(b, lanes).text
            )),
            Op::Sample(slot @ 2..=5, at) if self.dialect == Dialect::Hlsl => {
                let at = self.wide(at, 2).text;
                Expr::tight(format!("image_at(image{}, {at})", slot - 2))
            }
            Op::Sample(FIELD, at) => {
                let at = self.wide(at, 2).text;
                self.helpers.insert((Helper::Inside, 1));
                self.help(
                    Helper::Field,
                    1,
                    &[at, "ink_size".into(), "ink_corner".into()],
                )
            }
            Op::Sample(1, at) => {
                let at = self.wide(at, 2).text;
                Expr::tight(match self.dialect {
                    Dialect::Metal => format!("ink_backdrop(ink_background, {at})"),
                    _ => format!("ink_backdrop({at})"),
                })
            }
            Op::Sample(_, at) => {
                let at = self.wide(at, 2).text;
                Expr::tight(match self.dialect {
                    Dialect::Metal => format!("ink_layer(layer, ink_size, {at})"),
                    _ => format!("ink_layer({at})"),
                })
            }
            Op::Select(test, yes, no) => Expr::loose(format!(
                "{} != 0.0 ? {} : {}",
                self.lane(test, 0).atom(),
                self.wide(yes, width).atom(),
                self.wide(no, width).atom()
            )),
        };
        let inline = match op {
            Op::Sample(..) | Op::Input(Input::Edge) => false,
            Op::Value(_) | Op::Input(_) | Op::Size(_) => true,
            _ => self.uses[index] < 2 && expr.text.len() <= INLINE,
        };
        if inline {
            self.made.push(expr);
            return;
        }
        let name = format!("v{}", self.names);
        self.names += 1;
        let kind = self.vector(width);
        self.body
            .push_str(&format!("    {kind} {name} = {};\n", expr.text));
        self.made.push(Expr::tight(name));
    }

    fn input(&mut self, input: Input, width: u8) -> Expr {
        let (name, own, rest) = match input {
            Input::Coord => ("ink_point".into(), 2, ["0.0", "1.0"]),
            Input::Size => ("ink_size".into(), 2, ["1.0", "0.0"]),
            Input::Pointer => ("ink_pointer".into(), 2, ["0.0", "0.0"]),
            Input::Uv => ("(ink_point / ink_size)".into(), 2, ["0.0", "0.0"]),
            Input::Time => return Expr::tight("ink_time"),
            Input::Edge => {
                let args = ["ink_point", "ink_size", "ink_corner"].map(String::from);
                return self.help(Helper::Inside, 1, &args);
            }
            Input::Control(index, lanes) => {
                let name = &self.program.controls[usize::from(index)].name;
                (uniform(name), lanes, ["0.0", "0.0"])
            }
        };
        if own == 1 || own == width {
            return Expr::tight(name);
        }
        if width < own {
            let suffix: String = LANES[..usize::from(width)].iter().collect();
            return Expr::tight(format!("{name}.{suffix}"));
        }
        let rest = rest[..usize::from(width - own).min(2)].join(", ");
        Expr::tight(format!("{}({name}, {rest})", self.vector(width)))
    }

    fn math(&mut self, math: Math, args: [u16; 3], width: u8) -> Expr {
        let [a, b, _] = args;
        let sign = match math {
            Math::Add => Some("+"),
            Math::Sub => Some("-"),
            Math::Mul => Some("*"),
            Math::Div => Some("/"),
            _ => None,
        };
        if let Some(sign) = sign {
            let (a, b) = (self.beside(a, width), self.beside(b, width));
            return Expr::loose(format!("{a} {sign} {b}"));
        }
        let test = match math {
            Math::Lt => Some("<"),
            Math::Le => Some("<="),
            Math::Eq => Some("=="),
            Math::Ne => Some("!="),
            _ => None,
        };
        if let Some(test) = test {
            let (a, b) = (self.lane(a, 0).atom(), self.lane(b, 0).atom());
            return Expr::tight(format!("float({a} {test} {b})"));
        }
        let args: Vec<_> = args[..arity(math)]
            .iter()
            .map(|slot| self.wide(*slot, width).text)
            .collect();
        let name = match math {
            Math::Mod => return self.help(Helper::Mod, width, &args),
            Math::Rem => return self.help(Helper::Rem, width, &args),
            Math::Round => return self.help(Helper::Round, width, &args),
            Math::Trunc => return self.help(Helper::Trunc, width, &args),
            Math::Smoothstep => return self.help(Helper::Smoothstep, width, &args),
            Math::Pow => return self.help(Helper::Pow, width, &args),
            Math::Atan2 => return self.help(Helper::Atan2, width, &args),
            Math::Clamp => {
                return Expr::tight(format!("min(max({}, {}), {})", args[0], args[1], args[2]));
            }
            Math::Min => "min",
            Math::Max | Math::Or => "max",
            Math::Step => "step",
            Math::Mix if self.dialect == Dialect::Hlsl => "lerp",
            Math::Mix => "mix",
            Math::Abs => "abs",
            Math::Sign => "sign",
            Math::Floor => "floor",
            Math::Ceil => "ceil",
            Math::Fract if self.dialect == Dialect::Hlsl => "frac",
            Math::Fract => "fract",
            Math::Sqrt => "sqrt",
            Math::Sin => "sin",
            Math::Cos => "cos",
            Math::Tan => "tan",
            Math::Asin => "asin",
            Math::Acos => "acos",
            Math::Atan => "atan",
            Math::Exp => "exp",
            Math::Log => "log",
            Math::Log2 => "log2",
            Math::Add | Math::Sub | Math::Mul | Math::Div => unreachable!("written above"),
            Math::Lt | Math::Le | Math::Eq | Math::Ne => unreachable!("written above"),
        };
        Expr::tight(format!("{name}({})", args.join(", ")))
    }
}

/// The name of a setting in the generated code. The prefix keeps it clear of keywords, and
/// GLSL reserves names with two underscores in a row.
pub(crate) fn uniform(name: &str) -> String {
    let mut out = String::from("u_");
    for c in name.chars() {
        if c != '_' || !out.ends_with('_') {
            out.push(c);
        }
    }
    out
}

impl Helper {
    fn name(self) -> &'static str {
        match self {
            Self::Mod => "ink_mod",
            Self::Rem => "ink_rem",
            Self::Round => "ink_round",
            Self::Trunc => "ink_trunc",
            Self::Smoothstep => "ink_smoothstep",
            Self::Pow => "ink_pow",
            Self::Atan2 => "ink_atan",
            Self::Inside => "ink_inside",
            Self::Field => "ink_field",
        }
    }

    fn args(self) -> usize {
        match self {
            Self::Round | Self::Trunc => 1,
            Self::Smoothstep => 3,
            _ => 2,
        }
    }

    fn source(self) -> &'static str {
        match self {
            Self::Mod => "float ink_mod(float a, float b) {\n    return a - b * floor(a / b);\n}\n",
            Self::Rem => {
                "float ink_rem(float a, float b) {\n    float turns = a / b;\n    return a - b * sign(turns) * floor(abs(turns));\n}\n"
            }
            Self::Round => {
                "float ink_round(float a) {\n    return sign(a) * floor(abs(a) + 0.5);\n}\n"
            }
            Self::Trunc => "float ink_trunc(float a) {\n    return sign(a) * floor(abs(a));\n}\n",
            Self::Smoothstep => {
                "float ink_smoothstep(float a, float b, float c) {\n    if (a == b) {\n        return c > a ? 1.0 : 0.0;\n    }\n    float t = min(max((c - a) / (b - a), 0.0), 1.0);\n    return t * t * (3.0 - 2.0 * t);\n}\n"
            }
            Self::Pow => {
                "float ink_pow(float a, float b) {\n    if (a > 0.0) {\n        return pow(a, b);\n    }\n    if (a == 0.0) {\n        return b == 0.0 ? 1.0 : 0.0;\n    }\n    if (floor(b) != b) {\n        return 0.0;\n    }\n    float size = pow(-a, b);\n    return floor(b * 0.5) * 2.0 == b ? size : -size;\n}\n"
            }
            Self::Atan2 => {
                "float ink_atan(float a, float b) {\n    if (a == 0.0 && b == 0.0) {\n        return 0.0;\n    }\n    return atan(a, b);\n}\n"
            }
            Self::Inside => {
                "// The distance inside a rounded box, zero outside it.\nfloat ink_inside(vec2 at, vec2 size, float corner) {\n    float radius = min(corner, 0.5 * min(size.x, size.y));\n    vec2 away = abs(at - 0.5 * size) - 0.5 * size + radius;\n    float outer = length(max(away, vec2(0.0)));\n    return max(radius - outer - min(max(away.x, away.y), 0.0), 0.0);\n}\n"
            }
            Self::Field => {
                "// That distance, and the way in from the nearest edge.\nvec4 ink_field(vec2 uv, vec2 size, float corner) {\n    vec2 at = clamp(uv, vec2(0.0), vec2(1.0)) * size;\n    float across = ink_inside(at + vec2(1.0, 0.0), size, corner)\n        - ink_inside(at - vec2(1.0, 0.0), size, corner);\n    float up = ink_inside(at + vec2(0.0, 1.0), size, corner)\n        - ink_inside(at - vec2(0.0, 1.0), size, corner);\n    float reach = length(vec2(across, up));\n    vec2 way = reach > 0.0001 ? vec2(across, up) / reach : vec2(0.0);\n    return vec4(ink_inside(at, size, corner), way, 1.0);\n}\n"
            }
        }
    }
}

/// Every helper is written for one number, and repeated by lane for vectors.
fn helpers(dialect: Dialect, used: &BTreeSet<(Helper, u8)>) -> String {
    let mut widths: BTreeMap<Helper, BTreeSet<u8>> = BTreeMap::new();
    for (helper, width) in used {
        widths.entry(*helper).or_default().insert(*width);
    }
    let mut out = String::new();
    for (helper, widths) in widths {
        out.push_str(&translate(dialect, helper.source()));
        out.push('\n');
        for width in widths.iter().filter(|width| **width > 1) {
            let ty = vector(dialect, *width);
            let names = &["a", "b", "c"][..helper.args()];
            let params: Vec<_> = names.iter().map(|name| format!("{ty} {name}")).collect();
            let lanes: Vec<_> = LANES[..usize::from(*width)]
                .iter()
                .map(|lane| {
                    let args: Vec<_> = names.iter().map(|name| format!("{name}.{lane}")).collect();
                    format!("{}({})", helper.name(), args.join(", "))
                })
                .collect();
            let start = if dialect == Dialect::Metal {
                "static "
            } else {
                ""
            };
            out.push_str(&format!(
                "{start}{ty} {}({}) {{\n    return {ty}({});\n}}\n\n",
                helper.name(),
                params.join(", "),
                lanes.join(", ")
            ));
        }
    }
    out
}

/// Turns the GLSL above and in the entry points into the dialect.
pub(crate) fn translate(dialect: Dialect, glsl: &str) -> String {
    if dialect == Dialect::Hlsl {
        return glsl.replace("atan(a, b)", "atan2(a, b)");
    }
    if dialect != Dialect::Metal {
        return glsl.into();
    }
    let mut out = glsl.replace("atan(a, b)", "atan2(a, b)");
    for width in 2..=4 {
        out = out.replace(&format!("vec{width}"), &format!("float{width}"));
    }
    // Only definitions start at the margin.
    let lines = out.lines().map(|line| {
        if line.starts_with("float") {
            format!("static {line}\n")
        } else {
            format!("{line}\n")
        }
    });
    lines.collect()
}
