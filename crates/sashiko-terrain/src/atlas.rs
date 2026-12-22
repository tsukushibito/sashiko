//! World addressing independent of the bounded resident lattice. Coarse
//! samples at 8 m and near samples at 0.5 m share exactly the same metres.
use super::{GridSpec, TerrainGrid, TileId};
use serde::{Deserialize, Serialize};

pub const SECTOR_METRES: u16 = 64;
pub const DETAIL_CELLS: u16 = 128;
pub const OVERVIEW_CELLS: u16 = 8;
pub const DOWNSAMPLE: usize = (DETAIL_CELLS / OVERVIEW_CELLS) as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TerrainGrid", into = "TerrainGrid")]
pub struct AtlasLayout(TerrainGrid);

impl TryFrom<TerrainGrid> for AtlasLayout {
    type Error = &'static str;
    fn try_from(grid: TerrainGrid) -> Result<Self, Self::Error> {
        let s = grid.spec();
        if s.tiles[0] != s.tiles[1]
            || !(4..=64).contains(&s.tiles[0])
            || s.tile_cells != OVERVIEW_CELLS
            || s.spacing_mm != 8000
        {
            return Err("invalid terrain atlas layout");
        }
        let atlas = Self(grid);
        for corner in [[0, 0], s.tiles.map(|n| n - 1)] {
            atlas.window(corner, [1; 2])?;
        }
        Ok(atlas)
    }
}

impl From<AtlasLayout> for TerrainGrid {
    fn from(layout: AtlasLayout) -> Self {
        layout.0
    }
}

impl AtlasLayout {
    /// Origin in 64 m sectors. The coarse representation is a small grid,
    /// even when the full resolution lattice would exceed 67 million sites.
    pub fn new(origin: [i32; 2], side: u16) -> Result<Self, &'static str> {
        let scale = |x: i32| {
            x.checked_mul(i32::from(OVERVIEW_CELLS))
                .ok_or("atlas origin")
        };
        let grid = TerrainGrid::try_from(GridSpec {
            origin: [scale(origin[0])?, scale(origin[1])?],
            tile_cells: OVERVIEW_CELLS,
            spacing_mm: 8000,
            tiles: [side; 2],
        })?;
        Self::try_from(grid)
    }
    pub fn grid(self) -> TerrainGrid {
        self.0
    }
    pub fn side(self) -> u16 {
        self.0.spec().tiles[0]
    }
    pub fn overview(self) -> TerrainGrid {
        GridSpec {
            tile_cells: self.side() * OVERVIEW_CELLS,
            tiles: [1; 2],
            ..self.0.spec()
        }
        .try_into()
        .unwrap()
    }
    pub fn window(self, origin: TileId, size: [u16; 2]) -> Result<TerrainGrid, &'static str> {
        if !(0..2).all(|d| u32::from(origin[d]) + u32::from(size[d]) <= u32::from(self.side())) {
            return Err("terrain window outside atlas");
        }
        let lattice = self.0.spec().origin;
        GridSpec {
            origin: std::array::from_fn(|d| {
                lattice[d] * DOWNSAMPLE as i32 + i32::from(origin[d]) * i32::from(DETAIL_CELLS)
            }),
            tiles: size,
            tile_cells: DETAIL_CELLS,
            spacing_mm: 500,
        }
        .try_into()
    }
    /// Return an owning sector including the closed outer edge.
    pub fn sector(self, point: [f32; 2]) -> Option<TileId> {
        self.0.tile_at(point)
    }
    pub fn focus(self, point: [f32; 2], width: u16) -> Option<TileId> {
        if !(1..=self.side()).contains(&width) {
            return None;
        }
        self.sector(point)
            .map(|id| id.map(|v| v.saturating_sub(width / 2).min(self.side() - width)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sector_at_the_last_float_before_an_edge_survives_rebasing() {
        let layout = AtlasLayout::new([-32; 2], 64).unwrap();
        let near = layout.window([55, 17], [9, 4]).unwrap();
        let x = 1895.8953;
        let z = -832_f32;
        assert_eq!(layout.sector([x, z.next_down()]), Some([61, 18]));
        assert_eq!(near.tile_at([x, z.next_down()]), Some([6, 1]));
        for v in [z, z.next_up()] {
            assert_eq!(layout.sector([x, v]), Some([61, 19]));
            assert_eq!(near.tile_at([x, v]), Some([6, 2]));
        }
        let [a, b] = layout.grid().bounds();
        assert_eq!(layout.sector(a), Some([0; 2]));
        assert_eq!(layout.sector(b), Some([63; 2]));
        assert_eq!(layout.sector([a[0].next_down(), 0.]), None);
        assert_eq!(layout.sector([b[0].next_up(), 0.]), None);
        assert_eq!(layout.sector([f32::NAN, 0.]), None);
    }
}
