use super::{HeightGrid, TerrainGrid, TileId, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The four normalized weights are stone, bare soil, vegetation and gravel.
/// Flow is a horizontal velocity in m/s, not an offset in texture space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainSample {
    pub elevation: f32,
    pub soil_depth: f32,
    pub hardness: f32,
    pub permeability: f32,
    pub material: [u8; 4],
    /// Manual ground-cover weights. The unassigned fraction is automatic.
    #[serde(default)]
    pub cover: [u8; 5],
    pub river_depth: f32,
    pub flow: [f32; 2],
}

impl TerrainSample {
    pub fn soil(elevation: f32) -> Self {
        Self {
            elevation,
            soil_depth: 1.,
            hardness: 0.5,
            permeability: 0.5,
            material: [0, 255, 0, 0],
            cover: [0; 5],
            river_depth: 0.,
            flow: [0.; 2],
        }
    }
    pub fn valid(&self) -> bool {
        self.elevation.abs() <= 100_000.
            && (0. ..=10000.).contains(&self.soil_depth)
            && (0. ..=1.).contains(&self.hardness)
            && (0. ..=1.).contains(&self.permeability)
            && self.cover.map(u16::from).iter().sum::<u16>() <= 255
            && self.material.map(u16::from).iter().sum::<u16>() == 255
            && (0. ..=10000.).contains(&self.river_depth)
            && self.flow.iter().all(|v| v.abs() <= 1000.)
    }
}

/// Immutable inclusive vertex patch. Only the boundary is duplicated between
/// neighbours. The pair is checked before a new snapshot can be published.
#[derive(Debug, PartialEq)]
pub struct TerrainTile(Box<[TerrainSample]>);

impl TerrainTile {
    pub fn new(grid: TerrainGrid, mut samples: Vec<TerrainSample>) -> Result<Self, &'static str> {
        if samples.len() != (grid.cells() + 1).pow(2) {
            return Err("terrain tile dimensions");
        }
        for s in &mut samples {
            if !s.valid() {
                return Err("invalid terrain sample");
            }
            // Canonicalize negative zero for byte-identical incremental cooks.
            for f in [
                &mut s.elevation,
                &mut s.soil_depth,
                &mut s.hardness,
                &mut s.permeability,
                &mut s.river_depth,
            ]
            .into_iter()
            .chain(&mut s.flow)
            {
                if *f == 0. {
                    *f = 0.;
                }
            }
        }
        Ok(Self(samples.into_boxed_slice()))
    }

    pub fn sample(
        grid: TerrainGrid,
        id: TileId,
        mut read: impl FnMut([usize; 2]) -> TerrainSample,
    ) -> Result<Self, &'static str> {
        grid.tile_index(id).ok_or("tile outside terrain")?;
        let [x, z] = grid.tile_origin(id);
        let n = grid.cells();
        let mut samples = Vec::with_capacity((n + 1).pow(2));
        for j in z..=z + n {
            for i in x..=x + n {
                samples.push(read([i, j]));
            }
        }
        Self::new(grid, samples)
    }
    pub fn samples(&self) -> &[TerrainSample] {
        &self.0
    }
}

#[derive(Clone, Debug)]
pub struct TerrainSnapshot {
    grid: TerrainGrid,
    generation: u64,
    tiles: Arc<[Arc<TerrainTile>]>,
}

#[derive(Debug, Clone, Copy)]
pub struct TerrainQuery {
    pub elevation: f32,
    pub normal: Vec3,
    pub slope_rad: f32,
    pub curvature: f32,
    pub material: [f32; 4],
    pub cover: [f32; 5],
    pub hardness: f32,
    pub permeability: f32,
    pub soil_depth: f32,
    pub river_depth: f32,
    pub flow: [f32; 2],
}

