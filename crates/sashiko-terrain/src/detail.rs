//! Selective subdivision of a resident height field. The indexed faces are
//! authoritative for rendering, collision and CPU queries. There is no
//! camera-dependent displacement or separate collision approximation.
use super::{TerrainChangeSet, TerrainGrid, TerrainSnapshot, TileId, Vec3};
use std::{collections::BTreeMap, ops::Range};

mod archive;
mod build;
mod pools;
mod sheet;
pub use pools::{
    Depression, DrainagePlan, PoolFace, PoolNetwork, PoolOutlet, PoolSample, PoolShare,
};
pub use sheet::WaterSheet;

/// Segment count on each side of a base cell. The coarser neighbour
/// supplies transition faces wherever two resolutions meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailLevel {
    Base = 1,
    Quarter = 4,
    Eighth = 8,
}

/// Input to a relief recipe. Coordinates on a shared edge use the same
/// global cell and fraction, whichever tile is being prepared.
#[derive(Clone, Copy, Debug)]
pub struct DetailSite {
    pub cell: [usize; 2],
    pub fraction: [f32; 2],
    pub world: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundRelief {
    pub elevation: f32,
    /// Wheel compaction, from undisturbed soil (0) to rut centre (1).
    pub compaction: f32,
}

/// A point on one detailed triangle. Reuse its barycentric coordinates for
/// any water sheets prepared from the same immutable surface.
#[derive(Debug, Clone, Copy)]
pub struct DetailHit {
    pub ground: GroundRelief,
    key: u32,
    bc: [f32; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetailTile {
    points: Vec<Vec3>,
    normals: Vec<Vec3>,
    wear: Vec<f32>,
    faces: Vec<[u32; 3]>,
    cells: Vec<Range<u32>>,
}

impl DetailTile {
    pub fn vertices(&self) -> &[Vec3] {
        &self.points
    }
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.faces
    }
    pub fn normals(&self) -> &[Vec3] {
        &self.normals
    }
    pub fn compaction(&self) -> &[f32] {
        &self.wear
    }
}

#[derive(Clone, Debug)]
pub struct TerrainDetail {
    base: TerrainSnapshot,
    tiles: std::sync::Arc<[DetailTile]>,
}

impl TerrainDetail {
    /// Refine selected cells into 4×4 or 8×8 quads. Coarse neighbours fan out to
    /// the exact edge vertices. The budget includes all transition faces.
    /// The recipe is called during preparation, including for coarse corners
    /// touching a refined cell. It must return the same value at equal sites.
    pub fn sample(
        base: &TerrainSnapshot,
        max_triangles: usize,
        refine: impl FnMut([usize; 2]) -> DetailLevel,
        relief: impl FnMut(DetailSite) -> GroundRelief,
    ) -> Result<Self, &'static str> {
        build::prepare(base, max_triangles, refine, relief, None)
    }

    /// Incremental variant of sample. Mark every base vertex influenced by
    /// the old or new recipe, including the input stencil of the relief
    /// function. A one-cell halo protects edge fans and diagonal neighbours.
    /// Coarse and detailed surface data must use the same grid as before.
    pub fn resample(
        &self,
        base: &TerrainSnapshot,
        max_triangles: usize,
        changed: &[bool],
        refine: impl FnMut([usize; 2]) -> DetailLevel,
        relief: impl FnMut(DetailSite) -> GroundRelief,
    ) -> Result<TerrainDetail, &'static str> {
        let [w, h] = base.grid().dimensions();
        if self.base.grid() != base.grid() || changed.len() != w * h {
            return Err("incompatible relief mask");
        }
        build::prepare(base, max_triangles, refine, relief, Some((self, changed)))
    }

