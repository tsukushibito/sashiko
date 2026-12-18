//! View-aligned, single-scattering fog. A view may use a height profile
//! ([`super::temporal::Atmosphere`]), local volumes, or both.
//! The integrated volume stores pre-exposed radiance and view transmittance.
use crate::shader_assets::ShaderFormat;
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
    graph::{
        Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError, ImageDesc,
        ImageHandle, ImageView,
    },
    program::{ManagedProgram, SamplerDescriptor, ShaderImportError},
};

#[cfg(all(test, any(feature = "vulkan", all(windows, feature = "d3d12"))))]
mod gpu;
mod history;
#[allow(unsafe_code)]
mod programs;
mod record;
pub(crate) use history::{FogView, History};
pub use programs::FroxelPrograms;
pub(crate) use record::{FogFrame, Lighting};

const PARAMETERS: &str = "froxel view";
const VOLUMES: &str = "fog volumes";
const FIELDS: [&str; 3] = ["froxel medium", "froxel lighting", "froxel sunlight"];
const DEPTH: &str = "froxel depth";
const INJECT: &str = "froxel injection";
const INTEGRATE: &str = "froxel integration";
const COMPOSITE: &str = "froxel composite";
const REQUEST: &str = "froxel page demand";
const MERGE: &str = "froxel page budget";
const PARAM_ROWS: usize = 45;
pub(crate) const PARAM_BYTES: u64 = (PARAM_ROWS * 16) as u64;
const VOLUME_BYTES: u64 = (MAX_FOG_VOLUMES * 64) as u64;
const DEMAND_BYTES: u64 =
    (super::virtual_shadow::REQUEST_BYTES / super::virtual_shadow::LEVELS) as u64;
const LINEAR: SamplerDescriptor = SamplerDescriptor::LinearClamp;

pub use super::post::VolumeShape;

/// Maximum number of independently positioned volumes submitted to one view.
pub const MAX_FOG_VOLUMES: usize = 64;

/// Tiles are in output pixels. Dynamic raster scale changes do not change
/// the dimensions of the history, or require reallocation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FroxelQuality {
    Performance,
    #[default]
    Balanced,
    High,
}

impl FroxelQuality {
    /// XY tile side and count of exponential depth intervals.
    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Performance => (16, 32),
            Self::Balanced => (12, 48),
            Self::High => (8, 64),
        }
    }

    // Shared by grid allocation and the integration kernel's dispatch contract.
    fn atlas_scale(self) -> [u32; 2] {
        const COLUMNS: u32 = 8;
        [COLUMNS, self.dimensions().1 / COLUMNS]
    }
}

/// Immutable at run time. Changing the grid requires preparing the view again.
#[derive(Clone, Copy, Debug)]
pub struct FroxelSettings {
    quality: FroxelQuality,
    distance: f32,
    anisotropy: f32,
    history: bool,
    page_budget: u32,
    volume_capacity: usize,
    ambient: [f32; 3],
}

impl Default for FroxelSettings {
    fn default() -> Self {
        Self {
            quality: FroxelQuality::default(),
            distance: 100.,
            anisotropy: 0.83,
            history: true,
            page_budget: super::virtual_shadow::PHYSICAL_PAGES as u32 / 8,
            volume_capacity: MAX_FOG_VOLUMES,
            ambient: [0.; 3],
        }
    }
}

impl FroxelSettings {
    pub fn new(quality: FroxelQuality) -> Self {
        Self {
            quality,
            ..Self::default()
        }
    }
    pub fn quality(self) -> FroxelQuality {
        self.quality
    }
    pub fn history_enabled(self) -> bool {
        self.history
    }
    pub fn additional_page_budget(self) -> u32 {
        self.page_budget
    }
    /// Maximum linear view depth in metres. Negative g favours backscatter.
    pub fn with_scattering(mut self, distance: f32, g: f32) -> Result<Self, GraphError> {
        if !(0.01..=65504.).contains(&distance) || !(-0.99..=0.99).contains(&g) {
            return Err(GraphError::invalid_input(
                "invalid fog distance or anisotropy",
            ));
        }
        self.distance = distance;
        self.anisotropy = g;
        Ok(self)
    }
    /// Isotropic fill radiance (linear RGB cd/m²), in addition to daylight.
    /// Useful for indoor lighting when no sky or baked volume is supplied.
    pub fn with_ambient(mut self, rgb: [f32; 3]) -> Result<Self, GraphError> {
        if !rgb.iter().all(|x| (0.0..=65504.).contains(x)) {
            return Err(GraphError::invalid_input("invalid fog ambient radiance"));
        }
        self.ambient = rgb;
        Ok(self)
    }
    #[must_use]
    pub fn with_history(mut self, enabled: bool) -> Self {
        self.history = enabled;
        self
    }
    /// The page count caps additional coarse virtual shadow pages. Surface
    /// shadow pages already present are always available, even at zero.
    pub fn with_capacity(mut self, volumes: usize, extra_pages: u32) -> Result<Self, GraphError> {
        if volumes > MAX_FOG_VOLUMES || extra_pages > super::virtual_shadow::PHYSICAL_PAGES as u32 {
            return Err(GraphError::invalid_input("invalid fog capacity"));
        }
        self.volume_capacity = volumes;
        self.page_budget = extra_pages;
        Ok(self)
    }
}

