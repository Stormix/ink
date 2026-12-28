//! Grids: equal columns, filled in layer order from left to right and top to bottom.

use super::*;
use ink_model::MAX_TRACKS;

/// The tracks a layer covers.
#[derive(Clone, Copy)]
struct Cell {
    column: usize,
    row: usize,
    across: usize,
    down: usize,
}

struct Grid<'a> {
    members: Vec<(&'a Node, Cell)>,
    /// Width of every column.
    column: f32,
    /// Height of each row.
    rows: Vec<f32>,
    /// Between columns and between rows.
    gaps: [f32; 2],
    padding: [f32; 4],
    size: [f32; 2],
}

impl Grid<'_> {
    /// Where a cell starts and how much room it has.
    fn area(&self, cell: Cell) -> Rect {
        let [between, below] = self.gaps;
        let [top, _, _, left] = self.padding;
        let above: f32 = self.rows[..cell.row].iter().sum();
        Rect {
            x: left + (self.column + between) * cell.column as f32,
            y: top + above + below * cell.row as f32,
            width: span(self.column * cell.across as f32, between, cell.across),
            height: span(
                self.rows[cell.row..cell.row + cell.down].iter().sum(),
                below,
                cell.down,
            ),
        }
    }
}

/// Length of tracks together with the gaps between them.
fn span(tracks: f32, gap: f32, count: usize) -> f32 {
    (tracks + gap * count.saturating_sub(1) as f32).max(0.)
}

/// How many columns a grid has in a set width.
fn columns_in(node: &Node, room: f32) -> usize {
    let layout = &node.layout;
    let Some(min) = layout.min_column else {
        return layout.columns.unwrap_or(1).into();
    };
    let step = min + layout.gap;
    let most = f32::from(layout.columns.unwrap_or(MAX_TRACKS));
    // The slack keeps rounding from dropping a column that fits exactly.
    let fit = if step > 0. {
        ((room + layout.gap + 0.01) / step).floor()
    } else {
        most
    };
    fit.clamp(1., most) as usize
}

