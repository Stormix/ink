//! Where tiles are, in the world and on screen.

use std::collections::HashMap;

use ink_model::Rect;
use rune::Pixels;

use crate::geometry::View;

/// Pixels across a tile's picture.
pub const TEXTURE: u32 = ink_scene::TILE_SIDE;
/// Pixels it shares with the next tile on each side, so that stretched tiles blend into each other.
const BORDER: i32 = 1;
/// Pixels from one tile to the next.
pub const SIDE: i32 = TEXTURE as i32 - BORDER * 2;

/// Artwork, and the stops above white in it where there are any.
#[derive(Clone)]
pub struct Picture {
    pub pixels: Pixels,
    pub gain: Option<Pixels>,
}

pub struct Tile {
    /// `None` when nothing is drawn there.
    pub picture: Option<Picture>,
    pub used: u64,
}

impl Tile {
    pub fn new(picture: Option<Picture>, used: u64) -> Self {
        Self { picture, used }
    }
}

/// Tiles drawn at one scale, in device pixels per document unit.
pub struct Level {
    pub id: u32,
    pub scale: f32,
    pub tiles: HashMap<[i32; 2], Tile>,
    pub used: u64,
}

impl Level {
    pub fn new(id: u32, scale: f32, used: u64) -> Self {
        Self {
            id,
            scale,
            tiles: HashMap::new(),
            used,
        }
    }
}

/// The first pixel of a tile's picture, counted from the world's origin.
pub fn corner(at: [i32; 2]) -> [i32; 2] {
    at.map(|index| index * SIDE - BORDER)
}

/// The part of the world in a tile's picture.
pub fn area(scale: f32, at: [i32; 2]) -> Rect {
    let [x, y] = corner(at).map(|pixel| pixel as f32 / scale);
    let side = TEXTURE as f32 / scale;
    Rect {
        x,
        y,
        width: side,
        height: side,
    }
}

/// The pixels of a tile's picture that part of the world touches: left, top, right and bottom.
pub fn texels(scale: f32, at: [i32; 2], world: Rect) -> Option<[u32; 4]> {
    let [left, top] = corner(at).map(|pixel| pixel as f32);
    let clamp = |value: f32| value.clamp(0., TEXTURE as f32) as u32;
    let part = [
        clamp((world.x * scale - left).floor()),
        clamp((world.y * scale - top).floor()),
        clamp(((world.x + world.width) * scale - left).ceil()),
        clamp(((world.y + world.height) * scale - top).ceil()),
    ];
    (part[0] < part[2] && part[1] < part[3]).then_some(part)
}

/// Every tile that part of the world touches.
pub fn covering(scale: f32, world: Rect) -> Vec<[i32; 2]> {
    let index = |value: f32| (value * scale / SIDE as f32).floor() as i32;
    let across = index(world.x)..=index(world.x + world.width);
    (index(world.y)..=index(world.y + world.height))
        .flat_map(|y| across.clone().map(move |x| [x, y]))
        .collect()
}

/// A level's tiles as the camera places them, in device pixels.
#[derive(Clone, Copy)]
pub struct Grid {
    origin: [f64; 2],
    size: [f64; 2],
    /// Device pixels for each pixel of the level.
    stretch: f64,
}

impl Grid {
    pub fn new(view: View, scale: f32) -> Self {
        let density = f64::from(view.density);
        Self {
            origin: view.origin(),
            size: view.size.map(|side| f64::from(side) * density),
            stretch: f64::from(view.camera.zoom * view.density) / f64::from(scale),
        }
    }

    /// The distance between tiles.
    pub fn step(self) -> f64 {
        f64::from(SIDE) * self.stretch
    }

    fn edge(self, axis: usize, index: i32) -> i64 {
        (self.origin[axis] + f64::from(index) * self.step()).round() as i64
    }

    /// Where a tile's picture goes with its border: left, top and the length of a side.
    pub fn picture(self, at: [i32; 2]) -> [f64; 3] {
        let [x, y] = corner(at).map(|pixel| f64::from(pixel) * self.stretch);
        [
            self.origin[0] + x,
            self.origin[1] + y,
            f64::from(TEXTURE) * self.stretch,
        ]
    }

    /// The first and last tiles in view, once it is grown by `margin`: left, top, right, bottom.
    pub fn range(self, margin: [f64; 4]) -> [[i32; 2]; 2] {
        let index =
            |axis: usize, pixel: f64| ((pixel - self.origin[axis]) / self.step()).floor() as i32;
        let [width, height] = self.size;
        [
            [index(0, -margin[0]), index(1, -margin[1])],
            [
                index(0, width + margin[2] - 0.5),
                index(1, height + margin[3] - 0.5),
            ],
        ]
    }

    pub fn in_view(self) -> impl Iterator<Item = [i32; 2]> {
        places(self.range([0.; 4]))
    }

    pub fn shows(self, at: [i32; 2]) -> bool {
        let [low, high] = self.range([0.; 4]);
        (0..2).all(|axis| (low[axis]..=high[axis]).contains(&at[axis]))
    }

    /// Tiles of a range, those nearest to the middle of the view first.
    pub fn from_middle(self, range: [[i32; 2]; 2]) -> Vec<[i32; 2]> {
        let away = |at: &[i32; 2]| {
            let off = |axis: usize| {
                self.origin[axis] + (f64::from(at[axis]) + 0.5) * self.step() - self.size[axis] / 2.
            };
            off(0).hypot(off(1))
        };
        let mut all: Vec<_> = places(range).collect();
        all.sort_by(|a, b| away(a).total_cmp(&away(b)));
        all
    }

    /// Tiles that may reach into part of the screen.
    pub fn touching(self, [left, top, right, bottom]: [i64; 4]) -> impl Iterator<Item = [i32; 2]> {
        let index = |axis: usize, pixel: i64| {
            ((pixel as f64 - self.origin[axis]) / self.step()).floor() as i32
        };
        places([
            [index(0, left - 1), index(1, top - 1)],
            [index(0, right + 1), index(1, bottom + 1)],
        ])
    }

    /// The share of a part of the screen that a tile fills. Tiles beside each other round to the
    /// same edge, so they neither overlap nor leave a line between them.
    pub fn within(self, at: [i32; 2], [left, top, right, bottom]: [i64; 4]) -> Option<[i64; 4]> {
        let place = [
            self.edge(0, at[0]).max(left),
            self.edge(1, at[1]).max(top),
            self.edge(0, at[0] + 1).min(right),
            self.edge(1, at[1] + 1).min(bottom),
        ];
        (place[0] < place[2] && place[1] < place[3]).then_some(place)
    }
}

fn places([low, high]: [[i32; 2]; 2]) -> impl Iterator<Item = [i32; 2]> {
    (low[1]..=high[1]).flat_map(move |y| (low[0]..=high[0]).map(move |x| [x, y]))
}
