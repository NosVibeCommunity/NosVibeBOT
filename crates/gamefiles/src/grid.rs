//! The cell grid of a map: which cells can be walked on.
//!
//! An entry of `NStcData.NOS` is an `i16` width, an `i16` height and one flag byte per
//! cell, row by row (`index = y * width + x`). The client tests two of the flags; what the
//! others mean is not known. See taletool's `docs/formats/map-cell-flags.md`.

/// The client does not let anyone walk onto the cell.
const BLOCKED: u8 = 0x01;
/// Monsters standing on the cell do not attack by themselves.
const NO_AGGRO: u8 = 0x08;

/// The cells of one map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGrid {
    pub width: u16,
    pub height: u16,
    /// The flag byte of every cell, row by row.
    cells: Vec<u8>,
}

impl MapGrid {
    /// Reads an entry of `NStcData.NOS`; `None` if it is not a grid.
    pub fn parse(entry: &[u8]) -> Option<Self> {
        let header = entry.get(..4)?;
        let width = u16::try_from(i16::from_le_bytes([header[0], header[1]])).ok()?;
        let height = u16::try_from(i16::from_le_bytes([header[2], header[3]])).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let cells = entry.get(4..4 + usize::from(width) * usize::from(height))?.to_vec();
        Some(Self { width, height, cells })
    }

    /// The flag byte of a cell; `None` outside the map.
    fn flags(&self, x: u16, y: u16) -> Option<u8> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.cells[usize::from(y) * usize::from(self.width) + usize::from(x)])
    }

    /// Whether a character can stand on the cell. Cells outside the map cannot be walked on.
    pub fn is_walkable(&self, x: u16, y: u16) -> bool {
        self.flags(x, y).is_some_and(|flags| flags & BLOCKED == 0)
    }

    /// Whether monsters on the cell leave players alone until attacked.
    pub fn is_aggro_free(&self, x: u16, y: u16) -> bool {
        self.flags(x, y).is_some_and(|flags| flags & NO_AGGRO != 0)
    }

    /// Every cell, row by row, as whether it can be walked on.
    pub fn walkable_cells(&self) -> impl Iterator<Item = bool> + '_ {
        self.cells.iter().map(|flags| flags & BLOCKED == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cells_row_by_row() {
        // 2 x 2: (0,0) free, (1,0) blocked, (0,1) free without aggro, (1,1) free.
        let grid = MapGrid::parse(&[2, 0, 2, 0, 0x00, 0x01, 0x08, 0x00]).unwrap();
        assert!(grid.is_walkable(0, 0));
        assert!(!grid.is_walkable(1, 0));
        assert!(grid.is_walkable(0, 1) && grid.is_aggro_free(0, 1));
        assert!(!grid.is_walkable(2, 0));
        assert!(MapGrid::parse(&[2, 0, 2, 0, 0x00]).is_none());
        assert!(MapGrid::parse(&[0, 0, 2, 0]).is_none());
    }
}
