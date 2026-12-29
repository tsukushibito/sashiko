//! Shared projection and packed candidate lists for indirect shadow capsules.
use crate::{
    core::graph::{GraphError, ImageDesc},
    geometry::ShadowCapsule,
};

pub const GRID: usize = 16;
pub const TILES: usize = GRID * GRID;

#[cfg(feature = "memory-profiling")]
#[derive(Clone, Copy, Debug, Default)]
pub struct ShadowTileStats {
    pub active_capsules: usize,
    pub candidate_indices: usize,
    pub busiest_tile: usize,
}

/// One RGBA32F texel per tile stores the start and count of its index range.
/// Indices address three-texel capsule records. Integer texel addresses are
/// limited to the exactly representable f32 range at the preparation boundary.
pub struct Workspace {
    #[cfg(feature = "memory-profiling")]
    pub stats: ShadowTileStats,
    pub desc: ImageDesc,
    pub light_tail: Option<ImageDesc>,
    pub bytes: Vec<u8>,
    rectangles: Vec<[[usize; 2]; 2]>,
    capacity: usize,
}

impl Workspace {
    pub fn new(capacity: usize, light_tail: Option<ImageDesc>) -> Result<Self, GraphError> {
        let texels = capacity
            .checked_mul(3 + TILES / 4)
            .and_then(|n| n.checked_add(1 + TILES))
            .filter(|&n| n <= 1 << 22)
            .ok_or_else(|| GraphError::invalid_input("indirect shadow image address overflow"))?;
        let width = texels
            .min(1024)
            .max(light_tail.map_or(0, |d| d.width as usize));
        let height = (texels.div_ceil(width) as u32)
            .checked_add(light_tail.map_or(0, |d| d.height))
            .ok_or_else(|| GraphError::invalid_input("indirect shadow table height overflow"))?;
        let desc = ImageDesc::rgba32_float(width as u32, height);
        let size = desc
            .byte_len()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| GraphError::invalid_input("indirect shadow table size overflow"))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| GraphError::invalid_input("indirect shadow upload allocation failed"))?;
        bytes.resize(size, 0);
        let mut rectangles = Vec::new();
        rectangles
            .try_reserve_exact(capacity)
            .map_err(|_| GraphError::invalid_input("indirect shadow bounds allocation failed"))?;
        let mut result = Self {
            #[cfg(feature = "memory-profiling")]
            stats: Default::default(),
            desc,
            bytes,
            rectangles,
            capacity,
            light_tail,
        };
        if let Some(lights) = light_tail {
            // Reserved components of tile zero locate the local-light records
            // for a combined Forward+ resolve. Tile updates write only x/y.
            result.word(6, lights.width as f32);
            result.word(7, lights.height as f32);
        }
        Ok(result)
    }

    fn word(&mut self, index: usize, value: f32) {
        self.bytes[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
}

// Project a conservative world AABB. Crossing the eye plane covers all tiles.
pub fn tile_bounds(c: ShadowCapsule, matrix: &[[f32; 4]; 4]) -> Option<[[usize; 2]; 2]> {
    let [a, b] = c.endpoints();
    let radius = 6. * f64::from(c.radius());
    box_tiles(
        std::array::from_fn(|j| f64::from(a[j].min(b[j])) - radius),
        std::array::from_fn(|j| f64::from(a[j].max(b[j])) + radius),
        matrix,
    )
}
/// Project a non-capsule volume into the same tile layout.
pub fn box_tiles(lo: [f64; 3], hi: [f64; 3], matrix: &[[f32; 4]; 4]) -> Option<[[usize; 2]; 2]> {
    let mut lower = [f64::INFINITY; 2];
    let mut upper = [f64::NEG_INFINITY; 2];
    let mut max_w = f64::NEG_INFINITY;
    let mut before_near = true;
    let mut beyond_far = true;
    let mut crosses_projection_limit = false;
    for corner in 0..8 {
        let point: [f64; 3] =
            std::array::from_fn(|j| if corner & (1 << j) == 0 { lo[j] } else { hi[j] });
        let clip = |row: usize| {
            f64::from(matrix[3][row])
                + (0..3)
                    .map(|j| point[j] * f64::from(matrix[j][row]))
                    .sum::<f64>()
        };
        let w = clip(3);
        let z = clip(2);
        let tolerance = 1e-6 * (1.0 + z.abs() + w.abs());
        before_near &= z < -tolerance;
        beyond_far &= z > w + tolerance;
        max_w = max_w.max(w);
        if w <= 1e-8 {
            crosses_projection_limit = true;
            continue;
        }
        for j in 0..2 {
            let v = (clip(j) / w + 1.0) * (GRID as f64 / 2.0);
            lower[j] = lower[j].min(v - 1e-4);
            upper[j] = upper[j].max(v + 1e-4);
        }
    }
    if max_w <= 0.0 || before_near || beyond_far {
        return None;
    }
    if crosses_projection_limit {
        return Some([[0, 0], [GRID - 1, GRID - 1]]);
    }
    if (0..2).any(|j| upper[j] < 0.0 || lower[j] >= GRID as f64) {
        return None;
    }
    Some([lower, upper].map(|xy| xy.map(|v| (v as usize).min(GRID - 1))))
}

impl Workspace {
    /// Supply direction and anisotropy per visible midpoint. None skips it.
    /// Returns false for an empty list. Ignore the previous bytes then.
    pub fn encode(
        &mut self,
        matrix: &[[f32; 4]; 4],
        extent: [u32; 2],
        direction: impl FnMut([f32; 3]) -> Option<[f32; 4]>,
        capsules: &[ShadowCapsule],
    ) -> Result<bool, GraphError> {
        self.encode_with(matrix, extent, direction, capsules, std::iter::empty())
    }

    /// Append additional three-texel records using the same tile list.
    pub fn encode_with(
        &mut self,
        matrix: &[[f32; 4]; 4],
        extent: [u32; 2],
        mut direction: impl FnMut([f32; 3]) -> Option<[f32; 4]>,
        capsules: &[ShadowCapsule],
        extra: impl Iterator<Item = TileRecord>,
    ) -> Result<bool, GraphError> {
        self.rectangles.clear();
        #[cfg(feature = "memory-profiling")]
        {
            self.stats = Default::default();
        }
        let mut counts = [0usize; TILES];
        let projected = capsules.iter().filter_map(|&c| {
            let bounds = tile_bounds(c, matrix)?;
            let [a, b] = c.endpoints();
            let light = direction(std::array::from_fn(|i| 0.5 * a[i] + 0.5 * b[i]))?;
            Some(TileRecord {
                bounds,
                texels: [
                    [a[0], a[1], a[2], c.radius()],
                    [b[0], b[1], b[2], 0.],
                    light,
                ],
            })
        });
        for TileRecord {
            bounds: [lo, hi],
            texels,
        } in projected.chain(extra)
        {
            if (0..2).any(|j| lo[j] > hi[j] || hi[j] >= GRID) {
                return Err(GraphError::invalid_input("invalid shadow tile bounds"));
            }
            let index = self.rectangles.len();
            if index == self.capacity {
                return Err(GraphError::capacity_error(
                    crate::core::graph::GraphCapacityKind::InputRecords(
                        "visible indirect shadow capsules",
                    ),
                    self.capacity,
                    Some(index + 1),
                ));
            }
            self.rectangles.push([lo, hi]);
            let record = texels.into_iter().flatten();
            for (j, value) in record.enumerate() {
                self.word(4 * (1 + TILES + 3 * index) + j, value);
            }
            for y in lo[1]..=hi[1] {
                for count in &mut counts[y * GRID + lo[0]..=y * GRID + hi[0]] {
                    *count += 1;
                }
            }
        }
        #[cfg(feature = "memory-profiling")]
        {
            self.stats = ShadowTileStats {
                active_capsules: self.rectangles.len(),
                candidate_indices: counts.iter().sum(),
                busiest_tile: counts.iter().copied().max().unwrap_or(0),
            };
        }
        if self.rectangles.is_empty() {
            return Ok(false);
        }
        self.word(0, GRID as f32 / extent[0] as f32);
        self.word(1, GRID as f32 / extent[1] as f32);
        self.word(2, extent[0] as f32);
        self.word(3, extent[1] as f32);
        let mut next = 4 * (1 + TILES + self.rectangles.len() * 3);
        let mut cursors = [0usize; TILES];
        for (tile, count) in counts.into_iter().enumerate() {
            cursors[tile] = next;
            self.word(4 * (tile + 1), next as f32);
            self.word(4 * (tile + 1) + 1, count as f32);
            next += count;
        }
        for i in 0..self.rectangles.len() {
            let [lo, hi] = self.rectangles[i];
            for y in lo[1]..=hi[1] {
                for cursor in &mut cursors[y * GRID + lo[0]..=y * GRID + hi[0]] {
                    self.word(*cursor, (1 + TILES + 3 * i) as f32);
                    *cursor += 1;
                }
            }
        }
        Ok(true)
    }
}

/// A projected influence with renderer-specific payload.
pub struct TileRecord {
    pub bounds: [[usize; 2]; 2],
    pub texels: [[f32; 4]; 3],
}
