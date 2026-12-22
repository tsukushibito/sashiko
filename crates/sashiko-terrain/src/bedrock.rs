//! Immutable, terrain-aligned measurements for outcrops, soils and vegetation.
//! Values describe the bed, independent of runtime rain or overlying geometry.
use super::{TerrainGrid, TerrainSample, TileId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Geology {
    Granite,
    Sandstone,
    Alluvium,
}

impl Geology {
    pub fn sample(self, elevation: f32) -> TerrainSample {
        let (hardness, permeability, soil_depth) = match self {
            Self::Granite => (0.92, 0.12, 0.22),
            Self::Sandstone => (0.61, 0.44, 0.65),
            Self::Alluvium => (0.14, 0.73, 2.2),
        };
        TerrainSample {
            hardness,
            permeability,
            soil_depth,
            ..TerrainSample::soil(elevation)
        }
    }
}

/// Quantities at one lattice vertex. A seam vertex belongs to both patches.
/// Weights are linear fractions. The angle is measured from +X towards +Z.
/// Erosion and deposition include both suspended sediment and mass wasting.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BedrockSample {
    pub geology: Geology,
    pub exposure: f32,
    pub joint_azimuth_rad: f32,
    pub joint_spacing_m: f32,
    pub weathering: f32,
    pub eroded_m: f32,
    pub deposited_m: f32,
    pub slope_rad: f32,
    pub curvature: f32,
    pub catchment_m2: f32,
    pub wetness: f32,
    /// Signed displacement due to authored layers, before channel routing.
    pub earthwork_m: f32,
    pub road: f32,
    pub bank: f32,
    pub protection: f32,
}

impl BedrockSample {
    pub fn valid(self) -> bool {
        [
            self.exposure,
            self.weathering,
            self.wetness,
            self.road,
            self.bank,
            self.protection,
        ]
        .into_iter()
        .all(|v| (0. ..=1.).contains(&v))
            && self.joint_azimuth_rad.is_finite()
            && self.joint_spacing_m.is_finite()
            && self.joint_spacing_m > 0.
            && (0. ..=std::f32::consts::FRAC_PI_2).contains(&self.slope_rad)
            && self.curvature.is_finite()
            && self.earthwork_m.is_finite()
            && [self.eroded_m, self.deposited_m, self.catchment_m2]
                .into_iter()
                .all(|v| v.is_finite() && v >= 0.)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BedrockMap {
    grid: TerrainGrid,
    tiles: Arc<[Arc<[BedrockSample]>]>,
}

impl BedrockMap {
    pub fn from_tiles(
        grid: TerrainGrid,
        tiles: Vec<Arc<[BedrockSample]>>,
    ) -> Result<Self, &'static str> {
        let n = grid.cells();
        let edge = n + 1;
        if tiles.len() != grid.tile_count() {
            return Err("wrong number of bedrock patches");
        }
        for ([x, z], tile) in grid.tiles().zip(&tiles) {
            if tile.len() != edge * edge || tile.iter().any(|v| !v.valid()) {
                return Err("invalid bedrock patch");
            }
            if x > 0 {
                let west = &tiles[grid.tile_index([x - 1, z]).unwrap()];
                if (0..edge).any(|k| west[k * edge + n] != tile[k * edge]) {
                    return Err("bedrock seam on X");
                }
            }
            if z > 0 {
                let north = &tiles[grid.tile_index([x, z - 1]).unwrap()];
                if north[n * edge..] != tile[..edge] {
                    return Err("bedrock seam on Z");
                }
            }
        }
        Ok(Self {
            grid,
            tiles: tiles.into(),
        })
    }

    pub fn grid(&self) -> TerrainGrid {
        self.grid
    }

    pub fn tile(&self, id: TileId) -> Option<&Arc<[BedrockSample]>> {
        self.tiles.get(self.grid.tile_index(id)?)
    }

    /// Nearest lattice site. Discrete rock type and joint directions stay paired.
    pub fn nearest(&self, xz: [f32; 2]) -> Option<BedrockSample> {
        if !self.grid.contains(xz) {
            return None;
        }
        let n = self.grid.cells();
        let [w, d] = self.grid.spec().tiles.map(usize::from);
        let [x, z] = self.grid.lattice(xz).map(|v| v.round() as usize);
        let (x, z) = (x.min(w * n), z.min(d * n));
        let (a, b) = ((x / n).min(w - 1), (z / n).min(d - 1));
        Some(self.tiles[b * w + a][(z - b * n) * (n + 1) + x - a * n])
    }
}
