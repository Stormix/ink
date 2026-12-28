//! Layers that motion turns out of the page. A tilted layer is laid out and drawn flat, with
//! everything in it, and a lens takes that picture to where a viewer in front of the page sees it.

use crate::{Item, geometry};
use ink_model::{Rect, Tilt};
use tiny_skia::Transform;

/// The closest a point can come to the viewer, as a share of the distance. Closer ones are cut off.
pub(crate) const NEAREST: f64 = 0.01;
/// The furthest one still shows, as shares of the distance.
const FURTHEST: f64 = 10_000.;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tilted {
    pub by: Tilt,
    /// What the layer and everything in it covers while it lies flat, in the world.
    pub flat: Rect,
}

impl Tilted {
    pub fn new(by: Tilt) -> Self {
        Self {
            by,
            flat: Rect::default(),
        }
    }
}

/// Keeps what a layer covers while it is flat, and returns what it covers on the page.
pub(crate) fn lean(item: &mut Item, flat: Rect) -> Rect {
    let Some(tilted) = &mut item.tilted else {
        return flat;
    };
    tilted.flat = flat;
    if tilted.by.is_flat() {
        return flat;
    }
    let seen = item.lens().and_then(|lens| lens.cover(flat));
    // Seen from the side, it has no width. It still is in one place.
    seen.unwrap_or(Rect {
        x: item.bounds.x + item.bounds.width / 2.,
        y: item.bounds.y + item.bounds.height / 2.,
        width: 0.,
        height: 0.,
    })
}

impl Item {
    /// Whether it shows outside its own plane at this moment.
    pub fn is_tilted(&self) -> bool {
        let tilted = self.tilted.as_ref();
        tilted.is_some_and(|tilted| !tilted.by.is_flat())
    }

    /// What it covers while it lies flat.
    pub(crate) fn flat_reach(&self) -> Rect {
        self.tilted
            .as_ref()
            .map_or(self.reach, |tilted| tilted.flat)
    }

    /// From where a point of the layer is while it lies flat to where it shows, both in the world.
    /// `None` when the layer is seen from the side.
    pub(crate) fn lens(&self) -> Option<Lens> {
        let by = self.tilted.as_ref()?.by;
        let [x, y] = [by.x, by.y].map(|turn| f64::from(turn).to_radians().cos());
        if (x * y).abs() < 1e-4 {
            return None;
        }
        let own = Lens::of(
            self.world
                .pre_translate(self.local.width / 2., self.local.height / 2.),
        );
        let back = own.invert()?;
        Some(own.after(&Lens::tilt(by)).after(&back))
    }
}

/// A projection of one plane onto another, as rows of a matrix. The last row gives the distance
/// from the viewer, where 1 is the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lens(pub [[f64; 3]; 3]);

impl Lens {
    pub fn of(map: Transform) -> Self {
        let row = |a: f32, b: f32, c: f32| [a, b, c].map(f64::from);
        Self([
            row(map.sx, map.kx, map.tx),
            row(map.ky, map.sy, map.ty),
            [0., 0., 1.],
        ])
    }

    /// Turns the plane around `y` and then around `x`, as `rotateX() rotateY()` do in CSS.
    fn tilt(by: Tilt) -> Self {
        let (sin_x, cos_x) = f64::from(by.x).to_radians().sin_cos();
        let (sin_y, cos_y) = f64::from(by.y).to_radians().sin_cos();
        let far = f64::from(by.distance).max(1e-3);
        Self([
            [cos_y, 0., 0.],
            [sin_x * sin_y, cos_x, 0.],
            [cos_x * sin_y / far, -sin_x / far, 1.],
        ])
    }

    /// First `other`, then this.
    pub fn after(&self, other: &Self) -> Self {
        let (a, b) = (&self.0, &other.0);
        let cell =
            |row: usize, column: usize| -> f64 { (0..3).map(|i| a[row][i] * b[i][column]).sum() };
        Self(std::array::from_fn(|row| {
            std::array::from_fn(|column| cell(row, column))
        }))
    }

    /// The way back. Its last row gives one over the distance.
    pub fn invert(&self) -> Option<Self> {
        let m = &self.0;
        let minor = |r: usize, c: usize| {
            let (a, b) = ((r + 1) % 3, (r + 2) % 3);
            let (d, e) = ((c + 1) % 3, (c + 2) % 3);
            m[a][d] * m[b][e] - m[a][e] * m[b][d]
        };
        let whole: f64 = (0..3).map(|column| m[0][column] * minor(0, column)).sum();
        if !whole.is_finite() || whole == 0. {
            return None;
        }
        Some(Self(std::array::from_fn(|row| {
            std::array::from_fn(|column| minor(column, row) / whole)
        })))
    }

    /// Where a point shows, before it is divided by the last number, its distance.
    pub fn raw(&self, x: f64, y: f64) -> [f64; 3] {
        self.0.map(|row| row[0] * x + row[1] * y + row[2])
    }

    /// The upright rectangle around what shows of another.
    pub fn cover(&self, area: Rect) -> Option<Rect> {
        self.cover_from(area, NEAREST)
    }

    /// `cover` for a lens that goes back to the flat layer.
    pub fn cover_back(&self, area: Rect) -> Option<Rect> {
        self.cover_from(area, 1. / FURTHEST)
    }

    fn cover_from(&self, area: Rect, least: f64) -> Option<Rect> {
        let corners = geometry::corners(Transform::identity(), area);
        let corners = corners.map(|corner| self.raw(corner.x.into(), corner.y.into()));
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        let mut add = |[x, y, far]: [f64; 3]| {
            for (axis, value) in [x / far, y / far].into_iter().enumerate() {
                low[axis] = low[axis].min(value);
                high[axis] = high[axis].max(value);
            }
        };
        for (index, from) in corners.iter().enumerate() {
            let to = corners[(index + 1) % 4];
            if from[2] >= least {
                add(*from);
            }
            // The edge leaves or enters what the viewer can see.
            if (from[2] >= least) != (to[2] >= least) {
                let at = (least - from[2]) / (to[2] - from[2]);
                let mut cut: [f64; 3] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * at);
                cut[2] = least;
                add(cut);
            }
        }
        (low[0] <= high[0]).then(|| Rect {
            x: low[0] as f32,
            y: low[1] as f32,
            width: (high[0] - low[0]) as f32,
            height: (high[1] - low[1]) as f32,
        })
    }
}