/// Gives each layer the next free cells. Layers never move ahead of an earlier one.
fn arrange<'a>(shown: &[&'a Node], columns: usize) -> (Vec<(&'a Node, Cell)>, usize) {
    // Rows above these are taken by layers that cover several rows.
    let mut free = vec![0; columns];
    let (mut row, mut column, mut rows) = (0, 0, 0);
    let members = shown.iter().map(|node| {
        let across = usize::from(node.flow.column_span).clamp(1, columns);
        let down = usize::from(node.flow.row_span).max(1);
        loop {
            if column + across > columns {
                (row, column) = (row + 1, 0);
            }
            if free[column..column + across]
                .iter()
                .all(|from| *from <= row)
            {
                break;
            }
            column += 1;
        }
        let cell = Cell {
            column,
            row,
            across,
            down,
        };
        free[column..column + across].fill(row + down);
        rows = rows.max(row + down);
        column += across;
        (*node, cell)
    });
    let members = members.collect();
    (members, rows)
}

/// Strokes that a layer paints outside its box, when the grid makes room for them.
fn margin(node: &Node, child: &Node) -> [f32; 4] {
    if node.flow.include_stroke {
        child.stroke_extents()[1]
    } else {
        [0.; 4]
    }
}

fn fills(node: &Node, axis: usize) -> bool {
    modes(node)[axis] == Sizing::Fill
}

/// Where a layer goes in the space around it.
fn offset(align: Align, space: f32) -> f32 {
    match align {
        Align::Center => space / 2.,
        Align::End => space,
        Align::Start | Align::SpaceBetween | Align::SpaceAround => 0.,
    }
}

/// Leaves out sizes that came from the grid's own content.
fn set(node: &Node, size: [Option<f32>; 2]) -> [Option<f32>; 2] {
    [0, 1].map(|axis| size[axis].filter(|size| is_set(node, axis, *size)))
}

impl<'a> Solver<'a> {
    pub(super) fn grid_size(&mut self, node: &'a Node, size: [Option<f32>; 2]) -> [f32; 2] {
        let size = set(node, size);
        let key = (node.id.as_str(), size.map(|side| side.map(f32::to_bits)));
        if let Some(size) = self.grids.get(&key) {
            return *size;
        }
        let size = self.grid(node, size).size;
        self.grids.insert(key, size);
        size
    }

    pub(super) fn place_grid(&mut self, node: &'a Node, size: [f32; 2]) {
        let grid = self.grid(node, set(node, size.map(Some)));
        for (child, cell) in &grid.members {
            let area = grid.area(*cell);
            let [top, right, bottom, left] = margin(node, child);
            let room = [
                (area.width - left - right).max(0.),
                (area.height - top - bottom).max(0.),
            ];
            let own = self.size_in(child, room.map(Some));
            self.boxes.insert(
                &child.id,
                Rect {
                    x: area.x + left + offset(node.layout.justify, room[0] - own[0]),
                    y: area.y + top + offset(node.layout.align, room[1] - own[1]),
                    width: own[0],
                    height: own[1],
                },
            );
            self.place(child, own);
        }
        self.place_floating(node, size);
        self.park_hidden(node);
    }

    fn grid(&mut self, node: &'a Node, size: [Option<f32>; 2]) -> Grid<'a> {
        let shown: Vec<_> = self
            .children(node)
            .filter(|child| child.visible && !floats(child))
            .collect();
        let padding = padding(node, size);
        let inset = [padding[1] + padding[3], padding[0] + padding[2]];
        let gaps = [node.layout.gap, node.layout.line_gap()];

        let (columns, width) = match size[0] {
            Some(width) => (columns_in(node, width - inset[0]), width),
            None => {
                let (columns, column) = self.natural_columns(node, &shown);
                let width = span(column * columns as f32, gaps[0], columns) + inset[0];
                let limited = node.flow.limit(0, width);
                if held(node, 0, limited) {
                    (columns_in(node, limited - inset[0]), limited)
                } else {
                    (columns, width)
                }
            }
        };
        let between = gaps[0] * (columns - 1) as f32;
        let column = ((width - inset[0] - between) / columns as f32).max(0.);
        let (members, rows) = arrange(&shown, columns);
        let mut grid = Grid {
            members,
            column,
            rows: vec![0.; rows],
            gaps,
            padding,
            size: [width, 0.],
        };

        let heights: Vec<_> = grid
            .members
            .iter()
            .map(|(child, cell)| {
                let [top, right, bottom, left] = margin(node, child);
                let room = (grid.area(*cell).width - left - right).max(0.);
                let [_, height] = self.size_in(child, [Some(room), None]);
                [height + top + bottom, top + bottom]
            })
            .collect();
        grid.rows = row_heights(&grid, &heights, size[1].map(|height| height - inset[1]));
        let total = |rows: &[f32]| span(rows.iter().sum(), gaps[1], rows.len()) + inset[1];
        grid.size[1] = size[1].unwrap_or_else(|| {
            let limited = node.flow.limit(1, total(&grid.rows));
            if held(node, 1, limited) {
                grid.rows = row_heights(&grid, &heights, Some(limited - inset[1]));
            }
            limited
        });
        grid
    }

    /// The number of columns and their width in a grid that fits its content.
    fn natural_columns(&mut self, node: &Node, shown: &[&'a Node]) -> (usize, f32) {
        let layout = &node.layout;
        let columns = match (layout.columns, layout.min_column) {
            (Some(columns), _) => columns.into(),
            (None, None) => 1,
            // Everything goes next to each other, as in a fitted row.
            (None, Some(_)) => shown
                .iter()
                .map(|child| usize::from(child.flow.column_span))
                .sum::<usize>()
                .clamp(1, MAX_TRACKS.into()),
        };
        let only_fill = shown.iter().all(|child| fills(child, 0));
        let mut widest = layout.min_column.unwrap_or(0.);
        for child in shown {
            let width = if fills(child, 0) && !only_fill {
                child.flow.limit(0, 0.)
            } else {
                self.size_in(child, [None; 2])[0]
            };
            let [_, right, _, left] = margin(node, child);
            let across = usize::from(child.flow.column_span).clamp(1, columns);
            let gaps = layout.gap * (across - 1) as f32;
            widest = widest.max((width + left + right - gaps) / across as f32);
        }
        (columns, widest)
    }
}

/// Heights of the rows, from each layer's height with its margin and its margin alone. When the
/// grid has a set height, rows with a layer that fills share what is left.
fn row_heights(grid: &Grid, heights: &[[f32; 2]], room: Option<f32>) -> Vec<f32> {
    let mut rows = vec![0_f32; grid.rows.len()];
    let covered = |cell: Cell| cell.row..cell.row + cell.down;
    // Rows that have something to fit. Elsewhere, filling layers keep their own height.
    let mut sized = vec![false; rows.len()];
    for (_, cell) in grid.members.iter().filter(|(child, _)| !fills(child, 1)) {
        sized[covered(*cell)].fill(true);
    }
    let mut needs: Vec<_> = grid
        .members
        .iter()
        .zip(heights)
        .map(|((child, cell), [height, margin])| {
            let keeps = room.is_none() && !sized[covered(*cell)].contains(&true);
            let height = if fills(child, 1) && !keeps {
                child.flow.limit(1, 0.) + margin
            } else {
                *height
            };
            (*cell, height)
        })
        .collect();
    // Layers in one row come first, so that those over several only add what is missing.
    needs.sort_by_key(|(cell, _)| cell.down);
    for (cell, height) in needs {
        let tracks = &mut rows[covered(cell)];
        let missing = height - span(tracks.iter().sum(), grid.gaps[1], cell.down);
        if missing > 0. {
            for track in tracks {
                *track += missing / cell.down as f32;
            }
        }
    }
    if let Some(room) = room {
        let mut grows = vec![false; rows.len()];
        for (_, cell) in grid.members.iter().filter(|(child, _)| fills(child, 1)) {
            grows[covered(*cell)].fill(true);
        }
        let left = room - span(rows.iter().sum(), grid.gaps[1], rows.len());
        let count = grows.iter().filter(|grows| **grows).count();
        if left > 0. && count > 0 {
            for (row, _) in rows.iter_mut().zip(grows).filter(|(_, grows)| *grows) {
                *row += left / count as f32;
            }
        }
    }
    rows
}
