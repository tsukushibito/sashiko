use serde::{Deserialize, Serialize};

/// Coordinates are local indices into a single lattice. Origins are measured
/// in lattice steps, so a shared point has just one conversion to metres.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridSpec {
    pub origin: [i32; 2],
    pub spacing_mm: u32,
    pub tile_cells: u16,
    pub tiles: [u16; 2],
}

pub type TileId = [u16; 2];

/// Validated dimensions for a resident window. Larger worlds must be paged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "GridSpec", into = "GridSpec")]
pub struct TerrainGrid(GridSpec);

impl From<TerrainGrid> for GridSpec {
    fn from(grid: TerrainGrid) -> Self {
        grid.0
    }
}

impl TryFrom<GridSpec> for TerrainGrid {
    type Error = &'static str;
    fn try_from(spec: GridSpec) -> Result<Self, Self::Error> {
        let grid = Self(spec);
        if !(1..=100_000).contains(&spec.spacing_mm)
            || !(1..=1024).contains(&spec.tile_cells)
            || spec.tiles.contains(&0)
            || grid.tile_count() > 4096
        {
            return Err("invalid terrain grid");
        }
        let [width, depth] = grid.dimensions();
        if width.checked_mul(depth).is_none_or(|n| n > 4097 * 4097)
            || spec
                .origin
                .into_iter()
                .zip([width, depth])
                .any(|(o, n)| i64::from(o) < -(1 << 21) || i64::from(o) + n as i64 > 1 << 21)
        {
            return Err("terrain window exceeds sample or coordinate budget");
        }
        Ok(grid)
    }
}

impl TerrainGrid {
    pub fn spec(self) -> GridSpec {
        self.0
    }
    pub fn spacing(self) -> f32 {
        self.0.spacing_mm as f32 / 1000.
    }
    pub fn cells(self) -> usize {
        self.0.tile_cells as usize
    }
    pub fn tile_count(self) -> usize {
        usize::from(self.0.tiles[0]) * usize::from(self.0.tiles[1])
    }
    pub fn tile_index(self, [x, z]: TileId) -> Option<usize> {
        let [w, d] = self.0.tiles;
        (x < w && z < d).then(|| z as usize * w as usize + x as usize)
    }
    pub fn tiles(self) -> impl ExactSizeIterator<Item = TileId> {
        let w = self.0.tiles[0] as usize;
        (0..self.tile_count()).map(move |i| [(i % w) as u16, (i / w) as u16])
    }
    pub fn tile_origin(self, id: TileId) -> [usize; 2] {
        id.map(|v| self.cells() * v as usize)
    }
    /// Half-open tile ownership, including the final outer edge. Compare
    /// against the actual world vertices. Subtracting the lattice origin
    /// first can round a point just before a boundary onto the next tile.
    pub fn tile_at(self, point: [f32; 2]) -> Option<TileId> {
        self.contains(point).then(|| {
            std::array::from_fn(|axis| {
                let mut lo = 0_u16;
                let mut hi = self.0.tiles[axis];
                while hi - lo > 1 {
                    let mid = lo + (hi - lo) / 2;
                    let edge = (self.0.origin[axis] as f32
                        + (self.cells() * usize::from(mid)) as f32)
                        * self.spacing();
                    if point[axis] < edge {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                lo
            })
        })
    }
    /// Vertex dimensions including the final east and south edges.
    pub fn dimensions(self) -> [usize; 2] {
        self.0.tiles.map(|n| usize::from(n) * self.cells() + 1)
    }
    pub fn sample_count(self) -> usize {
        let [w, d] = self.dimensions();
        w * d
    }
    pub fn world(self, ij: [usize; 2]) -> [f32; 2] {
        std::array::from_fn(|k| (self.0.origin[k] as f32 + ij[k] as f32) * self.spacing())
    }
    pub fn lattice(self, xz: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|k| xz[k] / self.spacing() - self.0.origin[k] as f32)
    }
    pub fn bounds(self) -> [[f32; 2]; 2] {
        [
            self.world([0; 2]),
            self.world(self.dimensions().map(|n| n - 1)),
        ]
    }
    pub fn contains(self, [x, z]: [f32; 2]) -> bool {
        let [[x0, z0], [x1, z1]] = self.bounds();
        x >= x0 && x <= x1 && z >= z0 && z <= z1
    }
}
