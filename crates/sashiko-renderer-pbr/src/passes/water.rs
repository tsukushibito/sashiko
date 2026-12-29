//! Open water viewed from above. The camera sees one free surface per ray.
//! Opaque geometry supplies the bed, including its material, GI and shadows.
//! Water requests separate VSM pages, but never enters the caster list.
use crate::core::{
    ImageFormat,
    capacity::{GraphRequirements, Preparation},
    geometry::GeometryData,
    graph::{
        Attachment, Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError,
        ImageDesc, ImageHandle, ImageView, ImportImage, LoadOp, RasterAttachments, RasterConstants,
        RasterDraw, SampleCount, StoreOp,
    },
    program::{
        ManagedRasterProgram, SamplerDescriptor, ShaderImportError, VertexAttribute, VertexFormat,
    },
};
use crate::{
    mesh::{MeshData, MeshHandle, Meshes},
    pbr::{Bounds, ViewInput},
    shader_assets::ShaderFormat,
};

#[cfg(all(
    test,
    feature = "quality-capture",
    any(feature = "vulkan", all(windows, feature = "d3d12"))
))]
mod gpu;
mod motion;
#[allow(unsafe_code)]
mod programs;
mod record;
#[cfg(test)]
mod tests;
pub(crate) use motion::StageHistory;
pub use programs::WaterPrograms;
pub(crate) use record::WaterFrame;

const MOTION: &str = "water motion";
const STAGES: &str = "water previous levels";
const STAGE_BYTES: u64 = 6 * 16 + MAX_BASINS as u64 * 4;
const HEIGHT: &str = "water surface";
const INFO: &str = "water current and thickness";
const COAST: &str = "water shoreline";
const NARROW: &str = "water near bank";
const BROAD: &str = "water outer bank";
const GLOSS: &str = "water sky reflection";
const MIPS: u32 = 5;
// Seven uploads, nine draws, the additional VSM demand pass, and a draw
// plus one subresource copy per reflection mip.
#[cfg(all(
    windows,
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]
pub(crate) const PROFILE_PASSES: usize = 7 + 9 + 1 + 2 * MIPS as usize;
const SPECULAR: ImageDesc = ImageDesc::rgba16_float(256, 128).with_mip_levels(MIPS);
const SKY: &str = "water sky";
const RANGE: &str = "water depth bounds";
const RESOLVE: &str = "water optics";
const COLOR: &str = "water radiance";
const REACTIVE: &str = "water temporal reactivity";
const DEPTH: &str = "water resolved depth";
const CONTEXT: &str = "water view";
const LEVELS: &str = "water basins";
const LAND: &str = "water horizon";
const WAVES: &str = "water disturbances";
const DROPS: &str = "water impact points";
const QUAD: &str = "water impulse corners";
const INDICES: &str = "water impulse indices";
const IMPACT_BYTES: u64 = 16 * WaterImpulses::CAPACITY as u64;
const PATCH: u32 = 1024;
const SKY_SIZE: [u32; 2] = [384, 192];
const SOIL: &str = "water soil";
const CHART: &str = "water substrate";
const RELIEF: &str = "water micro relief";
const ROWS: usize = 16;
const PARAMS: u64 = 16 * ROWS as u64;
const MAX_BASINS: usize = 16384;
const LEVEL_BYTES: u64 = 16 * MAX_BASINS as u64;
const HDR: ImageFormat = ImageFormat::Rgba16Float;
const LINEAR: SamplerDescriptor = SamplerDescriptor::LinearClamp;
const STRIDE: u32 = 48;
const ATTRIBUTES: [VertexAttribute; 3] = [
    VertexAttribute {
        stream: 0,
        location: 0,
        offset: 0,
        format: VertexFormat::Float32x4,
    },
    VertexAttribute {
        stream: 0,
        location: 1,
        offset: 16,
        format: VertexFormat::Float32x4,
    },
    VertexAttribute {
        stream: 0,
        location: 2,
        offset: 32,
        format: VertexFormat::Float32x4,
    },
];

