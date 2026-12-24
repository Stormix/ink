//! Adding and removing rows and columns of a mesh without changing what stays.

use super::{MAX_MESH_SIDE, Mesh, MeshPoint, parse_color};
use crate::Point;

fn mix(a: Point, b: Point) -> Point {
    Point {
        x: (a.x + b.x) / 2.,
        y: (a.y + b.y) / 2.,
    }
}

fn mix_colors(a: &str, b: &str) -> String {
    let bytes = |color: &str| -> [u16; 4] {
        let hex = parse_color(color).unwrap_or_default();
        std::array::from_fn(|i| {
            let digits = hex.get(1 + i * 2..3 + i * 2).unwrap_or("FF");
            u16::from_str_radix(digits, 16).unwrap_or(255)
        })
    };
    let (a, b) = (bytes(a), bytes(b));
    let [r, g, b, alpha] = std::array::from_fn(|i| (a[i] + b[i]).div_ceil(2));
    if alpha == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{alpha:02X}")
    }
}

/// The middle of two handles, measured from their vertices.
fn between(a: (Point, Option<Point>), b: (Point, Option<Point>), at: Point) -> Option<Point> {
    if a.1.is_none() && b.1.is_none() {
        return None;
    }
    let away = |(from, handle): (Point, Option<Point>)| {
        handle.map_or(Point::default(), |handle| Point {
            x: handle.x - from.x,
            y: handle.y - from.y,
        })
    };
    let middle = mix(away(a), away(b));
    Some(Point {
        x: at.x + middle.x,
        y: at.y + middle.y,
    })
}

/// Splits the edge between two vertices in half. Its curve stays the same.
fn split(a: &mut MeshPoint, b: &mut MeshPoint) -> MeshPoint {
    let curved = a.right.is_some() || b.left.is_some();
    let third = |from: Point, to: Point| Point {
        x: from.x + (to.x - from.x) / 3.,
        y: from.y + (to.y - from.y) / 3.,
    };
    let out = a.right.unwrap_or(third(a.position, b.position));
    let into = b.left.unwrap_or(third(b.position, a.position));
    let (near, top, far) = (mix(a.position, out), mix(out, into), mix(into, b.position));
    let (left, right) = (mix(near, top), mix(top, far));
    let position = mix(left, right);
    if curved {
        a.right = Some(near);
        b.left = Some(far);
    }
    MeshPoint {
        position,
        color: mix_colors(&a.color, &b.color),
        left: curved.then_some(left),
        right: curved.then_some(right),
        up: between((a.position, a.up), (b.position, b.up), position),
        down: between((a.position, a.down), (b.position, b.down), position),
    }
}

impl Mesh {
    /// Swaps rows and columns.
    fn turned(&self) -> Self {
        let points = (0..=self.columns)
            .flat_map(|column| (0..=self.rows).map(move |row| (column, row)))
            .map(|(column, row)| {
                let point = self.points[self.index(column, row)].clone();
                MeshPoint {
                    left: point.up,
                    right: point.down,
                    up: point.left,
                    down: point.right,
                    ..point
                }
            })
            .collect();
        Self {
            columns: self.rows,
            rows: self.columns,
            points,
        }
    }

    /// Splits a column of patches in two. False when the mesh is full.
    pub fn split_column(&mut self, column: u32) -> bool {
        if self.columns >= MAX_MESH_SIDE || column >= self.columns {
            return false;
        }
        let mut points = Vec::with_capacity(self.points.len() + self.rows as usize + 1);
        for row in self.points.chunks_mut(self.columns as usize + 1) {
            let (before, after) = row.split_at_mut(column as usize + 1);
            if let (Some(a), Some(b)) = (before.last_mut(), after.first_mut()) {
                let middle = split(a, b);
                points.extend_from_slice(before);
                points.push(middle);
                points.extend_from_slice(after);
            }
        }
        self.points = points;
        self.columns += 1;
        true
    }

    /// Removes a line of vertices and joins the patches beside it. False for the last two lines.
    pub fn remove_column(&mut self, column: u32) -> bool {
        if self.columns < 2 || column > self.columns {
            return false;
        }
        let across = self.columns as usize + 1;
        let column = column as usize;
        let mut index = 0;
        self.points.retain(|_| {
            index += 1;
            (index - 1) % across != column
        });
        self.columns -= 1;
        // Nothing lies past the new outer edges.
        for row in self.points.chunks_mut(across - 1) {
            if let Some(first) = row.first_mut() {
                first.left = None;
            }
            if let Some(last) = row.last_mut() {
                last.right = None;
            }
        }
        true
    }

    pub fn split_row(&mut self, row: u32) -> bool {
        let mut turned = self.turned();
        let done = turned.split_column(row);
        if done {
            *self = turned.turned();
        }
        done
    }

    pub fn remove_row(&mut self, row: u32) -> bool {
        let mut turned = self.turned();
        let done = turned.remove_column(row);
        if done {
            *self = turned.turned();
        }
        done
    }
}