/// Additive homogeneous medium. The density is full inside the shape and
/// falls smoothly to zero over the exterior feather distance in metres.
#[derive(Clone, Copy, Debug)]
pub struct FogVolume {
    rows: [[f32; 4]; 4],
}

impl FogVolume {
    /// Linear RGB single-scattering albedo and extinction in inverse metres.
    pub fn new(
        center: [f32; 3],
        shape: VolumeShape,
        feather: f32,
        extinction: f32,
        albedo: [f32; 3],
    ) -> Result<Self, GraphError> {
        let (extent, sphere) = match shape {
            VolumeShape::Sphere { radius } => ([radius; 3], 1.),
            VolumeShape::Box { half_extent } => (half_extent, 0.),
        };
        if !center.iter().all(|x| x.is_finite())
            || !extent.iter().all(|x| x.is_finite() && *x > 0.)
            || !feather.is_finite()
            || feather < 0.
            || !(0.0..=1000.).contains(&extinction)
            || !albedo.iter().all(|x| (0.0..=1.).contains(x))
        {
            return Err(GraphError::invalid_input("invalid fog volume"));
        }
        let [x, y, z] = center;
        let [a, b, c] = extent;
        let [r, g, b_scatter] = albedo.map(|v| v * extinction);
        Ok(Self {
            rows: [
                [x, y, z, feather],
                [a, b, c, sphere],
                [r, g, b_scatter, extinction],
                [0.; 4],
            ],
        })
    }
    /// Linear RGB emission per metre, independent of the medium's albedo.
    pub fn with_emission(mut self, rgb: [f32; 3]) -> Result<Self, GraphError> {
        if !rgb.iter().all(|x| (0.0..=65504.).contains(x)) {
            return Err(GraphError::invalid_input("invalid fog emission"));
        }
        self.rows[3][..3].copy_from_slice(&rgb);
        Ok(self)
    }
}

// Z slices are laid out in eight columns. Clamp filtering to texel centres
// within each slice. No new native image type or device extension is needed.
#[derive(Clone, Copy, Debug)]
struct Grid {
    size: [u32; 2],
    layers: u32,
    atlas: [u32; 2],
}

impl Grid {
    fn fields(self) -> [ImageDesc; 3] {
        let [w, h] = self.atlas;
        let hdr = ImageDesc::rgba16_float(w, h);
        [hdr, hdr, ImageDesc::rgba8(w, h)]
    }
    fn new(quality: FroxelQuality, extent: [u32; 2]) -> Result<Self, GraphError> {
        let (tile, layers) = quality.dimensions();
        let size = extent.map(|n| n.div_ceil(tile));
        let [columns, rows] = quality.atlas_scale();
        let Some(width) = size[0].checked_mul(columns) else {
            return Err(GraphError::invalid_input("froxel width overflow"));
        };
        let Some(height) = size[1].checked_mul(rows) else {
            return Err(GraphError::invalid_input("froxel height overflow"));
        };
        let atlas = [width, height];
        if size.contains(&0)
            || atlas.into_iter().any(|side| side > 16384)
            || ImageDesc::rgba16_float(atlas[0], atlas[1])
                .byte_len()
                .is_none()
        {
            return Err(GraphError::invalid_input("invalid froxel grid extent"));
        }
        Ok(Self {
            size,
            layers,
            atlas,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tile_edges_and_z_slices_do_not_alias() {
        for quality in [
            FroxelQuality::Performance,
            FroxelQuality::Balanced,
            FroxelQuality::High,
        ] {
            let (side, layers) = quality.dimensions();
            let grid = Grid::new(quality, [side + 1, side * 3]).unwrap();
            assert_eq!(grid.size, [2, 3]);
            assert_eq!(grid.atlas[0] * grid.atlas[1], 6 * layers);
            assert_eq!(grid.layers, layers);
            assert!(Grid::new(quality, [u32::MAX; 2]).is_err());
        }
    }
    #[test]
    fn validate_once_at_the_medium_boundary() {
        let settings = FroxelSettings::default();
        assert!(settings.with_capacity(MAX_FOG_VOLUMES + 1, 0).is_err());
        assert!(settings.with_scattering(100., 1.).is_err());
        assert!(settings.with_scattering(f32::NAN, 0.).is_err());
        assert!(settings.with_ambient([f32::INFINITY; 3]).is_err());
        let sphere = VolumeShape::Sphere { radius: 1. };
        let build = |shape, albedo| FogVolume::new([0.; 3], shape, 0., 0.25, albedo);
        assert!(build(sphere, [1.01; 3]).is_err());
        assert!(
            build(
                VolumeShape::Box {
                    half_extent: [0.; 3]
                },
                [1.; 3]
            )
            .is_err()
        );
        let medium = build(sphere, [1., 0.5, 0.]).unwrap();
        assert!(medium.with_emission([-0.01; 3]).is_err());
    }
}
