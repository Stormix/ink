//! Reads GLSL and runs its control flow once, leaving only per-pixel instructions.
//!
//! Function calls are expanded in place and loops repeat their tokens. A condition that
//! differs between pixels never jumps. It narrows `mask`, and writes keep the old value
//! where the mask is zero.

mod diagnose;
mod expr;

use super::{
    Control, Input, Math, Op, Program,
    graph::{Graph, ONE, ZERO},
    lex,
};
pub use diagnose::Fault;
use serde_json::Value;
use std::{array::from_fn, collections::HashMap, mem::replace, rc::Rc};

/// Tokens read in total. A token counts again in each call and loop turn.
const MAX_READS: usize = 64 * 1024;
const MAX_NESTING: usize = 64;
const MAX_DEPTH: usize = 24;
const MAX_CALLS: usize = 8;
const MAX_TURNS: usize = 256;
const MAX_VARS: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Float,
    Int,
    Bool,
    /// A `mat2`, stored as two columns.
    Mat,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Type {
    kind: Kind,
    width: u8,
}

const BOOL: Type = Type {
    kind: Kind::Bool,
    width: 1,
};
const INT: Type = Type {
    kind: Kind::Int,
    width: 1,
};

const fn float(width: u8) -> Type {
    Type {
        kind: Kind::Float,
        width,
    }
}

#[derive(Clone, Copy)]
struct Reg {
    slot: u16,
    ty: Type,
}

struct Var<'a> {
    name: &'a str,
    reg: Reg,
    constant: bool,
    /// The pixels that could reach this variable when it was declared.
    mask: u16,
}

/// Somewhere to write: a variable or some of its lanes.
struct Target {
    index: usize,
    lanes: Option<[u8; 4]>,
    ty: Type,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    In,
    Out,
    InOut,
}

struct Param<'a> {
    name: &'a str,
    ty: Type,
    pass: Pass,
}

struct Function<'a> {
    ret: Option<Type>,
    params: Vec<Param<'a>>,
    body: &'a [&'a str],
}

/// The function being expanded.
struct Call {
    ret: Option<Type>,
    result: Option<u16>,
    returned: u16,
}

impl Call {
    fn new(ret: Option<Type>) -> Self {
        Self {
            ret,
            result: None,
            returned: ZERO,
        }
    }
}

struct Parser<'a> {
    rest: &'a [&'a str],
    reads: usize,
    nesting: usize,
    depth: usize,
    calls: usize,
    uniforms: Option<&'a Value>,
    /// Settings to keep adjustable, and the ones the program has read so far.
    live: &'a [String],
    controls: Vec<Control>,
    globals: HashMap<&'a str, Reg>,
    declared: HashMap<&'a str, Type>,
    inputs: HashMap<&'a str, (Input, u8)>,
    samplers: HashMap<&'a str, u8>,
    defaults: HashMap<&'a str, Value>,
    functions: HashMap<&'a str, Rc<Function<'a>>>,
    vars: Vec<Var<'a>>,
    /// First variable of the current function and of the current block.
    base: usize,
    scope: usize,
    mask: u16,
    call: Call,
    /// Pixels waiting for the next turn after `continue`, inside a loop.
    skipped: Option<u16>,
    /// Counts `break` and `return`, to notice when a loop turn had neither.
    exits: usize,
    written: bool,
    graph: Graph,
    /// The token read last, the one `expect` missed and the reason given by `refuse`.
    last: &'a str,
    wanted: Option<&'static str>,
    problem: Option<String>,
}

