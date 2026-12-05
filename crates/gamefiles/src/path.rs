//! Ways across a map: how a character gets from one cell to another without walking into a
//! wall. The game's own walking finds its way only over a short distance; told to go
//! further, it heads straight for the cell and stops at the first wall. So a long way is
//! walked as a few short, straight legs, each of which the game walks as it is told.

use std::{cmp::Reverse, collections::BinaryHeap};

use crate::MapGrid;

/// A cell of a map: `(x, y)`.
pub type Spot = (u16, u16);

/// The longest leg of a way, in cells along either axis: the game is told one leg at a
/// time, and walks a short straight one as it is told.
pub const MAX_LEG: u16 = 12;

/// The cost of a step: straight, and diagonal (about √2 as much).
const STRAIGHT: u32 = 10;
const DIAGONAL: u32 = 14;

impl MapGrid {
    /// The cells a character walks through from `from` to `to`, both included, each a
    /// step (straight or diagonal) from the one before; `None` if there is no way, or `to`
    /// cannot be stood on. A diagonal step is only taken where both cells beside it can be
    /// walked on: the corner of a wall is not cut. `from` itself may be a blocked cell (a
    /// character can stand at the very edge of one).
    pub fn path(&self, from: Spot, to: Spot) -> Option<Vec<Spot>> {
        if !self.is_walkable(to.0, to.1) || from.0 >= self.width || from.1 >= self.height {
            return None;
        }
        let width = usize::from(self.width);
        let index = |(x, y): Spot| usize::from(y) * width + usize::from(x);
        let spot = |index: usize| ((index % width) as u16, (index / width) as u16);
        // Octile distance: what a way without walls would cost.
        let estimate = |(x, y): Spot| {
            let (dx, dy) = (u32::from(x.abs_diff(to.0)), u32::from(y.abs_diff(to.1)));
            STRAIGHT * dx.max(dy) + (DIAGONAL - STRAIGHT) * dx.min(dy)
        };

        let cells = width * usize::from(self.height);
        let mut cost = vec![u32::MAX; cells];
        let mut came_from = vec![usize::MAX; cells];
        // By the estimate of the whole way, then by what it cost so far (the larger first,
        // which goes deeper and so settles ties the same way every time).
        let mut open = BinaryHeap::new();
        cost[index(from)] = 0;
        open.push(Reverse((estimate(from), Reverse(0), index(from))));

        while let Some(Reverse((_, Reverse(spent), at))) = open.pop() {
            if spent > cost[at] {
                continue;
            }
            let here = spot(at);
            if here == to {
                let mut way = vec![to];
                let mut at = at;
                while came_from[at] != usize::MAX {
                    at = came_from[at];
                    way.push(spot(at));
                }
                way.reverse();
                return Some(way);
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let Some(next) = self.step(here, dx, dy) else { continue };
                let diagonal = dx != 0 && dy != 0;
                if diagonal && !(self.walkable_spot((here.0, next.1)) && self.walkable_spot((next.0, here.1))) {
                    continue;
                }
                let spent = spent + if diagonal { DIAGONAL } else { STRAIGHT };
                let next_at = index(next);
                if spent < cost[next_at] {
                    cost[next_at] = spent;
                    came_from[next_at] = at;
                    open.push(Reverse((spent + estimate(next), Reverse(spent), next_at)));
                }
            }
        }
        None
    }

    /// The way from `from` to `to` as legs: the cells where it turns, each in a straight
    /// walkable line from the one before (see [`Self::in_sight`]) and at most [`MAX_LEG`]
    /// cells from it. `from` is not among them, and the last is `to`; none if they are the
    /// same cell. `None` if there is no way.
    pub fn way(&self, from: Spot, to: Spot) -> Option<Vec<Spot>> {
        self.way_avoiding(from, to, |_| false)
    }