    /// Reuse immutable collision geometry for a surface-only edit.
    pub fn with_materials(&self, base: &TerrainSnapshot) -> Result<Self, &'static str> {
        if base.grid() != self.base.grid()
            || base.tiles().iter().zip(self.base.tiles()).any(|(a, b)| {
                !std::sync::Arc::ptr_eq(a, b)
                    && a.samples().iter().zip(b.samples()).any(|(a, b)| {
                        let mut p = *a;
                        p.cover = b.cover;
                        p.material = b.material;
                        p != *b
                    })
            })
        {
            return Err("material update changed physical samples");
        }
        Ok(Self {
            base: base.clone(),
            tiles: self.tiles.clone(),
        })
    }
    pub fn shares_geometry(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.tiles, &other.tiles)
    }
    pub fn base(&self) -> &TerrainSnapshot {
        &self.base
    }
    pub fn tile(&self, id: TileId) -> Option<&DetailTile> {
        self.base.grid().tile_index(id).map(|i| &self.tiles[i])
    }

    /// Includes changes between base lattice points, even when the base
    /// sample set is identical. Hydrology always depends on the base only.
    pub fn changes_from(&self, old: &Self) -> TerrainChangeSet {
        let mut c = TerrainChangeSet::between(&old.base, &self.base);
        let grid = self.base.grid();
        if grid != old.base.grid() || self.shares_geometry(old) {
            return c;
        }
        for (i, id) in grid.tiles().enumerate() {
            let (a, b) = (&old.tiles[i], &self.tiles[i]);
            let shape = a.points != b.points || a.faces != b.faces;
            if shape && !c.collision.contains(&id) {
                c.collision.push(id);
            }
            if (shape || a.wear != b.wear || a.normals != b.normals) && !c.shading.contains(&id) {
                c.shading.push(id);
            }
        }
        c
    }

    /// Borrow only the triangles owned by one base cell. Indices address
    /// the returned tile. Suitable for shoreline construction at edit time.
    pub fn cell(&self, [i, j]: [usize; 2]) -> Option<(&DetailTile, &[[u32; 3]])> {
        let g = self.base.grid();
        let [w, h] = g.dimensions();
        if i >= w - 1 || j >= h - 1 {
            return None;
        }
        let n = g.cells();
        let tile = self.tile([(i / n) as u16, (j / n) as u16])?;
        let range = &tile.cells[j % n * n + i % n];
        Some((tile, &tile.faces[range.start as usize..range.end as usize]))
    }
    /// Piecewise planar interpolation on the actual indexed faces, including
    /// fan triangles and non-binary spacings. No allocation or ray cast.
    pub fn sample_at(&self, p: [f32; 2]) -> Option<GroundRelief> {
        self.hit(p).map(|hit| hit.ground)
    }
    fn face_key(&self, [x, z]: [usize; 2], face: usize) -> u32 {
        // At most 4096² resident cells. Even a quarter-resolution cell
        // bordered by four finer neighbours has fewer than 8×8×2 faces.
        ((z * (self.base.grid().dimensions()[0] - 1) + x) * 128 + face) as u32
    }
    pub fn hit(&self, p: [f32; 2]) -> Option<DetailHit> {
        let cell = self.base.cell_at(p)?;
        let (tile, faces) = self.cell(cell)?;
        for (index, face) in faces.iter().enumerate() {
            let [i, j, k] = face.map(|v| v as usize);
            let a = tile.points[i];
            let u = tile.points[j] - a;
            let v = tile.points[k] - a;
            let (x, z) = (p[0] - a.x(), p[1] - a.z());
            let det = u.z() * v.x() - u.x() * v.z();
            let b = z * v.x() - x * v.z();
            let c = x * u.z() - z * u.x();
            let eps = det * 1e-6;
            if b >= -eps && c >= -eps && b + c <= det + eps {
                let (b, c) = (b / det, c / det);
                let w = &tile.wear;
                return Some(DetailHit {
                    key: self.face_key(cell, index),
                    bc: [b, c],
                    ground: GroundRelief {
                        elevation: a.y() + b * u.y() + c * v.y(),
                        compaction: (w[i] + b * (w[j] - w[i]) + c * (w[k] - w[i])).clamp(0., 1.),
                    },
                });
            }
        }
        None
    }
    pub fn height(&self, p: [f32; 2]) -> Option<f32> {
        self.sample_at(p).map(|point| point.elevation)
    }
}

#[cfg(test)]
mod tests;