pub(super) fn compile(
    code: &str,
    shader: &ink_model::Shader,
    live: &[String],
) -> Result<Program, Fault> {
    let mut at = code;
    let tokens = lex::tokens(code, &mut at).ok_or_else(|| diagnose::unread(code, at))?;
    let mut parser = Parser {
        rest: &tokens,
        reads: 0,
        nesting: 0,
        depth: 0,
        calls: 0,
        uniforms: shader.pen_ref().get("uniforms"),
        live,
        controls: Vec::new(),
        globals: HashMap::new(),
        declared: HashMap::new(),
        inputs: HashMap::new(),
        samplers: HashMap::new(),
        defaults: HashMap::new(),
        functions: HashMap::new(),
        vars: Vec::new(),
        base: 0,
        scope: 0,
        mask: ONE,
        call: Call::new(None),
        skipped: None,
        exits: 0,
        written: false,
        graph: Graph::new(),
        last: "",
        wanted: None,
        problem: None,
    };
    for (index, name) in shader.image_uniforms.iter().take(4).enumerate() {
        parser.samplers.insert(name, 2 + index as u8);
    }
    parser.annotations(code);
    parser.program().ok_or_else(|| parser.fault(code))
}

fn ty(name: &str) -> Option<Type> {
    let (kind, width) = match name {
        "float" => (Kind::Float, 1),
        "vec2" => (Kind::Float, 2),
        "vec3" => (Kind::Float, 3),
        "vec4" => (Kind::Float, 4),
        "int" => (Kind::Int, 1),
        "ivec2" => (Kind::Int, 2),
        "ivec3" => (Kind::Int, 3),
        "ivec4" => (Kind::Int, 4),
        "bool" => (Kind::Bool, 1),
        "mat2" => (Kind::Mat, 4),
        _ => return None,
    };
    Some(Type { kind, width })
}

fn input(name: &str) -> Option<(Input, u8)> {
    Some(match name {
        "gl_FragCoord" => (Input::Coord, 4),
        "vUv" => (Input::Uv, 2),
        "iResolution" => (Input::Size, 3),
        "uResolution" => (Input::Size, 2),
        "iMouse" => (Input::Pointer, 4),
        "uPointer" => (Input::Pointer, 2),
        "iTime" | "uTime" => (Input::Time, 1),
        "uEdge" => (Input::Edge, 1),
        _ => return None,
    })
}

fn sampler(name: &str) -> Option<u8> {
    [
        "uLayer",
        "uBackdrop",
        "iChannel0",
        "iChannel1",
        "iChannel2",
        "iChannel3",
    ]
    .iter()
    .position(|n| *n == name)
    .map(|index| index as u8)
}

/// Reads a suffix such as `xy` or `bgr`.
fn lanes(suffix: &str, width: u8) -> Option<[u8; 4]> {
    if suffix.len() > 4 {
        return None;
    }
    let alphabet = ["xyzw", "rgba", "stpq"]
        .into_iter()
        .find(|set| suffix.chars().all(|c| set.contains(c)))?;
    let mut out = [0; 4];
    for (lane, c) in out.iter_mut().zip(suffix.chars()) {
        *lane = alphabet.find(c)? as u8;
        if *lane >= width {
            return None;
        }
    }
    Some(out)
}

fn widens(from: Type, to: Type) -> bool {
    from == to || (from.kind == Kind::Int && to == float(from.width))
}

impl<'a> Parser<'a> {
    fn program(&mut self) -> Option<Program> {
        let mut output = None;
        while self.peek().is_some() {
            self.item(&mut output)?;
        }
        self.main(output)
    }