    /// The same, with no turn on a cell `avoid` names where another one will do (`to` is
    /// always the last): a character that comes to rest on a portal goes through it.
    pub fn way_avoiding(&self, from: Spot, to: Spot, avoid: impl Fn(Spot) -> bool) -> Option<Vec<Spot>> {
        let path = self.path(from, to)?;
        let last = path.len() - 1;
        let fine = |at: usize| at == last || !avoid(path[at]);
        let mut legs = Vec::new();
        let mut anchor = 0;
        while anchor < last {
            let start = path[anchor];
            // The furthest cell of the path the character can walk to straight from here,
            // and the furthest of them that is fine to turn on.
            let mut next = anchor + 1;
            let mut turn = fine(next).then_some(next);
            for (ahead, &cell) in path.iter().enumerate().skip(anchor + 2) {
                if start.0.abs_diff(cell.0).max(start.1.abs_diff(cell.1)) > MAX_LEG {
                    break;
                }
                if self.in_sight(start, cell) {
                    next = ahead;
                    if fine(ahead) {
                        turn = Some(ahead);
                    }
                }
            }
            let next = turn.unwrap_or(next);
            legs.push(path[next]);
            anchor = next;
        }
        Some(legs)
    }

    /// Whether a character can walk in a straight line from the middle of `from` to the
    /// middle of `to`: every cell the line touches can be walked on, both cells where it
    /// passes exactly through a corner, and `to`. `from` itself is not looked at.
    pub fn in_sight(&self, from: Spot, to: Spot) -> bool {
        line(from, to).into_iter().skip(1).all(|spot| self.walkable_spot(spot))
    }

    fn walkable_spot(&self, (x, y): Spot) -> bool {
        self.is_walkable(x, y)
    }

    /// The cell one step from `here`, if it is on the map and can be walked on.
    fn step(&self, here: Spot, dx: i32, dy: i32) -> Option<Spot> {
        let x = u16::try_from(i32::from(here.0) + dx).ok()?;
        let y = u16::try_from(i32::from(here.1) + dy).ok()?;
        self.walkable_spot((x, y)).then_some((x, y))
    }
}

