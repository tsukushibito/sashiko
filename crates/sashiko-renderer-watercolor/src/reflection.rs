//! One horizontal reflecting plane per view. The host supplies the surface
//! meshes and animates the wave phases and radii in world space.
use crate::WatercolorCamera;
use sashiko_renderer::core::graph::GraphError;

/// Per-instance inclusion. Reflected geometry need not be visible to the
/// main camera. Surface meshes participate only in the main wash.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReflectionRole {
    #[default]
    Excluded,
    Source,
    Surface,
}

/// A travelling sinusoid, specified in the horizontal XZ plane. The
/// instantaneous height is `amplitude * sin(k dot xz + phase)`.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceWave {
    /// Angular frequency along x and z, in radians per world unit.
    pub k: [f32; 2],
    pub phase: f32,
    pub amplitude: f32,
}

/// A circular crest with a smooth slope on each side. Supply the current
/// radius and gain on each frame, including the decay at the end.
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceRipple {
    pub center: [f32; 2],
    pub radius: f32,
    pub width: f32,
    pub slope: f32,
}

/// Water controls. Distances are in world units except for the two
/// filter widths, which are in display pixels.
#[derive(Clone, Copy, Debug)]
pub struct ReflectionSettings {
    /// X, plane height, Z.
    pub center: [f32; 3],
    /// Horizontal half sizes of the rectangle, or radii of the ellipse.
    pub half_size: [f32; 2],
    pub ellipse: bool,
    /// Dampen displacement in this band just inside the boundary.
    pub edge_width: f32,
    /// Mixing weights for overhead and grazing views respectively.
    pub strength: [f32; 2],
    /// Horizontal softening of the sampled image.
    pub blur: f32,
    /// Additional vertical spread of highlights. Zero disables it.
    pub streak: f32,
    /// Horizontal and vertical response to local slopes.
    pub distortion: [f32; 2],
    /// Diffuse response of the plane to local point lights (0 to 1).
    /// Does not affect the lighting of the reflected world.
    pub point_response: f32,
    /// Linear RGB multiplier applied to the reflected pigment.
    pub tint: [f32; 3],
}

impl Default for ReflectionSettings {
    fn default() -> Self {
        Self {
            center: [0.; 3],
            half_size: [1.; 2],
            ellipse: false,
            edge_width: 0.15,
            strength: [0.17, 0.55],
            blur: 2.,
            streak: 0.,
            distortion: [1., 0.6],
            point_response: 1.,
            tint: [1.; 3],
        }
    }
}

const HEADER: usize = 5;
const ROWS: usize = HEADER + PlanarReflection::MAX_WAVES + 2 * PlanarReflection::MAX_RIPPLES;
pub(crate) const PLANE_BYTES: usize = ROWS * 16;
// Reserve a border on all sides for the filter and displacement. This
// keeps the image stable while sources enter or leave the main viewport.
pub(crate) const CLIP_SCALE: f32 = 0.8125;

/// Validated per-frame parameters. No borrowed data or heap allocation.
#[derive(Clone, Copy, Debug)]
pub struct PlanarReflection {
    pub(crate) extent: [u32; 2],
    rows: [[f32; 4]; ROWS],
}
impl PlanarReflection {
    pub const MAX_WAVES: usize = 8;
    pub const MAX_RIPPLES: usize = 48;

    /// The image extent must be among those prepared by the pipeline.
    pub fn new(
        extent: [u32; 2],
        settings: ReflectionSettings,
        waves: &[SurfaceWave],
        ripples: &[SurfaceRipple],
    ) -> Result<Self, GraphError> {
        let ReflectionSettings {
            center: [x, y, z],
            half_size: [a, b],
            ellipse,
            edge_width,
            strength: [top, edge],
            blur,
            streak,
            distortion: [dx, dy],
            point_response,
            tint: [r, g, b_tint],
        } = settings;
        if extent.contains(&0)
            || ![x, y, z].into_iter().all(f32::is_finite)
            || !(2. * y).is_finite()
            || ![a, b, edge_width]
                .into_iter()
                .all(|v| v > 0. && v.recip().is_normal())
            || ![top, edge, r, g, b_tint, point_response]
                .into_iter()
                .all(|v| (0.0..=1.0).contains(&v))
            || ![blur, streak, dx, dy]
                .into_iter()
                .all(|v| v.is_finite() && v >= 0.)
            || waves.len() > Self::MAX_WAVES
            || ripples.len() > Self::MAX_RIPPLES
        {
            return Err(GraphError::invalid_input(
                "invalid planar reflection controls",
            ));
        }
        let mut rows = [[0.; 4]; ROWS];
        rows[..HEADER].copy_from_slice(&[
            [x, y, z, CLIP_SCALE],
            [a, b, edge_width, if ellipse { 1. } else { 0. }],
            [top, edge, blur, streak],
            [dx, dy, waves.len() as f32, ripples.len() as f32],
            [r, g, b_tint, point_response],
        ]);
        for (row, w) in rows[HEADER..].iter_mut().zip(waves) {
            let [kx, kz] = w.k;
            *row = [kx, kz, w.phase, w.amplitude];
            if !row.iter().all(|v| v.is_finite())
                || !w.k.iter().all(|v| (v * w.amplitude).is_finite())
            {
                return Err(GraphError::invalid_input("invalid planar wave"));
            }
        }
        for (pair, r) in rows[HEADER + Self::MAX_WAVES..]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(ripples)
        {
            let [u, v] = r.center;
            if ![u, v, r.radius, r.slope].into_iter().all(f32::is_finite)
                || r.radius < 0.
                || r.width <= 0.
                || !r.width.recip().is_normal()
            {
                return Err(GraphError::invalid_input("invalid planar ripple"));
            }
            *pair = [[u, v, r.radius, r.width.recip()], [r.slope, 0., 0., 0.]];
        }
        Ok(Self { extent, rows })
    }
    pub(crate) fn height(&self) -> f32 {
        self.rows[0][1]
    }
    pub(crate) fn pack(&self) -> [u8; PLANE_BYTES] {
        let mut bytes = [0; PLANE_BYTES];
        for (dst, f) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.rows.as_flattened())
        {
            *dst = f.to_le_bytes();
        }
        bytes
    }
}

/// Camera of a view prepared for optional planar reflections. A view with
/// no active plane uses the ordinary watercolor path.
#[derive(Clone, Copy, Debug)]
pub struct PlanarCamera {
    pub base: WatercolorCamera,
    pub reflection: Option<PlanarReflection>,
}
