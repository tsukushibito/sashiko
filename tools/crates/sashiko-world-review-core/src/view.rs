//! Snapshot picking for an authoring camera. Compare the actual opaque depth
//! with projected editable geometry. Keep the terrain depth separately so that
//! a human can explicitly select a slope behind a tree. No per-frame ID pass.
use glam::{DMat4, DVec4, Vec3};

use serde::{Deserialize, Serialize};
#[cfg(feature = "selection")]
mod selection;
#[cfg(feature = "selection")]
pub use selection::Selection;

/// Diagnostic layers use the same cooked samples in 3D and overhead.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ReviewLayer {
    #[default]
    Surface,
    Biomes,
    Blend,
    Environment(u8),
    Materials,
    Density,
    Overrides,
    Protected,
    Routes,
    WaterDepth,
}

/// Portable camera controls. Angles are radians except the vertical FOV.
/// Projects choose a streaming center from the eye and record it with the shot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewpoint {
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    pub extent: [u32; 2],
    pub tick: u64,
    pub terrain_only: bool,
    #[serde(default)]
    pub layer: ReviewLayer,
    #[serde(default)]
    pub overhead: bool,
}

impl Viewpoint {
    pub fn forward(self) -> [f32; 3] {
        let (s, c) = self.yaw.sin_cos();
        let (up, horizontal) = self.pitch.sin_cos();
        [s * horizontal, up, -c * horizontal]
    }

    pub fn validate(self) -> Result<(), &'static str> {
        if self.eye.iter().all(|v| v.is_finite())
            && self.yaw.is_finite()
            && (-1.55..=1.55).contains(&self.pitch)
            && (15.0..=110.0).contains(&self.fov_y)
            && self.extent.iter().all(|&n| (64..=8192).contains(&n))
        {
            Ok(())
        } else {
            Err("invalid viewpoint")
        }
    }

    pub fn fly(&mut self, local: [f32; 3], look: [f32; 2]) {
        self.yaw = (self.yaw + look[0]) % std::f32::consts::TAU;
        self.pitch = (self.pitch + look[1]).clamp(-1.55, 1.55);
        let forward = Vec3::from_array(self.forward());
        let right = forward.cross(Vec3::Y).normalize();
        self.eye = (Vec3::from_array(self.eye)
            + right * local[0]
            + Vec3::Y * local[1]
            + forward * local[2])
            .to_array();
    }
}

/// Inverse mapping for a saved color and depth pair. Keep the same pixel
/// convention as Selection::raster and retain precision near the far plane.
pub struct CaptureProjection {
    world_from_clip: DMat4,
    extent: [u32; 2],
}

impl CaptureProjection {
    /// The column-major matrix and extent must belong to the captured scene.
    pub fn new(clip_from_world: [[f64; 4]; 4], extent: [u32; 2]) -> Option<Self> {
        let matrix = DMat4::from_cols_array_2d(&clip_from_world);
        let determinant = matrix.determinant();
        if extent.contains(&0) || !determinant.is_finite() || determinant == 0.0 {
            return None;
        }
        let world_from_clip = matrix.inverse();
        world_from_clip.is_finite().then_some(Self {
            world_from_clip,
            extent,
        })
    }

    /// World position at the center of a top-left-origin pixel with D32 depth.
    pub fn world_at(&self, [x, y]: [u32; 2], depth: f32) -> Option<[f64; 3]> {
        let [width, height] = self.extent;
        if x >= width || y >= height || !(0.0..=1.0).contains(&depth) {
            return None;
        }
        let coord = |i: u32, n: u32| 2.0 * (f64::from(i) + 0.5) / f64::from(n) - 1.0;
        let p = self.world_from_clip
            * DVec4::new(coord(x, width), coord(y, height), f64::from(depth), 1.0);
        if !p.w.is_finite() || p.w == 0.0 {
            return None;
        }
        let world = p.truncate() / p.w;
        world.is_finite().then(|| world.to_array())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_pixel_centers_preserve_depth_and_screen_orientation() {
        let clip = DMat4::from_translation(glam::DVec3::new(0.25, 0., -2.));
        let capture = CaptureProjection::new(clip.to_cols_array_2d(), [4, 2]).unwrap();
        assert_eq!(capture.world_at([0, 0], 0.5), Some([-1., -0.5, 2.5]));
        assert_eq!(capture.world_at([3, 1], 1.), Some([0.5, 0.5, 3.]));
        assert_eq!(capture.world_at([4, 0], 0.), None);
        assert_eq!(capture.world_at([0, 0], f32::NAN), None);
        assert!(CaptureProjection::new([[0.; 4]; 4], [4, 2]).is_none());
        let mut infinite_far = DMat4::IDENTITY.to_cols_array_2d();
        infinite_far.swap(2, 3);
        let projection = CaptureProjection::new(infinite_far, [1, 1]).unwrap();
        assert_eq!(projection.world_at([0, 0], 0.), None);
        assert_eq!(projection.world_at([0, 0], 0.5), Some([0., 0., 2.]));
    }
}