impl TerrainSnapshot {
    pub fn from_tiles(
        grid: TerrainGrid,
        generation: u64,
        tiles: Vec<Arc<TerrainTile>>,
    ) -> Result<Self, &'static str> {
        let s = grid.cells() + 1;
        if tiles.len() != grid.tile_count() || tiles.iter().any(|t| t.0.len() != s * s) {
            return Err("incomplete terrain snapshot");
        }
        let w = grid.spec().tiles[0] as usize;
        for (i, t) in tiles.iter().enumerate() {
            if i >= w && tiles[i - w].0[s * (s - 1)..] != t.0[..s]
                || i % w != 0 && (0..s).any(|j| tiles[i - 1].0[(j + 1) * s - 1] != t.0[j * s])
            {
                return Err("mismatched terrain seam");
            }
        }
        Ok(Self {
            grid,
            generation,
            tiles: tiles.into(),
        })
    }

    pub fn from_fn(
        grid: TerrainGrid,
        generation: u64,
        mut read: impl FnMut([usize; 2]) -> TerrainSample,
    ) -> Result<Self, &'static str> {
        let tiles = grid
            .tiles()
            .map(|id| TerrainTile::sample(grid, id, &mut read).map(Arc::new))
            .collect::<Result<_, _>>()?;
        Self::from_tiles(grid, generation, tiles)
    }
    pub fn grid(&self) -> TerrainGrid {
        self.grid
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn tiles(&self) -> &[Arc<TerrainTile>] {
        &self.tiles
    }
    pub fn tile(&self, id: TileId) -> Option<&Arc<TerrainTile>> {
        self.grid.tile_index(id).map(|i| &self.tiles[i])
    }
    pub fn mesh(&self, id: TileId) -> Result<HeightGrid, &'static str> {
        let data = self.tile(id).ok_or("tile outside terrain")?;
        let [i, j] = self.grid.tile_origin(id);
        HeightGrid::from_vertices(self.grid.spec().tile_cells, |x, z| {
            let [wx, wz] = self.grid.world([i + x as usize, j + z as usize]);
            Vec3::new(
                wx,
                data.0[z as usize * (self.grid.cells() + 1) + x as usize].elevation,
                wz,
            )
        })
    }
    /// Read a lattice vertex. Panics outside the inclusive vertex window.
    pub fn vertex(&self, [x, z]: [usize; 2]) -> TerrainSample {
        let n = self.grid.cells();
        let [w, d] = self.grid.spec().tiles.map(usize::from);
        let (u, v) = ((x / n).min(w - 1), (z / n).min(d - 1));
        assert!(x <= w * n && z <= d * n);
        self.tiles[v * w + u].0[(z - v * n) * (n + 1) + (x - u * n)]
    }

    pub(crate) fn cell_at(&self, p: [f32; 2]) -> Option<[usize; 2]> {
        let g = self.grid;
        if !g.contains(p) {
            return None;
        }
        let dims = g.dimensions();
        let local = g.lattice(p);
        let mut a: [usize; 2] = std::array::from_fn(|k| (local[k] as usize).min(dims[k] - 2));
        // Use the same rounded positions as the mesh, including non-binary strides.
        let lo = g.world(a);
        let hi = g.world(a.map(|i| i + 1));
        for k in 0..2 {
            if p[k] < lo[k] {
                a[k] = a[k].saturating_sub(1);
            } else if p[k] > hi[k] {
                a[k] = (a[k] + 1).min(dims[k] - 2);
            }
        }
        Some(a)
    }
    fn triangle(&self, p: [f32; 2]) -> Option<([[usize; 2]; 3], [f32; 3])> {
        let a = self.cell_at(p)?;
        let [x, z] = a;
        let lo = self.grid.world(a);
        let hi = self.grid.world([x + 1, z + 1]);
        let [u, v]: [f32; 2] =
            std::array::from_fn(|k| ((p[k] - lo[k]) / (hi[k] - lo[k])).clamp(0., 1.));
        if u + v <= 1. {
            Some(([a, [x + 1, z], [x, z + 1]], [1. - (u + v), u, v]))
        } else {
            Some((
                [[x + 1, z + 1], [x, z + 1], [x + 1, z]],
                [u + v - 1., 1. - u, 1. - v],
            ))
        }
    }
    pub fn height(&self, p: [f32; 2]) -> Option<f32> {
        let (at, w) = self.triangle(p)?;
        let [a, b, c] = at.map(|v| self.vertex(v).elevation);
        Some(a * w[0] + b * w[1] + c * w[2])
    }
    /// Elevation and authored channel depth on the same face. Rain
    /// and contacts do not require derivatives or material weights.
    pub fn bed_and_depth(&self, p: [f32; 2]) -> Option<(f32, f32)> {
        let (at, w) = self.triangle(p)?;
        let s = at.map(|v| self.vertex(v));
        let mix = |[a, b, c]: [f32; 3]| a * w[0] + b * w[1] + c * w[2];
        Some((mix(s.map(|v| v.elevation)), mix(s.map(|v| v.river_depth))))
    }
    /// Same triangle and interpolation as query(), without gathering slope,
    /// curvature or materials for each drainage vertex.
    pub(crate) fn river_depth(&self, p: [f32; 2]) -> Option<f32> {
        let (at, w) = self.triangle(p)?;
        let [a, b, c] = at.map(|v| self.vertex(v).river_depth);
        Some(a * w[0] + b * w[1] + c * w[2])
    }
    /// Elevation derivatives along X and Z followed by the Laplacian in 1/m.
    /// Differences cross internal tile boundaries. Uses one-sided slopes at the outer edge.
    pub fn gradient(&self, [x, z]: [usize; 2]) -> [f32; 3] {
        let [w, d] = self.grid.dimensions();
        let [a, b, c, e] = [
            [x.saturating_sub(1), z],
            [(x + 1).min(w - 1), z],
            [x, z.saturating_sub(1)],
            [x, (z + 1).min(d - 1)],
        ]
        .map(|p| self.vertex(p).elevation);
        let h = self.vertex([x, z]).elevation;
        let r = self.grid.spacing();
        let edge_x = x == 0 || x + 1 == w;
        let edge_z = z == 0 || z + 1 == d;
        let dx = (b - a) / if edge_x { r } else { r * 2. };
        let dz = (e - c) / if edge_z { r } else { r * 2. };
        let lx = if edge_x { 0. } else { (b - h) + (a - h) };
        let lz = if edge_z { 0. } else { (e - h) + (c - h) };
        [dx, dz, (lx + lz) / (r * r)]
    }
    pub fn normal(&self, at: [usize; 2]) -> Vec3 {
        let [dx, dz, _] = self.gradient(at);
        Vec3::new(-dx, 1., -dz).normalize_or_zero()
    }
    /// Per-vertex mesh preparation doesn't need curvature or central
    /// derivatives. Keep the same diagonal and blend order as a full query.
    pub fn rock_weight(&self, p: [f32; 2]) -> Option<f32> {
        let (at, w) = self.triangle(p)?;
        let [a, b, c] = at.map(|v| self.vertex(v).material[0] as f32);
        Some((a * w[0] + b * w[1] + c * w[2]) / 255.)
    }
    pub fn flow_at(&self, p: [f32; 2]) -> Option<[f32; 2]> {
        let (at, w) = self.triangle(p)?;
        let [a, b, c] = at.map(|v| self.vertex(v).flow);
        Some(std::array::from_fn(|i| {
            a[i] * w[0] + b[i] * w[1] + c[i] * w[2]
        }))
    }
    /// Piecewise triangular elevations and interpolated central derivatives.
    /// Use vertex normals for shading and the mesh faces for rigid contacts.
    pub fn query(&self, p: [f32; 2]) -> Option<TerrainQuery> {
        let (at, w) = self.triangle(p)?;
        let s = at.map(|v| self.vertex(v));
        let gradient = at.map(|v| self.gradient(v));
        let mix = |[a, b, c]: [f32; 3]| a * w[0] + b * w[1] + c * w[2];
        let [dx, dz, curvature]: [f32; 3] = std::array::from_fn(|k| mix(gradient.map(|g| g[k])));
        Some(TerrainQuery {
            elevation: mix(s.map(|p| p.elevation)),
            normal: Vec3::new(-dx, 1., -dz).normalize_or_zero(),
            slope_rad: dx.hypot(dz).atan(),
            curvature,
            cover: std::array::from_fn(|k| mix(s.map(|p| p.cover[k] as f32)) / 255.),
            material: std::array::from_fn(|k| mix(s.map(|p| p.material[k] as f32)) / 255.),
            hardness: mix(s.map(|p| p.hardness)),
            permeability: mix(s.map(|p| p.permeability)),
            soil_depth: mix(s.map(|p| p.soil_depth)),
            river_depth: mix(s.map(|p| p.river_depth)),
            flow: std::array::from_fn(|k| mix(s.map(|p| p.flow[k]))),
        })
    }
}

