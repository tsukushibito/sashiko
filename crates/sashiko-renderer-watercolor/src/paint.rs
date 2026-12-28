use sashiko_renderer::{
    PipelineResult,
    camera::Camera,
    core::{
        capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
        graph::{GraphError, GraphPool, ImageDesc},
        runtime::{FrameId, ManagedImage, Runtime},
    },
    instance::MaterialTable,
};
use std::sync::Arc;

/// A linear RGBA8 control image. Clones share ownership of the registration.
/// UV0 repeats. R scales paper distortion and contour tremor, G controls
/// granulation, B moves from dry to wet and A changes pigment density.
/// [128; 4] leaves the material unchanged.
#[derive(Clone)]
pub struct ControlMap(Arc<ManagedImage>);

const UPLOAD: &str = "watercolor control upload";
impl ControlMap {
    /// Reserve one persistent control image and its one-time staging graph.
    pub fn reserve_upload(p: &mut Preparation, [w, h]: [u32; 2]) -> Result<(), GraphError> {
        let bytes = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .filter(|n| *n != 0)
            .ok_or_else(|| GraphError::invalid_input("invalid watercolor map extent"))?;
        p.add_requirements(
            GraphRequirements {
                resources: 1,
                passes: 1,
                accesses: 1,
                upload_bytes: bytes,
                name_bytes: UPLOAD.len() * 2,
                ..GraphRequirements::default()
            },
            WorkingSet {
                resources: &[ResourceClass::Image {
                    desc: ImageDesc::rgba8(w, h),
                    count: 1,
                }],
                ..Default::default()
            },
        )
    }

    /// Upload raw, tightly packed RGBA control bytes. Retire the returned
    /// submission through the runtime just like a mesh upload.
    pub fn upload(
        rt: &mut Runtime,
        pool: &mut GraphPool,
        [w, h]: [u32; 2],
        rgba: &[u8],
    ) -> PipelineResult<(FrameId, Self)> {
        let (id, image) = rt.upload_texture(pool, UPLOAD, ImageDesc::rgba8(w, h), rgba)?;
        Ok((id, Self::new(image)?))
    }

    /// Retain the uploaded image for as long as any material references it.
    pub fn new(image: ManagedImage) -> Result<Self, GraphError> {
        let desc = image.snapshot().desc();
        if desc != ImageDesc::rgba8(desc.width, desc.height) {
            return Err(GraphError::invalid_input(
                "watercolor control requires a single linear RGBA8 image with one mip",
            ));
        }
        Ok(Self(Arc::new(image)))
    }
    pub(crate) fn image(&self) -> &ManagedImage {
        &self.0
    }
}

/// The opaque watercolor binding for a shared material slot. `Instance::tint`
/// multiplies RGB only. Replace a material through the table to change it.
#[derive(Clone)]
pub struct WatercolorMaterial {
    /// Undiluted pigment reflectance, 0..=1 per channel.
    pub pigment: [f32; 3],
    /// Relative pigment concentration, 0..=2.
    pub density: f32,
    /// Lift toward paper white on lit faces, 0..=1.
    pub dilution: f32,
    /// Fraction of the lit hemisphere affected by the highlight, (0, 1].
    pub dilution_area: f32,
    /// Pigment shift toward the light color, 0..=1.
    pub cangiante: f32,
    /// Relative strength of pigment variation attached to the surface, 0..=2.
    pub turbulence: f32,
    /// Local wet-in-wet diffusion mask, 0..=1. Zero keeps edges dry.
    pub wetness: f32,
    /// Relative strength of displacement by paper fibres, 0..=2.
    pub distortion: f32,
    /// Relative strength of pigment settling, 0..=2.
    pub granulation: f32,
    pub control: Option<ControlMap>,
}

impl WatercolorMaterial {
    pub fn new(pigment: [f32; 3]) -> Self {
        Self {
            pigment,
            density: 1.,
            dilution: 0.50,
            dilution_area: 0.78,
            cangiante: 0.12,
            turbulence: 1.,
            wetness: 0.24,
            distortion: 1.,
            granulation: 1.,
            control: None,
        }
    }

    pub(crate) fn check(&self) -> Result<(), GraphError> {
        if self.dilution_area > 0.
            && self.dilution_area <= 1.
            && unit(self.pigment)
            && unit([self.dilution, self.cangiante, self.wetness])
            && gains([
                self.density,
                self.turbulence,
                self.distortion,
                self.granulation,
            ])
        {
            Ok(())
        } else {
            Err(GraphError::invalid_input(
                "invalid watercolor pigment or material control",
            ))
        }
    }
}

pub type WatercolorMaterials = MaterialTable<WatercolorMaterial>;

/// A directional light and its square orthographic shadow camera. The shadow
/// volume is fixed in world space for stable strokes during camera motion.
#[derive(Clone, Copy, Debug)]
pub struct WatercolorLight {
    /// Direction from the surface to the source, any finite nonzero length.
    pub direction: [f32; 3],
    /// Highlight hue in linear RGB, 0..=1.
    pub color: [f32; 3],
    /// Shadow hue in linear RGB, 0..=1.
    pub shade: [f32; 3],
    pub center: [f32; 3],
    /// Half-width and half-depth of the shadow volume in world units.
    pub radius: f32,
}
impl Default for WatercolorLight {
    fn default() -> Self {
        Self {
            direction: [-0.5, 0.8, 0.4],
            color: [1., 0.85, 0.54],
            shade: [0.22, 0.27, 0.60],
            center: [0.; 3],
            radius: 5.,
        }
    }
}

