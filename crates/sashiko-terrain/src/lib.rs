//! Terrain samples and mesh topology shared by collision, placement and drawing.
//! All coordinates use metres with +Y up. No renderer or physics handles.
use sashiko_math::Vec3;
pub mod atlas;
mod bedrock;
pub use bedrock::{BedrockMap, BedrockSample, Geology};
mod cover;
pub use cover::{GroundCover, GroundMaterial, GroundPalette};
mod detail;
mod elevation;
mod grid;
mod hydrology;
mod layout;
mod meadow;
pub use layout::{
    BlockFinish, Boulder, CameraSite, Daylight, GroundTrack, Plant, ProbeSite, StreamReach,
    TerrainBlock, TerrainLayout, TerrainRing, TerrainSurround, TreeGrove, valid_asset_id,
};
pub use meadow::{GrassOverride, GrassPaint, GrassStroke, Meadow};
mod lod;
mod rock;
pub use rock::{
    RockChanges, RockField, RockInstance, RockKind, RockLibrary, RockMaterial, RockMesh, RockPose,
    RockPrototype,
};
mod snapshot;
pub use detail::{
    Depression, DetailHit, DetailLevel, DetailSite, DetailTile, DrainagePlan, GroundRelief,
    PoolFace, PoolNetwork, PoolOutlet, PoolSample, PoolShare, TerrainDetail, WaterSheet,
};
pub use elevation::TerrainEdits;
pub use grid::{GridSpec, TerrainGrid, TileId};
pub use hydrology::{Basin, DrainageCell, HydrologyMap};
pub use lod::{LodTransition, surface_normal};
pub use snapshot::{TerrainChangeSet, TerrainQuery, TerrainSample, TerrainSnapshot, TerrainTile};

/// A square, Y-up height patch in metres. Build on a loader thread and share
/// the *same* diagonal and boundary samples with graphics and collision.
pub struct HeightGrid {
    cells: u16,
    points: Vec<Vec3>,
    faces: Vec<[u32; 3]>,
}

impl HeightGrid {
    pub fn sample(
        origin: Vec3,
        cells: u16,
        spacing: f32,
        mut elevation: impl FnMut(f32, f32) -> f32,
    ) -> Result<Self, &'static str> {
        if !(spacing > 0. && spacing.is_finite()) {
            return Err("invalid height grid spacing");
        }
        Self::from_vertices(cells, |x, z| {
            let wx = origin.x() + x as f32 * spacing;
            let wz = origin.z() + z as f32 * spacing;
            Vec3::new(wx, origin.y() + elevation(wx, wz), wz)
        })
    }
    fn from_vertices(
        cells: u16,
        mut point: impl FnMut(u32, u32) -> Vec3,
    ) -> Result<Self, &'static str> {
        if cells == 0 || cells == u16::MAX {
            return Err("invalid height grid dimensions");
        }
        let stride = u32::from(cells) + 1;
        let mut points = Vec::new();
        let mut faces = Vec::new();
        points
            .try_reserve_exact((stride * stride) as usize)
            .map_err(|_| "height grid capacity")?;
        faces
            .try_reserve_exact(
                2usize
                    .checked_mul(usize::from(cells).pow(2))
                    .ok_or("height grid capacity")?,
            )
            .map_err(|_| "height grid capacity")?;
        for z in 0..stride {
            for x in 0..stride {
                let p = point(x, z);
                if !p.to_array().into_iter().all(f32::is_finite) {
                    return Err("nonfinite elevation");
                }
                points.push(p);
                if x + 1 < stride && z + 1 < stride {
                    let a = z * stride + x;
                    faces.extend([[a, a + stride, a + 1], [a + 1, a + stride, a + stride + 1]]);
                }
            }
        }
        Ok(Self {
            cells,
            points,
            faces,
        })
    }
    pub fn vertices(&self) -> &[Vec3] {
        &self.points
    }
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.faces
    }
}

#[cfg(test)]
mod tests;