/// Rebuild contacts only for height changes. Shading also reads the first
/// interior row of adjacent patches for central differences. Drainage must
/// propagate through the catchment rather than stopping at this tile list.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct TerrainChangeSet {
    pub samples: Vec<TileId>,
    pub shading: Vec<TileId>,
    pub collision: Vec<TileId>,
    pub drainage: Vec<TileId>,
    /// Geological or construction state, including changed protection masks.
    pub bedrock: Vec<TileId>,
    /// Owners of changed rock groups, separate from the bed's triangle patches.
    pub rocks: super::RockChanges,
}

impl TerrainChangeSet {
    pub fn between(old: &TerrainSnapshot, new: &TerrainSnapshot) -> Self {
        let g = new.grid;
        let mut changes = Self::default();
        let mut shade = vec![false; g.tile_count()];
        for (i, id) in g.tiles().enumerate() {
            let mut heights = old.grid != g;
            let mut water = heights;
            let mut halo = [false; 4];
            if !heights {
                let a = &old.tiles[i];
                let b = &new.tiles[i];
                if Arc::ptr_eq(a, b) || a == b {
                    continue;
                }
                let stride = g.cells() + 1;
                for (k, (p, q)) in a.0.iter().zip(b.0.iter()).enumerate() {
                    if p.elevation != q.elevation {
                        heights = true;
                        // Central derivatives at a shared vertex read one
                        // sample into its neighbour. Any change on the edge
                        // itself is already owned by both tiles.
                        let (x, z) = (k % stride, k / stride);
                        halo[0] |= x == 1;
                        halo[1] |= x + 2 == stride;
                        halo[2] |= z == 1;
                        halo[3] |= z + 2 == stride;
                    }
                    water |= p.river_depth != q.river_depth
                        || p.flow != q.flow
                        || p.permeability != q.permeability
                        || p.soil_depth != q.soil_depth;
                }
            }
            changes.samples.push(id);
            shade[i] = true;
            if heights || water {
                changes.drainage.push(id);
            }
            if heights {
                changes.collision.push(id);
                let [x, z] = id;
                for (dirty, near) in halo.into_iter().zip([
                    [x.wrapping_sub(1), z],
                    [x + 1, z],
                    [x, z.wrapping_sub(1)],
                    [x, z + 1],
                ]) {
                    if dirty && let Some(k) = g.tile_index(near) {
                        shade[k] = true;
                    }
                }
            }
        }
        changes.shading.extend(
            g.tiles()
                .zip(shade)
                .filter_map(|(id, dirty)| dirty.then_some(id)),
        );
        changes
    }
}

#[cfg(test)]
mod tests;