/// Optical coefficients in inverse metres. The defaults sample pure-water
/// absorption at 650/550/450 nm. Sediment coefficients are artistic controls,
/// interpolated by the current turbidity. No diffuse water colour is applied.
#[derive(Clone, Copy, Debug)]
pub struct WaterOptics {
    pub absorption: [f32; 3],
    pub refractive_index: f32,
    pub scattering: [f32; 3],
    pub sediment_absorption: [f32; 3],
    pub sediment_scattering: [f32; 3],
    pub wave_scale: f32,
    pub flow_scale: f32,
    /// Vertical capillary reach for fine soil and coarse gravel, in metres.
    pub wicking: [f32; 2],
}
impl Default for WaterOptics {
    fn default() -> Self {
        Self {
            absorption: [0.340, 0.0565, 0.00922],
            refractive_index: 1.333,
            scattering: [0.002, 0.004, 0.008],
            sediment_absorption: [0.23, 0.49, 1.17],
            sediment_scattering: [1.24, 0.97, 0.61],
            wave_scale: 1.,
            flow_scale: 1.,
            wicking: [0.19, 0.095],
        }
    }
}
impl WaterOptics {
    fn check(&self) -> Result<(), GraphError> {
        if !(1.0..=2.0).contains(&self.refractive_index)
            || !self
                .absorption
                .into_iter()
                .chain(self.scattering)
                .chain(self.sediment_absorption)
                .chain(self.sediment_scattering)
                .chain([self.wave_scale, self.flow_scale])
                .all(|x| (0.0..=100.).contains(&x))
            || !self.wicking.iter().all(|x| (0.001..=1.).contains(x))
        {
            return Err(GraphError::invalid_input("invalid water optics"));
        }
        Ok(())
    }
}

/// Per-corner data, fixed for a terrain generation. River elevations are
/// absolute, pond elevations are fetched using a flat face index.
#[derive(Clone, Copy, Default)]
pub struct WaterVertex {
    pub bed: [f32; 3],
    pub river_level: f32,
    pub current: [f32; 2],
    /// Unitless bow wave and wake strength in [0, 1], beside the flow vector.
    pub aeration: f32,
    /// Metres of local displacement per component of WaterSurface::phase.
    pub swell: [f32; 4],
    /// Additional reach of spray above the mean contact in metres.
    pub wash: f32,
}
/// Build a registered, indexed water mesh once per terrain revision.
#[derive(Default)]
pub struct WaterMesh {
    vertices: Vec<[u8; STRIDE as usize]>,
    indices: Vec<u32>,
}
impl WaterMesh {
    /// All three bed vertices must coincide with the opaque bed. A station
    /// on a channel can have its own slope. A pond stays horizontal.
    pub fn triangle(
        &mut self,
        vertices: [WaterVertex; 3],
        basin: Option<u32>,
    ) -> Result<(), GraphError> {
        if basin.is_some_and(|i| i >= MAX_BASINS as u32)
            || self.indices.len() > u32::MAX as usize - 3
        {
            return Err(GraphError::invalid_input("water mesh capacity exceeded"));
        }
        // The motion pass may reject a whole static river triangle. Use
        // the same tag at all three corners, including the last moving
        // face at a shoreline. Clipping a single corner tears the sheet.
        let tag = if vertices.iter().any(|v| v.swell != [0.; 4]) {
            -1.
        } else {
            -3.
        };
        let records = vertices.map(|v| {
            let [x, y, z] = v.bed;
            [
                x,
                y,
                z,
                v.river_level,
                v.current[0],
                v.current[1],
                v.aeration,
                basin.map_or(tag - v.wash, |i| i as f32),
                v.swell[0],
                v.swell[1],
                v.swell[2],
                v.swell[3],
            ]
        });
        if !records.as_flattened().iter().all(|n| n.is_finite()) {
            return Err(GraphError::invalid_input("non-finite water vertex"));
        }
        if vertices.iter().any(|v| !(0. ..=1.).contains(&v.aeration)) {
            return Err(GraphError::invalid_input("invalid water aeration"));
        }
        if vertices.iter().any(|v| {
            !(0. ..=1.).contains(&v.wash)
                || v.swell.iter().any(|x| x.abs() > 1.)
                || (basin.is_some() && (v.wash != 0. || v.swell != [0.; 4]))
        }) {
            return Err(GraphError::invalid_input("invalid river displacement"));
        }
        for record in records {
            // Adjacent bed faces tend to share an edge. Keep the search local
            // and include every attribute, particularly the flat basin ID.
            let bytes: [u8; STRIDE as usize] = record
                .map(f32::to_le_bytes)
                .as_flattened()
                .try_into()
                .unwrap();
            let start = self.vertices.len().saturating_sub(16);
            let index = match self.vertices[start..].iter().rposition(|v| *v == bytes) {
                Some(i) => start + i,
                None => {
                    self.vertices.push(bytes);
                    self.vertices.len() - 1
                }
            };
            self.indices.push(index as u32);
        }
        Ok(())
    }
    /// A terrain edit can drain the last pool and remove the river.
    /// Omit the optional water pass in that case.
    pub fn finish(self, bounds: Bounds) -> Result<Option<MeshData>, GraphError> {
        if self.vertices.is_empty() {
            return Ok(None);
        }
        Ok(Some(MeshData::custom(
            GeometryData::new(STRIDE, self.vertices.as_flattened(), &self.indices)?,
            bounds,
            &ATTRIBUTES,
        )))
    }
}

