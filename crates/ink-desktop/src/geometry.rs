use ink_model::{Camera, Node, Point, Rect};

/// A 2D affine map, `[a c e; b d f]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Transform {
    pub const IDENTITY: Self = Self {
        a: 1.,
        b: 0.,
        c: 0.,
        d: 1.,
        e: 0.,
        f: 0.,
    };

    /// Places a box in its parent, turned about its own centre.
    pub fn place(rect: Rect, degrees: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (cx, cy) = (rect.width / 2., rect.height / 2.);
        Self {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            e: rect.x + cx - cos * cx + sin * cy,
            f: rect.y + cy - sin * cx - cos * cy,
        }
    }

    /// Places a layer in its parent: mirrored, then turned, both about the middle of its box.
    pub fn place_node(rect: Rect, node: &Node) -> Self {
        Self::mirror(rect, [node.flip_x, node.flip_y]).then(Self::place(rect, node.rotation))
    }

    /// Mirrors a box's own space about its middle.
    pub fn mirror(rect: Rect, [x, y]: [bool; 2]) -> Self {
        Self {
            a: if x { -1. } else { 1. },
            d: if y { -1. } else { 1. },
            e: if x { rect.width } else { 0. },
            f: if y { rect.height } else { 0. },
            ..Self::IDENTITY
        }
    }

    pub fn then(self, outer: Self) -> Self {
        let origin = outer.apply(Point {
            x: self.e,
            y: self.f,
        });
        Self {
            a: outer.a * self.a + outer.c * self.b,
            b: outer.b * self.a + outer.d * self.b,
            c: outer.a * self.c + outer.c * self.d,
            d: outer.b * self.c + outer.d * self.d,
            e: origin.x,
            f: origin.y,
        }
    }

    /// The same map, ending `by` further along.
    pub fn shifted(self, by: Point) -> Self {
        Self {
            e: self.e + by.x,
            f: self.f + by.y,
            ..self
        }
    }

    pub fn apply(self, p: Point) -> Point {
        Point {
            x: self.a * p.x + self.c * p.y + self.e,
            y: self.b * p.x + self.d * p.y + self.f,
        }
    }

    /// Maps a direction, ignoring translation.
    pub fn turn(self, p: Point) -> Point {
        Point {
            x: self.a * p.x + self.c * p.y,
            y: self.b * p.x + self.d * p.y,
        }
    }

    pub fn inverse(self) -> Self {
        let det = self.a * self.d - self.b * self.c;
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Self {
            a,
            b,
            c,
            d,
            e: -(a * self.e + c * self.f),
            f: -(b * self.e + d * self.f),
        }
    }

    pub fn is_mirrored(self) -> bool {
        self.a * self.d - self.b * self.c < 0.
    }

    /// The turn left after `flips` are taken out.
    fn turn_without(self, [x, _]: [bool; 2]) -> f32 {
        let sign = if x { -1. } else { 1. };
        (self.b * sign).atan2(self.a * sign).to_degrees()
    }

    /// Degrees clockwise. Something mirrored counts as flipped left to right and then turned.
    pub fn degrees(self) -> f32 {
        self.turn_without([self.is_mirrored(), false])
    }

    /// The rotation and flips that give a layer this orientation. Flips it already has are kept
    /// where they can be.
    pub fn orientation(self, flips: [bool; 2]) -> (f32, [bool; 2]) {
        let mut flips = flips;
        if (flips[0] != flips[1]) != self.is_mirrored() {
            flips[0] = !flips[0];
        }
        (tidy_degrees(self.turn_without(flips)), flips)
    }

    /// Whether boxes stay upright, give or take quarter turns and flips.
    pub fn is_square(self) -> bool {
        const SLACK: f32 = 1e-4;
        self.a.abs().min(self.b.abs()) < SLACK
    }
}

/// An angle from 0 up to 360, without the noise of having been worked out from a matrix.
pub fn tidy_degrees(degrees: f32) -> f32 {
    let rounded = (degrees * 1000.).round() / 1000.;
    let turn = rounded.rem_euclid(360.);
    if turn >= 360. { 0. } else { turn }
}

pub fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

pub fn sub(a: Point, b: Point) -> Point {
    Point {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}

pub fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

pub fn center(r: Rect) -> Point {
    Point {
        x: r.x + r.width / 2.,
        y: r.y + r.height / 2.,
    }
}

pub fn from_corners(a: Point, b: Point) -> Rect {
    Rect {
        x: a.x.min(b.x),
        y: a.y.min(b.y),
        width: (a.x - b.x).abs(),
        height: (a.y - b.y).abs(),
    }
}

/// Top left, top right, bottom right, bottom left.
pub fn corners(r: Rect) -> [Point; 4] {
    let (x1, y1) = (r.x + r.width, r.y + r.height);
    [
        point(r.x, r.y),
        point(x1, r.y),
        point(x1, y1),
        point(r.x, y1),
    ]
}

pub fn contains(r: Rect, p: Point) -> bool {
    p.x >= r.x && p.y >= r.y && p.x <= r.x + r.width && p.y <= r.y + r.height
}

/// The part two boxes share.
pub fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    intersects(a, b).then(|| {
        let (x, y) = (a.x.max(b.x), a.y.max(b.y));
        Rect {
            x,
            y,
            width: (a.x + a.width).min(b.x + b.width) - x,
            height: (a.y + a.height).min(b.y + b.height) - y,
        }
    })
}