    fn annotations(&mut self, code: &'a str) {
        for part in code.split("/**").skip(1) {
            let Some((comment, rest)) = part.split_once("*/") else {
                continue;
            };
            let Some((decl, _)) = rest.trim_start().split_once(';') else {
                continue;
            };
            let mut words = decl.split_ascii_whitespace();
            if words.next() != Some("uniform") {
                continue;
            }
            let Some(name) = words.next_back() else {
                continue;
            };
            for line in comment.lines() {
                let mut fields = line.trim().trim_start_matches('*').split_ascii_whitespace();
                match fields.next() {
                    Some("@resolution") => {
                        self.inputs.insert(name, (Input::Size, 2));
                    }
                    Some("@mouse") => {
                        self.inputs.insert(name, (Input::Pointer, 2));
                    }
                    Some("@time") => {
                        self.inputs.insert(name, (Input::Time, 1));
                    }
                    Some("@content") => {
                        self.samplers.insert(name, 0);
                    }
                    Some("@background" | "@backdrop") => {
                        self.samplers.insert(name, 1);
                    }
                    Some("@sdf") => {
                        self.samplers.insert(name, 6);
                    }
                    Some("@default") => {
                        let raw = fields.collect::<String>();
                        if raw.starts_with('#') {
                            self.defaults.insert(name, Value::String(raw));
                        } else if let Ok(values) = raw
                            .split(',')
                            .map(str::parse::<f64>)
                            .collect::<Result<Vec<_>, _>>()
                        {
                            self.defaults.insert(name, values.into());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn input(&self, name: &str) -> Option<(Input, u8)> {
        self.inputs.get(name).copied().or_else(|| input(name))
    }

    fn sampler(&self, name: &str) -> Option<u8> {
        self.samplers.get(name).copied().or_else(|| sampler(name))
    }

    fn peek(&self) -> Option<&'a str> {
        self.rest.first().copied()
    }

    fn next(&mut self) -> Option<&'a str> {
        let (token, rest) = self.rest.split_first()?;
        self.last = token;
        self.reads += 1;
        if self.reads > MAX_READS {
            return None;
        }
        self.rest = rest;
        Some(token)
    }

    fn eat(&mut self, token: &str) -> bool {
        self.peek() == Some(token) && self.next().is_some()
    }

    fn expect(&mut self, token: &'static str) -> Option<()> {
        if self.eat(token) {
            return Some(());
        }
        self.wanted = Some(token);
        None
    }

    fn name(&mut self) -> Option<&'a str> {
        self.next().filter(|name| lex::identifier(name))
    }

    fn precision(&mut self) -> bool {
        self.eat("highp") || self.eat("mediump") || self.eat("lowp")
    }

    fn ty(&mut self) -> Option<Type> {
        self.precision();
        ty(self.next()?)
    }

    /// Skips to the bracket matching one already read.
    fn close(&mut self, open: &str, close: &str) -> Option<()> {
        let mut depth = 1;
        while depth > 0 {
            let token = self.next()?;
            if token == open {
                depth += 1;
            } else if token == close {
                depth -= 1;
            }
        }
        Some(())
    }

    fn item(&mut self, output: &mut Option<&'a str>) -> Option<()> {
        match self.peek()? {
            "precision" => {
                self.next()?;
                self.precision().then_some(())?;
                self.name()?;
            }
            "uniform" => {
                self.next()?;
                self.uniform()?;
            }
            "varying" | "in" => {
                self.next()?;
                self.precision();
                self.expect("vec2")?;
                self.expect("vUv")?;
            }
            "out" if output.is_none() => {
                self.next()?;
                (self.ty()? == float(4)).then_some(())?;
                *output = Some(self.name()?);
            }
            "const" => {
                self.declaration()?;
                for var in std::mem::take(&mut self.vars) {
                    if self.globals.insert(var.name, var.reg).is_some() {
                        return None;
                    }
                }
                return Some(());
            }
            _ => return self.function(),
        }
        self.expect(";")
    }

    fn uniform(&mut self) -> Option<()> {
        self.precision();
        if self.eat("sampler2D") {
            let name = self.name()?;
            if self
                .uniforms
                .and_then(|v| v.get(name))
                .and_then(Value::as_str)
                == Some("pencil:object")
            {
                self.samplers.insert(name, 0);
            }
            if self.sampler(name).is_none() {
                return self.refuse_sampler(name);
            }
            return Some(());
        }
        let ty = self.ty()?;
        let name = self.name()?;
        let fits = self.input(name).is_none_or(|(_, n)| ty == float(n));
        let new = self.declared.insert(name, ty).is_none();
        (fits && new && ty.kind != Kind::Mat).then_some(())
    }

    fn function(&mut self) -> Option<()> {
        let ret = if self.eat("void") {
            None
        } else {
            Some(self.ty()?)
        };
        let name = self.name()?;
        self.expect("(")?;
        let mut params = Vec::new();
        if self.eat("void") {
            self.expect(")")?;
        } else if !self.eat(")") {
            loop {
                self.eat("const");
                let pass = if self.eat("inout") {
                    Pass::InOut
                } else if self.eat("out") {
                    Pass::Out
                } else {
                    self.eat("in");
                    Pass::In
                };
                let ty = self.ty()?;
                let name = self.name()?;
                params.push(Param { name, ty, pass });
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        if self.eat(";") {
            return Some(());
        }
        self.expect("{")?;
        let body = self.rest;
        self.close("{", "}")?;
        let function = Function { ret, params, body };
        // Overloads would need matching by type, so a second definition is refused.
        if self.functions.insert(name, Rc::new(function)).is_some() {
            return self.refuse(format!("“{name}” is defined twice"));
        }
        Some(())
    }

    fn main(&mut self, output: Option<&'a str>) -> Option<Program> {
        let zero = Reg {
            slot: ZERO,
            ty: float(4),
        };
        let main = if let Some(main) = self.functions.get("main").cloned() {
            main.params.is_empty().then_some(())?;
            self.declare(output.unwrap_or("gl_FragColor"), zero, false)?;
            main
        } else {
            let main = self.functions.get("mainImage").cloned()?;
            const SHAPE: &str = "mainImage needs (out vec4 color, in vec2 point)";
            let [color, coord] = main.params.as_slice() else {
                return self.refuse(SHAPE);
            };
            if (color.ty, color.pass) != (float(4), Pass::Out)
                || (coord.ty, coord.pass) != (float(2), Pass::In)
            {
                return self.refuse(SHAPE);
            }
            let slot = self.graph.emit(Op::Input(Input::Coord))?;
            self.declare(color.name, zero, false)?;
            self.declare(coord.name, Reg { slot, ty: float(2) }, false)?;
            main
        };
        if main.ret.is_some() {
            return None;
        }
        self.rest = main.body;
        self.block()?;
        if !self.written {
            return self.refuse("The program never sets its output colour");
        }
        let mut program = self.graph.finish(self.vars[0].reg.slot);
        program.controls = std::mem::take(&mut self.controls);
        Some(program)
    }

    fn declare(&mut self, name: &'a str, reg: Reg, constant: bool) -> Option<()> {
        if self.vars.len() >= MAX_VARS || self.vars[self.scope..].iter().any(|v| v.name == name) {
            return None;
        }
        self.vars.push(Var {
            name,
            reg,
            constant,
            mask: self.mask,
        });
        Some(())
    }

    /// Runs the rest of a block whose opening brace was read.
    fn block(&mut self) -> Option<()> {
        let outer = replace(&mut self.scope, self.vars.len());
        while !self.eat("}") {
            if self.mask == ZERO {
                self.close("{", "}")?;
                break;
            }
            self.statement()?;
        }
        self.vars.truncate(self.scope);
        self.scope = outer;
        Some(())
    }

    /// Runs the body of a branch or loop in its own scope.
    fn body(&mut self) -> Option<()> {
        let outer = replace(&mut self.scope, self.vars.len());
        self.statement()?;
        self.vars.truncate(self.scope);
        self.scope = outer;
        Some(())
    }

    /// Passes over one statement without running it.
    fn skip(&mut self) -> Option<()> {
        loop {
            match self.next()? {
                "{" => return self.close("{", "}"),
                "for" => {
                    self.expect("(")?;
                    self.close("(", ")")?;
                }
                "if" => {
                    self.expect("(")?;
                    self.close("(", ")")?;
                    self.nesting += 1;
                    if self.nesting > MAX_NESTING {
                        return None;
                    }
                    self.skip()?;
                    self.nesting -= 1;
                    if !self.eat("else") {
                        return Some(());
                    }
                }
                ";" => return Some(()),
                _ => {
                    while self.next()? != ";" {}
                    return Some(());
                }
            }
        }
    }

    fn statement(&mut self) -> Option<()> {
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            return None;
        }
        match self.peek()? {
            "{" => {
                self.next()?;
                self.block()?;
            }
            ";" => {
                self.next()?;
            }
            "if" => {
                self.next()?;
                self.branch()?;
            }
            "for" => {
                self.next()?;
                self.repeat()?;
            }
            "return" => {
                self.next()?;
                self.finish()?;
            }
            "continue" => {
                self.next()?;
                self.expect(";")?;
                self.skipped = Some(self.graph.or(self.skipped?, self.mask)?);
                self.mask = ZERO;
            }
            "break" => {
                self.next()?;
                self.expect(";")?;
                self.skipped?;
                self.exits += 1;
                self.mask = ZERO;
            }
            _ if self.declares() => self.declaration()?,
            _ => {
                self.simple()?;
                self.expect(";")?;
            }
        }
        self.nesting -= 1;
        Some(())
    }

    fn finish(&mut self) -> Option<()> {
        if let Some(ty) = self.call.ret {
            let value = self.expr(0)?;
            let value = self.coerce(value, ty)?.slot;
            self.call.result = Some(match self.call.result {
                Some(earlier) => self.graph.select(self.mask, value, earlier)?,
                None => value,
            });
        }
        self.expect(";")?;
        self.call.returned = self.graph.or(self.call.returned, self.mask)?;
        self.exits += 1;
        self.mask = ZERO;
        Some(())
    }

    fn condition(&mut self) -> Option<u16> {
        let test = self.expr(0)?;
        (test.ty == BOOL).then_some(test.slot)
    }

    fn branch(&mut self) -> Option<()> {
        self.expect("(")?;
        let test = self.condition()?;
        self.expect(")")?;
        if let Some([yes, ..]) = self.graph.constant(test) {
            if yes != 0. {
                self.body()?;
                if self.eat("else") {
                    self.skip()?;
                }
            } else {
                self.skip()?;
                if self.eat("else") {
                    self.body()?;
                }
            }
            return Some(());
        }
        let outer = self.mask;
        let yes = self.graph.and(outer, test)?;
        let no = self.graph.not(test)?;
        let no = self.graph.and(outer, no)?;
        self.mask = yes;
        self.body()?;
        let after_yes = replace(&mut self.mask, no);
        if self.eat("else") {
            self.body()?;
        }
        self.mask = if (after_yes, self.mask) == (yes, no) {
            outer
        } else {
            self.graph.or(after_yes, self.mask)?
        };
        Some(())
    }

    /// Repeats a `for` body. The loop must end by itself while compiling.
    fn repeat(&mut self) -> Option<()> {
        self.expect("(")?;
        let first = self.vars.len();
        let scope = replace(&mut self.scope, first);
        if self.declares() {
            self.declaration()?;
        } else if !self.eat(";") {
            self.simple()?;
            self.expect(";")?;
        }
        let header = self.vars.len();
        let test = self.rest;
        while self.next()? != ";" {}
        let step = self.rest;
        self.close("(", ")")?;
        let body = self.rest;
        self.skip()?;
        let after = self.rest;

        let (entry, returned) = (self.mask, self.call.returned);
        let outer = self.skipped;
        let mut turns = 0;
        loop {
            self.rest = test;
            if !self.eat(";") {
                let test = self.condition()?;
                self.expect(";")?;
                self.mask = self.graph.and(self.mask, test)?;
            }
            if self.mask == ZERO {
                break;
            }
            turns += 1;
            if turns > MAX_TURNS {
                return self.refuse_loop();
            }
            let (start, exits) = (self.mask, self.exits);
            self.skipped = Some(ZERO);
            self.rest = body;
            self.body()?;
            self.mask = if self.exits == exits {
                start
            } else {
                self.graph.or(self.mask, self.skipped?)?
            };
            if self.mask == ZERO {
                break;
            }
            // Pixels that left cannot see the loop variable, so it can stay a constant.
            for var in &mut self.vars[first..header] {
                var.mask = self.mask;
            }
            self.rest = step;
            if !self.eat(")") {
                loop {
                    self.simple()?;
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
            }
        }
        self.mask = if self.call.returned == returned {
            entry
        } else {
            let stayed = self.graph.not(self.call.returned)?;
            self.graph.and(entry, stayed)?
        };
        self.skipped = outer;
        self.rest = after;
        self.vars.truncate(first);
        self.scope = scope;
        Some(())
    }

    fn declares(&self) -> bool {
        self.peek()
            .is_some_and(|t| matches!(t, "const" | "highp" | "mediump" | "lowp") || ty(t).is_some())
    }

    fn declaration(&mut self) -> Option<()> {
        let constant = self.eat("const");
        let ty = self.ty()?;
        loop {
            let name = self.name()?;
            let value = if self.eat("=") {
                let value = self.expr(0)?;
                self.coerce(value, ty)?
            } else if constant {
                return None;
            } else {
                Reg { slot: ZERO, ty }
            };
            self.declare(name, value, constant)?;
            if !self.eat(",") {
                return self.expect(";");
            }
        }
    }

    /// An assignment, increment or call, without its semicolon.
    fn simple(&mut self) -> Option<()> {
        if let Some(op @ ("++" | "--")) = self.peek() {
            self.next()?;
            let target = self.target()?;
            return self.increment(&target, op);
        }
        if let [name, "(", ..] = self.rest
            && self.functions.contains_key(name)
        {
            self.rest = &self.rest[2..];
            return self.invoke(name).map(|_| ());
        }
        let target = self.target()?;
        let op = self.next()?;
        let value = match op {
            "++" | "--" => return self.increment(&target, op),
            "=" => self.expr(0)?,
            "+=" | "-=" | "*=" | "/=" => {
                let old = self.load(&target)?;
                let value = self.expr(0)?;
                self.arith(&op[..1], old, value)?
            }
            _ => return None,
        };
        self.store(&target, value)
    }

    fn increment(&mut self, target: &Target, op: &str) -> Option<()> {
        let old = self.load(target)?;
        let value = self.arith(&op[..1], old, Reg { slot: ONE, ty: INT })?;
        self.store(target, value)
    }

    fn find(&self, name: &str) -> Option<usize> {
        let at = self.vars[self.base..]
            .iter()
            .rposition(|v| v.name == name)?;
        Some(self.base + at)
    }

    fn target(&mut self) -> Option<Target> {
        let name = self.name()?;
        let Some(index) = self.find(name).filter(|i| !self.vars[*i].constant) else {
            return self.refuse_target(name);
        };
        let var = &self.vars[index];
        let ty = var.reg.ty;
        if !self.eat(".") {
            return Some(Target {
                index,
                lanes: None,
                ty,
            });
        }
        let suffix = self.name()?;
        let picked = lanes(suffix, ty.width)?;
        let repeats = (1..suffix.len()).any(|i| picked[..i].contains(&picked[i]));
        if repeats || ty.kind == Kind::Mat {
            return None;
        }
        Some(Target {
            index,
            lanes: Some(picked),
            ty: Type {
                width: suffix.len() as u8,
                ..ty
            },
        })
    }

    fn load(&mut self, target: &Target) -> Option<Reg> {
        let reg = self.vars[target.index].reg;
        match target.lanes {
            Some(lanes) => self.pick(reg, &lanes[..usize::from(target.ty.width)]),
            None => Some(reg),
        }
    }

    fn store(&mut self, target: &Target, value: Reg) -> Option<()> {
        let mut slot = self.coerce(value, target.ty)?.slot;
        let Var { reg, mask, .. } = self.vars[target.index];
        if let Some(lanes) = target.lanes {
            let mut all: [(u16, u8); 4] = from_fn(|i| (reg.slot, i as u8));
            for i in 0..target.ty.width {
                all[usize::from(lanes[usize::from(i)])] = (slot, i);
            }
            slot = self.graph.pack(&all[..usize::from(reg.ty.width)])?;
        }
        if self.mask != mask {
            slot = self.graph.select(self.mask, slot, reg.slot)?;
        }
        self.vars[target.index].reg.slot = slot;
        self.written |= target.index == 0 && self.base == 0;
        Some(())
    }

    fn coerce(&mut self, reg: Reg, ty: Type) -> Option<Reg> {
        if !widens(reg.ty, ty) {
            let [want, got] = [ty, reg.ty].map(diagnose::label);
            return self.refuse(format!("Expected {want}, but this is {got}"));
        }
        Some(Reg { ty, ..reg })
    }

    fn variable(&mut self, name: &'a str) -> Option<Reg> {
        if let Some(index) = self.find(name) {
            return Some(self.vars[index].reg);
        }
        if let Some(reg) = self.globals.get(name) {
            return Some(*reg);
        }
        let reg = if let Some((input, width)) = self.input(name) {
            Reg {
                slot: self.graph.emit(Op::Input(input))?,
                ty: float(width),
            }
        } else if let Some(reg) = self.setting(name) {
            self.keep_live(name, reg)?
        } else {
            return self.refuse_setting(name);
        };
        self.globals.insert(name, reg);
        Some(reg)
    }

    /// Replaces the value of a setting with something exported code can change.
    fn keep_live(&mut self, name: &str, reg: Reg) -> Option<Reg> {
        if !self.live.iter().any(|live| live == name) {
            return Some(reg);
        }
        let width = reg.ty.width;
        let control = Control {
            name: name.into(),
            width,
            value: self.graph.constant(reg.slot)?,
        };
        let index = u8::try_from(self.controls.len()).ok()?;
        self.controls.push(control);
        let slot = self.graph.emit(Op::Input(Input::Control(index, width)))?;
        let slot = match reg.ty.kind {
            Kind::Int => self.graph.math(Math::Trunc, [slot; 3], width)?,
            Kind::Bool => self.graph.math(Math::Ne, [slot, ZERO, slot], 1)?,
            Kind::Float | Kind::Mat => slot,
        };
        Some(Reg { slot, ..reg })
    }

    /// A uniform with a value. Undeclared names are read as floats.
    fn setting(&mut self, name: &str) -> Option<Reg> {
        let uniform = self
            .uniforms
            .and_then(|v| v.get(name))
            .or_else(|| self.defaults.get(name))?;
        let raw = uniform.get("value").unwrap_or(uniform);
        let declared = self.declared.get(name).copied();
        if let Some(text) = raw.as_str().filter(|s| s.starts_with('#') && s.len() <= 9) {
            let color = crate::style::color(&ink_model::parse_color(text)?);
            let ty = declared.unwrap_or(float(3));
            if ty != float(3) && ty != float(4) {
                return None;
            }
            let color = [color.red(), color.green(), color.blue(), color.alpha()];
            let slot = self.graph.value(color)?;
            return Some(Reg { slot, ty });
        }
        let values = raw
            .as_array()
            .map_or_else(|| std::slice::from_ref(raw), Vec::as_slice);
        if !(1..=4).contains(&values.len()) {
            return None;
        }
        let ty = declared.unwrap_or(float(values.len() as u8));
        if usize::from(ty.width) != values.len() {
            return None;
        }
        let mut lanes = [0.; 4];
        for (lane, raw) in lanes.iter_mut().zip(values) {
            let value = match raw.as_bool() {
                Some(on) => f32::from(u8::from(on)),
                None => raw.as_f64()? as f32,
            };
            if !value.is_finite() {
                return None;
            }
            *lane = match ty.kind {
                Kind::Int => value.trunc(),
                Kind::Bool => f32::from(u8::from(value != 0.)),
                Kind::Float | Kind::Mat => value,
            };
        }
        if ty.width == 1 {
            lanes = [lanes[0]; 4];
        }
        let slot = self.graph.value(lanes)?;
        Some(Reg { slot, ty })
    }
}