/// One propagating disturbance. A moving impact is already advected in
/// world space. Its age is a fraction of its lifetime, not camera time.
#[derive(Clone, Copy)]
pub struct WaterImpact {
    pub center: [f32; 2],
    pub age: f32,
    pub strength: f32,
    pub foot: bool,
}

/// Packed storage for a full bounded storm. Empty frames use the same
/// instance stream and a zero-amplitude first entry.
pub struct WaterImpulses {
    bytes: Box<[[u8; 16]]>,
    count: u32,
}
impl Default for WaterImpulses {
    fn default() -> Self {
        Self {
            bytes: vec![[0; 16]; Self::CAPACITY].into_boxed_slice(),
            count: 0,
        }
    }
}
impl WaterImpulses {
    pub const CAPACITY: usize = 1280;
    pub fn update(
        &mut self,
        impacts: impl ExactSizeIterator<Item = WaterImpact>,
    ) -> Result<(), GraphError> {
        if impacts.len() > Self::CAPACITY {
            return Err(GraphError::invalid_input("too many water impulses"));
        }
        self.count = 0;
        self.bytes[0] = [0; 16];
        for hit in impacts {
            let Some(out) = self.bytes.get_mut(self.count as usize) else {
                return Err(GraphError::invalid_input("too many water impulses"));
            };
            let [x, z] = hit.center;
            if !x.is_finite()
                || !z.is_finite()
                || !(0.0..=1.).contains(&hit.age)
                || !(0.0..=4.).contains(&hit.strength)
            {
                return Err(GraphError::invalid_input("invalid water impulse"));
            }
            let power = if hit.foot {
                -hit.strength
            } else {
                hit.strength
            };
            self.count += 1;
            *out = [x, z, hit.age, power]
                .map(f32::to_le_bytes)
                .as_flattened()
                .try_into()
                .unwrap();
        }
        Ok(())
    }
}

/// Fixed-size page. Neither the GPU resource key nor the vertex stream changes
/// as basins empty and fill. Values past the live count are never sampled.
pub struct WaterLevels {
    bytes: Box<[[u8; 16]]>,
    len: usize,
}
impl Default for WaterLevels {
    fn default() -> Self {
        Self {
            bytes: vec![[0; 16]; MAX_BASINS].into_boxed_slice(),
            len: 0,
        }
    }
}
impl WaterLevels {
    /// Each row contains free surface and high water mark in metres,
    /// then residual saturation and suspended sediment concentration in `[0,1]`.
    /// Use -1 for sediment when the depression is completely empty.
    pub fn update(
        &mut self,
        rows: impl ExactSizeIterator<Item = [f32; 4]>,
    ) -> Result<(), GraphError> {
        if rows.len() > MAX_BASINS {
            return Err(GraphError::invalid_input("water level capacity exceeded"));
        }
        self.len = 0;
        let mut count = 0;
        for row in rows {
            let Some(bytes) = self.bytes.get_mut(count) else {
                return Err(GraphError::invalid_input("water level capacity exceeded"));
            };
            if !row[0].is_finite()
                || !row[1].is_finite()
                || !(0. ..=1.).contains(&row[2])
                || (row[3] != -1. && !(0. ..=1.).contains(&row[3]))
            {
                return Err(GraphError::invalid_input("invalid water level"));
            }
            bytes.copy_from_slice(row.map(f32::to_le_bytes).as_flattened());
            count += 1;
        }
        self.len = count;
        Ok(())
    }
}

/// Diagnostic channels are evaluated at the same pixels as the optical pass.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WaterView {
    #[default]
    Shaded,
    Depth,
    Moisture,
    Film,
    Turbidity,
    Reflection,
    Transmission,
    Refraction,
    Shore,
    /// Red: rock wash, green: contact slope, blue: surface foam.
    Contact,
}

/// Optional scanned detail. The chart shares the terrain footprint and holds
/// UV offsets in RG, soil-to-gravel ratio in B and relative retention in A.
/// Relief is sampled with wrapping UVs. Its B channel increases with height.
#[derive(Clone, Copy)]
pub struct WaterBank<'a> {
    pub chart: &'a ImportImage,
    pub relief: &'a ImportImage,
    pub uv_scale: [f32; 2],
    pub amplitude_m: f32,
}