/// Select a diagnostic in the same linear output as the final painting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum WatercolorView {
    #[default]
    Painting,
    Wash,
    Controls,
    Depth,
    Bleed,
    Edges,
    Paper,
    Shadows,
}

/// Per-camera controls. Effect gains are 0..=2, with one the nominal strength.
/// Zero turns an effect off. These can change after preparation.
#[derive(Clone, Copy, Debug)]
pub struct WatercolorSettings {
    pub view: WatercolorView,
    /// Paper reflectance and the clear color, 0..=1 per channel.
    pub paper: [f32; 3],
    pub shadows: f32,
    pub cangiante: f32,
    pub dilution: f32,
    pub turbulence: f32,
    pub tremor: f32,
    pub bleeding: f32,
    pub edge_darkening: f32,
    pub distortion: f32,
    pub granulation: f32,
    pub roughness: f32,
    /// Size of the paper pattern in display pixels relative to normal (0.25..=4).
    pub paper_scale: f32,
    /// Distances within this many world units count as the same surface (>= 0).
    pub depth_threshold: f32,
}
impl Default for WatercolorSettings {
    fn default() -> Self {
        Self {
            view: WatercolorView::Painting,
            paper: [0.99, 0.976, 0.938],
            shadows: 1.,
            cangiante: 1.,
            dilution: 1.,
            turbulence: 1.,
            tremor: 1.,
            bleeding: 1.,
            edge_darkening: 1.,
            distortion: 1.,
            granulation: 1.,
            roughness: 1.,
            paper_scale: 1.,
            depth_threshold: 0.025,
        }
    }
}

/// Finite, unshadowed source. Radius is measured in world units. Color is
/// linear Rec.709 (0..=1); intensity is an artistic gain (0..=16).
#[derive(Clone, Copy, Debug)]
pub struct WatercolorPointLight {
    pub position: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
    pub intensity: f32,
}

/// Validated per-view lights. Selection and culling belong to the caller.
/// Use the default (empty) set for the original directional wash.
#[derive(Clone, Copy, Debug)]
pub struct WatercolorPointLights {
    pub(crate) rows: [[f32; 4]; 2 * Self::CAPACITY],
}
impl Default for WatercolorPointLights {
    fn default() -> Self {
        Self {
            rows: [[0.; 4]; 2 * Self::CAPACITY],
        }
    }
}
impl WatercolorPointLights {
    pub const CAPACITY: usize = 24;

    /// Create a new set without allocating. Out-of-range values and radii
    /// whose inverse square cannot be represented normally are rejected.
    pub fn new(points: &[WatercolorPointLight]) -> Result<Self, GraphError> {
        if points.len() > Self::CAPACITY {
            return Err(GraphError::invalid_input(
                "too many watercolor point lights",
            ));
        }
        let mut result = Self::default();
        for (dst, &p) in result.rows.as_chunks_mut::<2>().0.iter_mut().zip(points) {
            let inverse_square = (p.radius * p.radius).recip();
            if !p.position.into_iter().all(f32::is_finite)
                || p.radius <= 0.
                || !inverse_square.is_normal()
                || !(0.0..=16.0).contains(&p.intensity)
                || !unit(p.color)
            {
                return Err(GraphError::invalid_input("invalid watercolor point light"));
            }
            let [x, y, z] = p.position;
            let [r, g, b] = p.color.map(|v| v * p.intensity);
            dst[0] = [x, y, z, inverse_square];
            dst[1] = [r, g, b, 0.];
        }
        result.rows[1][3] = points.len() as f32;
        Ok(result)
    }

    pub fn len(&self) -> usize {
        self.rows[1][3] as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WatercolorCamera {
    pub points: WatercolorPointLights,
    pub camera: Camera,
    pub light: WatercolorLight,
    pub settings: WatercolorSettings,
}
impl WatercolorCamera {
    pub fn new(camera: Camera) -> Self {
        Self {
            camera,
            light: WatercolorLight::default(),
            points: WatercolorPointLights::default(),
            settings: WatercolorSettings::default(),
        }
    }

    pub(crate) fn check(&self) -> Result<(), GraphError> {
        let s = self.settings;
        let l = self.light;
        if !unit(s.paper)
            || !unit(l.shade)
            || !unit(l.color)
            || !gains([
                s.shadows,
                s.dilution,
                s.cangiante,
                s.turbulence,
                s.tremor,
                s.bleeding,
                s.edge_darkening,
                s.distortion,
                s.granulation,
                s.roughness,
            ])
            || !(0.25..=4.).contains(&s.paper_scale)
            || !s.depth_threshold.is_finite()
            || s.depth_threshold < 0.
            || !l.radius.is_normal()
            || l.radius < 0.
            || l.direction == [0.; 3]
            || !l.direction.into_iter().chain(l.center).all(f32::is_finite)
        {
            return Err(GraphError::invalid_input(
                "invalid watercolor light or camera controls",
            ));
        }
        Ok(())
    }
}

fn unit<const N: usize>(values: [f32; N]) -> bool {
    values.into_iter().all(|v| (0.0..=1.0).contains(&v))
}
fn gains<const N: usize>(values: [f32; N]) -> bool {
    values.into_iter().all(|v| (0.0..=2.0).contains(&v))
}
