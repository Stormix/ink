//! Reads Figma's path commands and vector networks.

use kurbo::{Affine, BezPath, Point};

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn word(&mut self) -> Option<usize> {
        self.take().map(|bytes| u32::from_le_bytes(bytes) as usize)
    }

    fn float(&mut self) -> Option<f64> {
        let value = f32::from_le_bytes(self.take()?);
        value.is_finite().then_some(value as f64)
    }

    fn point(&mut self) -> Option<Point> {
        Some(Point::new(self.float()?, self.float()?))
    }

    /// Rejects a count that the bytes left cannot hold.
    fn count(&mut self, size: usize) -> Option<usize> {
        let count = self.word()?;
        (count <= self.0.len() / size).then_some(count)
    }
}

/// Decodes a list of drawing commands.
pub fn commands(blob: &[u8]) -> Option<BezPath> {
    let mut bytes = Bytes(blob);
    let mut path = BezPath::new();
    while let Some([command]) = bytes.take::<1>() {
        if command > 1 && path.elements().is_empty() {
            return None;
        }
        match command {
            0 if path.elements().is_empty() => {}
            0 => path.close_path(),
            1 => path.move_to(bytes.point()?),
            2 => path.line_to(bytes.point()?),
            3 => {
                let control = bytes.point()?;
                path.quad_to(control, bytes.point()?);
            }
            4 => {
                let (a, b) = (bytes.point()?, bytes.point()?);
                path.curve_to(a, b, bytes.point()?);
            }
            _ => return None,
        }
    }
    Some(path)
}

pub struct Network {
    pub path: BezPath,
    /// Whether any part of it is an area that a fill can cover.
    pub has_regions: bool,
    pub has_loose_lines: bool,
    pub even_odd: bool,
    /// Whether an area or corner has settings of its own.
    pub has_styles: bool,
}

struct Segment {
    ends: [usize; 2],
    handles: [Point; 2],
}

/// Decodes a vector network as closed contours for its areas and open ones for other lines.
pub fn network(blob: &[u8], scale: Affine) -> Option<Network> {
    let mut bytes = Bytes(blob);
    let (vertices, segments, regions) = (bytes.count(12)?, bytes.count(28)?, bytes.word()?);
    let mut has_styles = false;
    let points = (0..vertices)
        .map(|_| {
            has_styles |= bytes.word()? != 0;
            bytes.point()
        })
        .collect::<Option<Vec<_>>>()?;
    let segments = (0..segments)
        .map(|_| {
            bytes.word()?;
            let (start, a) = (bytes.word()?, bytes.point()?);
            let (end, b) = (bytes.word()?, bytes.point()?);
            let from = *points.get(start)?;
            let to = *points.get(end)?;
            Some(Segment {
                ends: [start, end],
                handles: [from + a.to_vec2(), to + b.to_vec2()],
            })
        })
        .collect::<Option<Vec<_>>>()?;

    let mut path = BezPath::new();
    let mut used = vec![false; segments.len()];
    let draw = |path: &mut BezPath, segment: &Segment, back: bool| {
        let [a, b] = segment.handles;
        let [from, to] = segment.ends.map(|index| points[index]);
        let (a, b, from, to) = if back {
            (b, a, to, from)
        } else {
            (a, b, from, to)
        };
        if a == from && b == to {
            path.line_to(to);
        } else {
            path.curve_to(a, b, to);
        }
    };

    let mut even_odd = false;
    let mut has_regions = false;
    for _ in 0..regions {
        let word = bytes.word()?;
        even_odd |= word & 1 == 0;
        has_styles |= word >> 1 != 0;
        for _ in 0..bytes.count(4)? {
            let chain = (0..bytes.count(4)?)
                .map(|_| bytes.word())
                .collect::<Option<Vec<_>>>()?;
            let list = chain
                .iter()
                .map(|index| segments.get(*index))
                .collect::<Option<Vec<_>>>()?;
            chain.iter().for_each(|index| used[*index] = true);
            let Some(first) = list.first() else { continue };
            // The first segment leads to whichever end the second one shares.
            let mut at = match list.get(1) {
                Some(next) if !next.ends.contains(&first.ends[1]) => first.ends[1],
                _ => first.ends[0],
            };
            path.move_to(points[at]);
            for segment in list {
                let back = segment.ends[0] != at;
                draw(&mut path, segment, back);
                at = segment.ends[usize::from(!back)];
            }
            path.close_path();
            has_regions = true;
        }
    }

    // Other segments join into the longest lines that do not branch.
    let mut around: Vec<Vec<usize>> = vec![vec![]; points.len()];
    for (index, segment) in segments
        .iter()
        .enumerate()
        .filter(|(index, _)| !used[*index])
    {
        around[segment.ends[0]].push(index);
        if segment.ends[0] != segment.ends[1] {
            around[segment.ends[1]].push(index);
        }
    }
    let has_loose_lines = used.iter().any(|used| !used);
    let ends = (0..points.len()).filter(|at| around[*at].len() != 2);
    let starts: Vec<usize> = ends.chain(0..points.len()).collect();
    for start in starts {
        while around[start].iter().any(|index| !used[*index]) {
            let mut at = start;
            path.move_to(points[at]);
            while let Some(index) = around[at].iter().copied().find(|index| !used[*index]) {
                used[index] = true;
                let segment = &segments[index];
                let back = segment.ends[0] != at;
                draw(&mut path, segment, back);
                at = segment.ends[usize::from(!back)];
                if at == start {
                    path.close_path();
                    break;
                }
                if around[at].len() != 2 {
                    break;
                }
            }
        }
    }
    Some(Network {
        path: scale * path,
        has_regions,
        has_loose_lines,
        even_odd,
        has_styles,
    })
}
