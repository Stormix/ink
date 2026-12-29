//! A straight-line fragment program. Every operand refers to an earlier instruction.
//!
//! Helper functions, loops and branches are resolved during compilation, so drawing a
//! pixel always runs the same instructions and cannot hang. `Run::pixels` draws many at once
//! and gives exactly what `Run::pixel` gives for each.

mod batch;
mod cost;
#[cfg(windows)]
mod direct3d;
mod graph;
mod lex;
mod math;
mod parse;
pub(crate) mod port;

pub use cost::{ShaderCost, ShaderEstimate, ShaderLevel, ShaderTiming, TILE_SIDE};
pub(crate) use cost::{TILE_WORK, grid};
use ink_model::Shader;
pub use parse::Fault;

type Color = [f32; 4];

/// Layer, backdrop, four channels and the distance field.
pub const TEXTURES: usize = 7;

/// Inputs shared by every pixel of one draw.
pub struct Frame {
    pub size: [f32; 2],
    pub pointer: [f32; 2],
    pub time: f32,
    /// What `textureSize` reports for each sampler slot.
    pub textures: [[f32; 2]; TEXTURES],
}

#[derive(Clone, Debug)]
pub struct Program {
    /// The first `still` instructions give the same result for every pixel.
    ops: Vec<Op>,
    still: usize,
    output: u16,
    cost: usize,
    setup: usize,
    animated: bool,
    edge: bool,
    samplers: u8,
    /// Settings kept adjustable for exported code, with their current values.
    controls: Vec<Control>,
    /// Missing when a block of pixels would need too much memory.
    plan: Option<batch::Plan>,
    #[cfg(windows)]
    pixel_shader: std::sync::OnceLock<Option<direct3d::PixelShader>>,
    /// Copies share it, so the draws of every layer that uses the program add up.
    meter: std::sync::Arc<cost::Meter>,
}

#[derive(Clone, Debug)]
pub(crate) struct Control {
    pub name: String,
    pub width: u8,
    pub value: Color,
}

/// A program with its frame inputs applied. Reuse one for all pixels of a draw.
pub struct Run<'a> {
    program: &'a Program,
    frame: Frame,
    values: Vec<Color>,
    blocks: Vec<batch::Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Input {
    Coord,
    Size,
    Pointer,
    Time,
    Edge,
    Uv,
    /// The place of a setting in `Program::controls` and its number of lanes.
    Control(u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Math {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Mod,
    Min,
    Max,
    Or,
    Step,
    Lt,
    Le,
    Eq,
    Ne,
    Abs,
    Sign,
    Floor,
    Ceil,
    Round,
    Trunc,
    Fract,
    Clamp,
    Mix,
    Smoothstep,
    Sqrt,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Exp,
    Log,
    Log2,
    Pow,
}

/// Numbers are kept as bits so equal instructions can be found and shared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Op {
    Value([u32; 4]),
    Input(Input),
    Size(u8),
    Pack([(u16, u8); 4]),
    Math(Math, [u16; 3], u8),
    Dot(u16, u16, u8),
    Sample(u8, u16),
    Select(u16, u16, u16),
}

pub fn compile(shader: &Shader) -> Option<Program> {
    check(shader).ok()
}

/// `compile` that says why a program cannot run.
pub fn check(shader: &Shader) -> Result<Program, Fault> {
    check_live(shader, &[])
}

/// `check` that reads the named settings while drawing instead of building them in. It fails
/// when one of them decides something that has to be known earlier, such as the turns of a loop.
pub(crate) fn check_live(shader: &Shader, live: &[String]) -> Result<Program, Fault> {
    let pen = shader.pen_ref();
    let code = pen
        .get("code")
        .and_then(|v| v.as_str())
        .or(shader.linked_code.as_deref())
        .ok_or_else(|| Fault::whole("The shader has no GLSL source"))?;
    let program = parse::compile(code.trim_start_matches('\u{feff}'), shader, live)?;
    for channel in 0..ink_model::MAX_SHADER_IMAGES {
        if program.uses_sampler(channel as u8 + 2)
            && shader
                .images
                .get(channel)
                .and_then(Option::as_ref)
                .is_none()
        {
            let name = shader.image_uniforms.get(channel).cloned();
            let name = name.unwrap_or_else(|| format!("iChannel{channel}"));
            return Err(Fault::whole(format!("“{name}” has no image")));
        }
    }
    Ok(program)
}

impl Program {
    pub(crate) fn storage(&self) -> usize {
        size_of::<Self>()
            + self.ops.capacity() * size_of::<Op>()
            + self.plan.as_ref().map_or(0, batch::Plan::storage)
    }

    pub(crate) fn controls(&self) -> &[Control] {
        &self.controls
    }

    pub fn animated(&self) -> bool {
        self.animated
    }

    pub fn uses_edge(&self) -> bool {
        self.edge
    }

    pub fn uses_sampler(&self, slot: u8) -> bool {
        usize::from(slot) < TEXTURES && self.samplers & (1 << slot) != 0
    }

    /// Work for each pixel.
    pub fn cost(&self) -> usize {
        self.cost
    }

    /// Work for each pixel drawn by `Run::pixels`, where 1 is about one addition. These units
    /// are much smaller than those of `cost`. `None` means it draws one pixel at a time.
    pub fn batch_cost(&self) -> Option<usize> {
        self.plan.as_ref().map(|plan| plan.cost)
    }

    /// Work done once by `start`, whatever the number of pixels.
    pub fn setup(&self) -> usize {
        self.setup
    }

    pub fn start(&self, frame: Frame) -> Run<'_> {
        let mut run = Run {
            program: self,
            frame,
            values: vec![[0.; 4]; self.ops.len()],
            blocks: Vec::new(),
        };
        run.step(0..self.still, [0.; 2], 0., &|_, _| [0.; 4]);
        run
    }
}