pub fn intersects(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// Whether an upright box touches a four-sided shape with parallel sides, such as a turned layer.
pub fn overlaps(area: Rect, shape: [Point; 4]) -> bool {
    let own = corners(area);
    let apart = |axis: Point| {
        let span = |points: [Point; 4]| {
            points
                .map(|p| p.x * axis.x + p.y * axis.y)
                .into_iter()
                .fold([f32::MAX, f32::MIN], |[low, high], at| {
                    [low.min(at), high.max(at)]
                })
        };
        let ([a, b], [c, d]) = (span(own), span(shape));
        b < c || d < a
    };
    let normal = |from: Point, to: Point| point(from.y - to.y, to.x - from.x);
    ![
        point(1., 0.),
        point(0., 1.),
        normal(shape[0], shape[1]),
        normal(shape[1], shape[2]),
    ]
    .into_iter()
    .any(apart)
}

pub fn union(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    rects.into_iter().reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect {
            x,
            y,
            width: (a.x + a.width).max(b.x + b.width) - x,
            height: (a.y + a.height).max(b.y + b.height) - y,
        }
    })
}

/// Maps between the document and the canvas. The camera names the document point at the centre of
/// the canvas, so it means the same thing in windows of different sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub camera: Camera,
    pub size: [f32; 2],
    /// Device pixels per point.
    pub density: f32,
    /// Moves everything by less than a pixel so that the artwork, drawn at exactly this scale,
    /// lands on whole ones. What lies over it moves along.
    pub snapped: bool,
}

pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 64.;

impl View {
    pub fn new(size: [f32; 2]) -> Self {
        Self {
            camera: Camera::default(),
            size,
            density: 1.,
            snapped: false,
        }
    }

    fn exact_origin(self) -> [f64; 2] {
        let Camera { x, y, zoom } = self.camera;
        let along = |size: f32, at: f32| {
            (f64::from(size) / 2. - f64::from(at) * f64::from(zoom)) * f64::from(self.density)
        };
        [along(self.size[0], x), along(self.size[1], y)]
    }

    /// Where the document's origin is on the canvas, in device pixels.
    pub fn origin(self) -> [f64; 2] {
        let exact = self.exact_origin();
        if self.snapped {
            exact.map(f64::round)
        } else {
            exact
        }
    }

    /// How far snapping moves things, in points.
    fn shift(self) -> [f32; 2] {
        if !self.snapped {
            return [0.; 2];
        }
        self.exact_origin()
            .map(|at| ((at.round() - at) / f64::from(self.density)) as f32)
    }

    pub fn to_screen(self, p: Point) -> [f32; 2] {
        let Camera { x, y, zoom } = self.camera;
        let shift = self.shift();
        [
            (p.x - x) * zoom + self.size[0] / 2. + shift[0],
            (p.y - y) * zoom + self.size[1] / 2. + shift[1],
        ]
    }

    pub fn to_world(self, [x, y]: [f32; 2]) -> Point {
        let camera = self.camera;
        let shift = self.shift();
        Point {
            x: (x - shift[0] - self.size[0] / 2.) / camera.zoom + camera.x,
            y: (y - shift[1] - self.size[1] / 2.) / camera.zoom + camera.y,
        }
    }

    pub fn rect(self, r: Rect) -> [f32; 4] {
        let [x, y] = self.to_screen(point(r.x, r.y));
        [
            x,
            y,
            r.width * self.camera.zoom,
            r.height * self.camera.zoom,
        ]
    }

    /// Zooms while keeping the document point under `at` where it is.
    pub fn zoom_at(self, at: [f32; 2], zoom: f32) -> Camera {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        // Snapping at every step would make a long zoom drift.
        let exact = Self {
            snapped: false,
            ..self
        };
        let anchor = exact.to_world(at);
        Camera {
            x: anchor.x - (at[0] - self.size[0] / 2.) / zoom,
            y: anchor.y - (at[1] - self.size[1] / 2.) / zoom,
            zoom,
        }
    }

    /// Shows `r` inside the canvas less `insets` (left, top, right, bottom).
    pub fn fit(self, r: Rect, insets: [f32; 4], limit: f32) -> Camera {
        let [left, top, right, bottom] = insets;
        let width = (self.size[0] - left - right).max(40.);
        let height = (self.size[1] - top - bottom).max(40.);
        let zoom = (width / r.width.max(1.))
            .min(height / r.height.max(1.))
            .min(limit)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let middle = center(r);
        Camera {
            x: middle.x - (left - right) / 2. / zoom,
            y: middle.y - (top - bottom) / 2. / zoom,
            zoom,
        }
    }
}
