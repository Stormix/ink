//! Mesh gradients: patches between curved edges, with vertex colors blended across them.

use crate::{geometry, style};
use ink_model::{Mesh, MeshPoint, Point};
use tiny_skia::{IntRect, Pixmap, PremultipliedColorU8, Transform};

type Color = [f32; 4];

#[derive(Clone, Copy)]
struct Vertex {
    at: Point,
    color: Color,
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    Point {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}

/// An edge of a patch as four cubic control points.
fn edge(a: &MeshPoint, out: Option<Point>, into: Option<Point>, b: &MeshPoint) -> [Point; 4] {
    let (from, to) = (a.position, b.position);
    [
        from,
        out.unwrap_or(mix(from, to, 1. / 3.)),
        into.unwrap_or(mix(from, to, 2. / 3.)),
        to,
    ]
}

fn along(curve: &[Point; 4], t: f32) -> Point {
    let u = 1. - t;
    let weights = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
    let sum = |axis: fn(&Point) -> f32| {
        let parts = curve.iter().zip(weights);
        parts.map(|(p, w)| axis(p) * w).sum()
    };
    Point {
        x: sum(|p| p.x),
        y: sum(|p| p.y),
    }
}

fn blend(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Eases between vertices, so colors flow across patches without a visible seam.
fn ease(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

/// Draws a mesh over `region`. `place` maps fractions of the box to pixels.
pub fn raster(mesh: &Mesh, place: Transform, region: IntRect) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(region.width(), region.height())?;
    let map = place.post_translate(-region.x() as f32, -region.y() as f32);
    let points: Vec<MeshPoint> = mesh
        .points
        .iter()
        .map(|point| {
            let move_to = |p: Point| geometry::map(map, p);
            MeshPoint {
                position: move_to(point.position),
                left: point.left.map(move_to),
                right: point.right.map(move_to),
                up: point.up.map(move_to),
                down: point.down.map(move_to),
                color: point.color.clone(),
            }
        })
        .collect();
    let colors: Vec<Color> = points
        .iter()
        .map(|point| {
            let color = style::color(&point.color).premultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    let mut covered = vec![false; region.width() as usize * region.height() as usize];
    for row in 0..mesh.rows {
        for column in 0..mesh.columns {
            let corners =
                [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(x, y)| mesh.index(column + x, row + y));
            patch(&mut pixmap, &mut covered, &points, &colors, corners)?;
        }
    }
    bleed(&mut pixmap, &mut covered);
    Some(pixmap)
}

/// Corners run clockwise from the top left.
fn patch(
    pixmap: &mut Pixmap,
    covered: &mut [bool],
    points: &[MeshPoint],
    colors: &[Color],
    corners: [usize; 4],
) -> Option<()> {
    let [a, b, c, d] = corners.map(|index| points.get(index));
    let (a, b, c, d) = (a?, b?, c?, d?);
    let top = edge(a, a.right, b.left, b);
    let bottom = edge(d, d.right, c.left, c);
    let left = edge(a, a.down, d.up, d);
    let right = edge(b, b.down, c.up, c);
    let length = |curve: &[Point; 4]| -> f32 {
        let pairs = curve.windows(2);
        pairs
            .map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y))
            .sum()
    };
    let steps = |one: f32, other: f32| (one.max(other) / 6.).clamp(4., 64.).ceil() as usize;
    let across = steps(length(&top), length(&bottom));
    let down = steps(length(&left), length(&right));

    let [ca, cb, cc, cd] = corners.map(|index| colors[index]);
    let vertex = |i: usize, j: usize| {
        let (u, v) = (i as f32 / across as f32, j as f32 / down as f32);
        let rows = mix(along(&top, u), along(&bottom, u), v);
        let columns = mix(along(&left, v), along(&right, v), u);
        let flat = mix(
            mix(a.position, b.position, u),
            mix(d.position, c.position, u),
            v,
        );
        let (s, t) = (ease(u), ease(v));
        Vertex {
            at: Point {
                x: rows.x + columns.x - flat.x,
                y: rows.y + columns.y - flat.y,
            },
            color: blend(blend(ca, cb, s), blend(cd, cc, s), t),
        }
    };
    let mut above: Vec<Vertex> = (0..=across).map(|i| vertex(i, 0)).collect();
    for j in 1..=down {
        let below: Vec<Vertex> = (0..=across).map(|i| vertex(i, j)).collect();
        for i in 0..across {
            triangle(pixmap, covered, [above[i], above[i + 1], below[i + 1]]);
            triangle(pixmap, covered, [above[i], below[i + 1], below[i]]);
        }
        above = below;
    }
    Some(())
}

fn triangle(pixmap: &mut Pixmap, covered: &mut [bool], [a, b, c]: [Vertex; 3]) {
    let cross =
        |p: Point, q: Point, r: Point| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let area = cross(a.at, b.at, c.at);
    if area.abs() < 1e-6 {
        return;
    }
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    let span = |a: f32, b: f32, c: f32, limit: i32| {
        let low = (a.min(b).min(c) - 0.5).floor().max(0.) as i32;
        let high = (a.max(b).max(c) + 0.5).ceil().min(limit as f32) as i32;
        low..high
    };
    let columns = span(a.at.x, b.at.x, c.at.x, width);
    let pixels = pixmap.pixels_mut();
    for y in span(a.at.y, b.at.y, c.at.y, height) {
        for x in columns.clone() {
            let p = Point {
                x: x as f32 + 0.5,
                y: y as f32 + 0.5,
            };
            let u = cross(b.at, c.at, p) / area;
            let v = cross(c.at, a.at, p) / area;
            let w = 1. - u - v;
            // Neighbours overlap by a hair instead of leaving pinholes.
            const SLACK: f32 = -1e-3;
            if u < SLACK || v < SLACK || w < SLACK {
                continue;
            }
            let [r, g, b, alpha] = std::array::from_fn(|i| {
                let value = a.color[i] * u + b.color[i] * v + c.color[i] * w;
                (value.clamp(0., 1.) * 255.).round() as u8
            });
            let index = (y * width + x) as usize;
            let color =
                PremultipliedColorU8::from_rgba(r.min(alpha), g.min(alpha), b.min(alpha), alpha);
            pixels[index] = color.unwrap_or(PremultipliedColorU8::TRANSPARENT);
            covered[index] = true;
        }
    }
}

/// Repeats edge colors one pixel outwards. A shape that ends where the mesh does covers those
/// pixels in part, and would otherwise get a faded edge.
fn bleed(pixmap: &mut Pixmap, covered: &mut [bool]) {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let pixels = pixmap.pixels_mut();
    let mut found = vec![];
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            if covered[index] {
                continue;
            }
            let around = [
                (x > 0).then(|| index - 1),
                (x + 1 < width).then(|| index + 1),
                (y > 0).then(|| index - width),
                (y + 1 < height).then(|| index + width),
                (x > 0 && y > 0).then(|| index - width - 1),
                (x + 1 < width && y > 0).then(|| index - width + 1),
                (x > 0 && y + 1 < height).then(|| index + width - 1),
                (x + 1 < width && y + 1 < height).then(|| index + width + 1),
            ];
            if let Some(near) = around.into_iter().flatten().find(|near| covered[*near]) {
                found.push((index, pixels[near]));
            }
        }
    }
    for (index, color) in found {
        pixels[index] = color;
        covered[index] = true;
    }
}