impl Run<'_> {
    pub fn pixel(
        &mut self,
        coord: [f32; 2],
        edge: f32,
        sample: &impl Fn(u8, [f32; 2]) -> Color,
    ) -> Color {
        let program = self.program;
        self.step(program.still..program.ops.len(), coord, edge, sample);
        finish(self.values[usize::from(program.output)])
    }

    /// Draws any number of pixels, with the same results as calling `pixel` for each.
    /// `edges` can be empty when the program does not use the edge distance.
    ///
    /// # Panics
    ///
    /// When `coords` and `out` differ in length, or `edges` is neither empty nor as long.
    pub fn pixels(
        &mut self,
        coords: &[[f32; 2]],
        edges: &[f32],
        out: &mut [Color],
        sample: &impl Fn(u8, [f32; 2]) -> Color,
    ) {
        assert_eq!(coords.len(), out.len());
        assert!(edges.is_empty() || edges.len() == coords.len());
        let program = self.program;
        let Some(plan) = &program.plan else {
            for (i, (coord, color)) in coords.iter().zip(out).enumerate() {
                let edge = edges.get(i).copied().unwrap_or(0.);
                *color = self.pixel(*coord, edge, sample);
            }
            return;
        };
        let parts = coords
            .chunks(batch::BLOCK)
            .zip(out.chunks_mut(batch::BLOCK));
        for (index, (coords, out)) in parts.enumerate() {
            let edges = edges.get(index * batch::BLOCK..).unwrap_or_default();
            let span = batch::Span {
                frame: &self.frame,
                still: &self.values,
                coords,
                edges,
            };
            plan.run(&span, &mut self.blocks, out, sample);
        }
    }

    fn step(
        &mut self,
        range: std::ops::Range<usize>,
        coord: [f32; 2],
        edge: f32,
        sample: &impl Fn(u8, [f32; 2]) -> Color,
    ) {
        for index in range {
            let get = |slot: u16| self.values[usize::from(slot)];
            let op = self.program.ops[index];
            let value = match op {
                Op::Value(bits) => bits.map(f32::from_bits),
                Op::Input(Input::Control(index, _)) => {
                    self.program.controls[usize::from(index)].value
                }
                Op::Input(input) => self.frame.read(input, coord, edge),
                Op::Size(slot) => {
                    let [w, h] = self.frame.textures[usize::from(slot)];
                    [w, h, 0., 0.]
                }
                Op::Sample(slot, at) => {
                    let [u, v, ..] = get(at);
                    if u.is_finite() && v.is_finite() {
                        sample(slot, [u, v])
                    } else {
                        [0.; 4]
                    }
                }
                _ => op.pure(get).unwrap_or_default(),
            };
            self.values[index] = value;
        }
    }
}

fn finish(color: Color) -> Color {
    color.map(|v| if v.is_finite() { v.clamp(0., 1.) } else { 0. })
}

impl Frame {
    fn read(&self, input: Input, [x, y]: [f32; 2], edge: f32) -> Color {
        let [w, h] = self.size;
        match input {
            Input::Coord => [x, y, 0., 1.],
            Input::Size => [w, h, 1., 0.],
            Input::Pointer => [self.pointer[0], self.pointer[1], 0., 0.],
            Input::Time => [self.time; 4],
            Input::Edge => [edge; 4],
            Input::Uv => [x / w, y / h, 0., 0.],
            // `Run::step` answers these from the program.
            Input::Control(..) => [0.; 4],
        }
    }
}

impl Op {
    /// The result of an instruction that only reads other instructions.
    fn pure(self, get: impl Fn(u16) -> Color) -> Option<Color> {
        Some(match self {
            Op::Pack(lanes) => lanes.map(|(slot, lane)| get(slot)[usize::from(lane)]),
            Op::Math(math, args, width) => math.run(args.map(get), width),
            Op::Dot(a, b, width) => {
                let (a, b) = (get(a), get(b));
                let sum = (1..usize::from(width)).fold(a[0] * b[0], |sum, i| sum + a[i] * b[i]);
                [sum; 4]
            }
            Op::Select(test, yes, no) => get(if get(test)[0] != 0. { yes } else { no }),
            Op::Value(_) | Op::Input(_) | Op::Size(_) | Op::Sample(..) => return None,
        })
    }

    fn operands(&mut self, mut each: impl FnMut(&mut u16)) {
        match self {
            Op::Value(_) | Op::Input(_) | Op::Size(_) => {}
            Op::Pack(lanes) => lanes.iter_mut().for_each(|(slot, _)| each(slot)),
            Op::Math(_, args, _) => args.iter_mut().for_each(each),
            Op::Dot(a, b, _) => [a, b].into_iter().for_each(each),
            Op::Sample(_, at) => each(at),
            Op::Select(test, yes, no) => [test, yes, no].into_iter().for_each(each),
        }
    }

    fn cost(self) -> usize {
        match self {
            Op::Value(_) | Op::Input(_) | Op::Size(_) | Op::Pack(_) | Op::Select(..) => 1,
            Op::Dot(..) => 2,
            Op::Sample(..) => 12,
            Op::Math(math, _, width) if math.per_lane() => 6 * usize::from(width),
            Op::Math(math, _, width) => {
                let base = match math {
                    Math::Div | Math::Mod | Math::Mix | Math::Sqrt => 2,
                    Math::Smoothstep | Math::Rem => 3,
                    _ => 1,
                };
                base + usize::from(width > 1)
            }
        }
    }
}