/// Every cell a straight line from the middle of `from` to the middle of `to` touches, in
/// order: where it passes exactly through a corner, both cells beside the corner as well.
fn line(from: Spot, to: Spot) -> Vec<Spot> {
    let (mut x, mut y) = (i32::from(from.0), i32::from(from.1));
    let (dx, dy) = (i32::from(to.0) - x, i32::from(to.1) - y);
    let (step_x, step_y) = (dx.signum(), dy.signum());
    let (nx, ny) = (dx.abs(), dy.abs());
    let spot = |x: i32, y: i32| (x as u16, y as u16);
    let mut cells = vec![spot(x, y)];
    let (mut ix, mut iy) = (0, 0);
    while ix < nx || iy < ny {
        // Which edge the line crosses next: compare (0.5 + ix) / nx with (0.5 + iy) / ny.
        let decision = (1 + 2 * ix) * ny - (1 + 2 * iy) * nx;
        if decision == 0 {
            // Through the corner: the cells on either side are touched too.
            cells.push(spot(x + step_x, y));
            cells.push(spot(x, y + step_y));
            x += step_x;
            y += step_y;
            ix += 1;
            iy += 1;
        } else if decision < 0 {
            x += step_x;
            ix += 1;
        } else {
            y += step_y;
            iy += 1;
        }
        cells.push(spot(x, y));
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid drawn as text: `#` cannot be walked on, anything else can.
    fn grid(rows: &[&str]) -> MapGrid {
        let (width, height) = (rows[0].len() as u16, rows.len() as u16);
        let mut entry = Vec::new();
        entry.extend_from_slice(&(width as i16).to_le_bytes());
        entry.extend_from_slice(&(height as i16).to_le_bytes());
        for row in rows {
            entry.extend(row.bytes().map(|cell| u8::from(cell == b'#')));
        }
        MapGrid::parse(&entry).unwrap()
    }

    /// Every step of a path is one cell, straight or diagonal, onto a cell that can be walked
    /// on, and a diagonal one does not cut a corner.
    fn assert_walkable(grid: &MapGrid, path: &[Spot]) {
        for pair in path.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            assert!(ax.abs_diff(bx) <= 1 && ay.abs_diff(by) <= 1, "{pair:?} is not one step");
            assert!(grid.is_walkable(bx, by), "{:?} is a wall", pair[1]);
            if ax != bx && ay != by {
                assert!(grid.is_walkable(ax, by) && grid.is_walkable(bx, ay), "{pair:?} cuts a corner");
            }
        }
    }

    #[test]
    fn a_way_goes_around_a_wall() {
        let map = grid(&[
            ".........", //
            "....#....",
            "....#....",
            "....#....",
            ".........",
        ]);
        let path = map.path((1, 2), (7, 2)).unwrap();
        assert_eq!((path[0], *path.last().unwrap()), ((1, 2), (7, 2)));
        assert_walkable(&map, &path);
        // Around the wall, not through it: as short as that can be.
        assert!(!path.contains(&(4, 2)));
        assert_eq!(path, [(1, 2), (2, 1), (3, 0), (4, 0), (5, 0), (6, 1), (7, 2)]);
    }

    #[test]
    fn a_corner_is_not_cut() {
        let map = grid(&[
            "..#", //
            "#..",
        ]);
        let path = map.path((0, 0), (2, 1)).unwrap();
        assert_walkable(&map, &path);
        assert_eq!(path, [(0, 0), (1, 0), (1, 1), (2, 1)]);
        // Between two walls that touch at a corner there is no way.
        let closed = grid(&[
            ".#", //
            "#.",
        ]);
        assert_eq!(closed.path((0, 0), (1, 1)), None);
    }

    #[test]
    fn there_is_no_way_into_a_wall_or_a_closed_room() {
        let map = grid(&[
            ".....", //
            ".###.", ".#.#.", ".###.",
        ]);
        assert_eq!(map.path((0, 0), (2, 2)), None, "a closed room");
        assert_eq!(map.path((0, 0), (1, 1)), None, "a wall");
        assert_eq!(map.path((0, 0), (9, 9)), None, "off the map");
        assert_eq!(map.way((0, 0), (0, 0)), Some(vec![]));
    }

    #[test]
    fn a_way_turns_elsewhere_than_on_cells_to_avoid() {
        let map = grid(&[
            ".........", //
            "....#....",
            "....#....",
            "....#....",
            ".........",
        ]);
        let plain = map.way((1, 2), (7, 2)).unwrap();
        let turn = plain[0];
        let avoiding = map.way_avoiding((1, 2), (7, 2), |cell| cell == turn).unwrap();
        assert!(!avoiding.contains(&turn), "{avoiding:?} turns on {turn:?}");
        assert_eq!(avoiding.last(), Some(&(7, 2)));
        // The goal is where it goes, avoided or not.
        assert_eq!(map.way_avoiding((0, 0), (3, 0), |_| true), Some(vec![(3, 0)]));
    }

    #[test]
    fn a_way_is_a_few_straight_legs_that_never_cross_a_wall() {
        let map = grid(&[
            "....................", //
            "..........#.........",
            "..........#.........",
            "..........#.........",
            "..........#.........",
            "....................",
        ]);
        let legs = map.way((2, 3), (17, 3)).unwrap();
        assert_eq!(legs.last(), Some(&(17, 3)));
        // Each leg is in sight of the one before, and short enough to be walked as told.
        let mut at = (2, 3);
        for &leg in &legs {
            assert!(map.in_sight(at, leg), "{at:?} to {leg:?} crosses a wall");
            assert!(at.0.abs_diff(leg.0).max(at.1.abs_diff(leg.1)) <= MAX_LEG);
            at = leg;
        }
        // It turns where it must, not at every cell.
        assert!(legs.len() <= 4, "{legs:?}");
    }

    #[test]
    fn a_long_straight_way_is_cut_into_legs() {
        let map = grid(&["........................................"]);
        let legs = map.way((0, 0), (39, 0)).unwrap();
        assert_eq!(legs, [(12, 0), (24, 0), (36, 0), (39, 0)]);
    }

    #[test]
    fn a_line_touches_every_cell_it_crosses() {
        assert_eq!(line((0, 0), (3, 0)), [(0, 0), (1, 0), (2, 0), (3, 0)]);
        // Exactly through corners: the cells beside them too.
        assert_eq!(line((0, 0), (2, 2)), [(0, 0), (1, 0), (0, 1), (1, 1), (2, 1), (1, 2), (2, 2)]);
        assert_eq!(line((2, 1), (0, 0)), [(2, 1), (1, 1), (1, 0), (0, 0)]);
        // A wall the line only grazes is still in the way.
        let map = grid(&[
            "...", //
            ".#.", "...",
        ]);
        assert!(!map.in_sight((0, 0), (2, 2)));
        assert!(map.in_sight((0, 0), (2, 0)));
    }
}