/// Frame-local inputs. Terrain texels store linear RGB reflectance and world
/// height in A, increasing in X and Z. Disturbances use world-space coordinates
/// and a world-aligned square footprint.
#[derive(Clone, Copy)]
pub struct WaterSurface<'a> {
    pub mesh: MeshHandle,
    pub levels: &'a WaterLevels,
    pub terrain: &'a ImportImage,
    /// Optional square bound of the local reflection columns in mip 1.
    /// World minimum X, minimum Z, side length in metres. Mip 0 always
    /// retains the original bed elevation used by the wetting model.
    /// Each column holds bottom and top elevation, signed reflectance
    /// (positive foliage, negative solid) and coverage. Premultiply the
    /// first three channels by coverage for filtering across gaps.
    pub reflection_window: Option<[f32; 3]>,
    pub bank: Option<WaterBank<'a>>,
    pub origin: [f32; 2],
    pub size: [f32; 2],
    /// Broad wetness for GI, water coverage, film and substrate saturation. Rows run toward -Z.
    pub soil: &'a [[u8; 4]],
    pub ripples: &'a WaterImpulses,
    pub ripple_center: [f32; 2],
    pub seconds: f32,
    /// Unit-range coefficients of the four prepared river displacement fields.
    pub phase: [f32; 4],
    pub wind: [f32; 2],
    pub rain_mm_h: f32,
    pub turbidity: f32,
    /// Use the current sky also as the glossy IBL for wet banks. The scene
    /// environment must be calibrated to this frame's sky illuminance.
    pub reflect_sky: bool,
    /// Trace against opaque depth before the terrain and sky fallback.
    /// Disabling this leaves the transmitted bed ray intact.
    pub screen_reflections: bool,
    pub optics: WaterOptics,
    pub tokens: [u32; 2],
    pub view: WaterView,
}
impl WaterSurface<'_> {
    /// Encode a terrain, local reflector or bank-chart texel as RGBA16F.
    pub fn pack_texel(channels: [f32; 4]) -> [u8; 8] {
        channels
            .map(|v| half::f16::from_f32(v).to_le_bytes())
            .as_flattened()
            .try_into()
            .unwrap()
    }
    pub const RIPPLE_SIZE: u32 = 1024;
    pub const PATCH_M: f32 = 16.;
    fn params(
        &self,
        view: ViewInput,
        soil_extent: [u32; 2],
    ) -> Result<[[f32; 4]; ROWS], GraphError> {
        let o = self.optics;
        o.check()?;
        if self.phase.iter().any(|x| x.abs() > 1.)
            || !self.size.iter().all(|&s| s > 0. && s.is_finite())
            || self.terrain.desc().format != HDR
            || self.soil.len() != soil_extent[0] as usize * soil_extent[1] as usize
            || self.tokens.iter().any(|&t| t > 0x00ff_ffff)
            || self.rain_mm_h < 0.
            || !(0. ..=1.).contains(&self.turbidity)
        {
            return Err(GraphError::invalid_input("invalid water surface inputs"));
        }
        let substrate = if let Some(b) = self.bank {
            if b.chart.desc().format != HDR
                || b.relief.desc().format != ImageFormat::Rgba8Unorm
                || !(0.0..=0.1).contains(&b.amplitude_m)
            {
                return Err(GraphError::invalid_input("invalid water bank inputs"));
            }
            [b.uv_scale[0], b.uv_scale[1], b.amplitude_m, 1.]
        } else {
            [0.; 4]
        };
        let local = match self.reflection_window {
            Some([x, z, d])
                if x.is_finite()
                    && z.is_finite()
                    && d.is_finite()
                    && d > 0.
                    && self.terrain.desc().mip_levels >= 2 =>
            {
                [x, z, d.recip()]
            }
            Some(_) => {
                return Err(GraphError::invalid_input(
                    "invalid water reflection coverage",
                ));
            }
            None => [0.; 3],
        };
        let [x, y, z] = view.eye();
        let density = (PATCH / 16) as f32 / Self::PATCH_M;
        let center = |x: f32| (x * density).round() / density;
        let [a, b, c, d] = view.clip_from_world();
        let row = |[r, g, b]: [f32; 3], a| [r, g, b, a];
        let params = [
            a,
            b,
            c,
            d,
            [center(x), center(z), 1. / Self::PATCH_M, self.seconds],
            [self.wind[0], self.wind[1], self.rain_mm_h, self.turbidity],
            row(o.absorption, o.refractive_index),
            row(o.scattering, o.wave_scale),
            row(o.sediment_absorption, o.flow_scale),
            row(o.sediment_scattering, self.levels.len as f32),
            [
                self.origin[0],
                self.origin[1],
                1. / self.size[0],
                1. / self.size[1],
            ],
            [
                self.tokens[0] as f32,
                self.tokens[1] as f32,
                self.view as u8 as f32,
                y,
            ],
            [
                o.wicking[0],
                o.wicking[1],
                self.ripple_center[0],
                self.ripple_center[1],
            ],
            substrate,
            [
                u8::from(self.screen_reflections) as f32,
                local[0],
                local[1],
                local[2],
            ],
            self.phase,
        ];
        if !params.as_flattened().iter().all(|x| x.is_finite()) {
            return Err(GraphError::invalid_input("non-finite water inputs"));
        }
        Ok(params)
    }
}
