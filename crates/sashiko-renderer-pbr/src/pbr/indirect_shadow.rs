//! View-local data for indirect diffuse shadows on static surface pages.
use super::{BakedLighting, PreparedView};
use crate::core::graph::{Graph, GraphError, ImageDesc, ImageView};

pub use crate::geometry::ShadowCapsule;

/// An envelope that cannot be transformed conservatively must stay visible.
pub(crate) fn may_affect(envelope: ShadowCapsule, view: &PreparedView) -> bool {
    tile_bounds(envelope, view.matrix()).is_some()
}

/// Per-view evaluation of diffuse indirect shadows on lightmapped receivers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndirectShadowMode {
    Off,
    #[default]
    Full,
    Half,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ShadowStage {
    Off,
    Full,
    Receiver,
    Resolve,
}

use sashiko_renderer::shadow_tiles::{self, tile_bounds};
#[cfg(feature = "memory-profiling")]
pub use shadow_tiles::ShadowTileStats;
#[cfg(test)]
use shadow_tiles::{GRID, TILES};

pub(crate) struct Workspace(shadow_tiles::Workspace);
impl std::ops::Deref for Workspace {
    type Target = shadow_tiles::Workspace;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Workspace {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl Workspace {
    pub fn new(capacity: usize, tail: Option<ImageDesc>) -> Result<Self, GraphError> {
        shadow_tiles::Workspace::new(capacity, tail).map(Self)
    }
}
/// Sample the constant and linear luminance coefficients of the *irradiance*
/// polynomial. Visibility, relocation and scenario interpolation follow probe_volume.hlsli.
fn direction(volume: &BakedLighting, center: [f32; 3], blend: f32) -> Option<[f32; 4]> {
    let texels = volume.rgba32f().as_chunks::<16>().0;
    let texel = |at: usize| -> [f32; 4] {
        std::array::from_fn(|j| {
            f32::from_le_bytes(texels[at][4 * j..4 * j + 4].try_into().unwrap())
        })
    };
    let bounds = texel(0);
    let mut size = bounds[3];
    let mut f: [f32; 3] = std::array::from_fn(|j| (center[j] - bounds[j]) / size);
    if !f.iter().all(|x| (0.0..=1.0).contains(x)) {
        return None;
    }
    let count = volume.scenario_count();
    let header = 2 + count.max(2);
    let base = header + texel(1)[0] as usize * 3;
    let coeffs = volume.sh_order().coefficient_count();
    let stride = 2 + count * coeffs;
    let phase = blend * (count - 1) as f32;
    let key = phase as usize;
    let mut node = 0;
    loop {
        let at = header + node * 3;
        let first = texel(at)[0] as usize;
        if first == 0 {
            let mut sh = [0.0f64; 4];
            for i in 0..8 {
                let id = texel(at + 1 + i / 4)[i % 4] as usize;
                let p = base + id * stride;
                let minus = texel(p);
                let plus = texel(p + 1);
                let mut weight = minus[3];
                let mut visibility = 1.0f32;
                for j in 0..3 {
                    let side = ((i >> j) & 1) as f32;
                    weight *= if side == 0.0 { 1.0 - f[j] } else { f[j] };
                    let delta = (f[j] - side) * size - texel(p + 2 + j)[3];
                    let wall = if delta >= 0.0 { plus[j] } else { minus[j] };
                    visibility = visibility.min(
                        (1.0 + (wall - delta.abs()) / (size * 0.05).max(1e-6)).clamp(0.0, 1.0),
                    );
                }
                for (k, sum) in sh.iter_mut().enumerate() {
                    let luminance = |scenario| {
                        let c = texel(p + 2 + coeffs * scenario + k);
                        0.2126 * f64::from(c[0])
                            + 0.7152 * f64::from(c[1])
                            + 0.0722 * f64::from(c[2])
                    };
                    let a = luminance(key);
                    let b = luminance((key + 1).min(count - 1));
                    *sum +=
                        (a + (b - a) * f64::from(phase.fract())) * f64::from(weight * visibility);
                }
            }
            if sh[0] <= 0.0 {
                return None;
            }
            let length = sh[1].hypot(sh[2]).hypot(sh[3]);
            if length <= f64::EPSILON * sh[0] {
                return Some([0.; 4]);
            }
            return Some([
                (sh[1] / length) as f32,
                (sh[2] / length) as f32,
                (sh[3] / length) as f32,
                (length / sh[0]).min(1.0) as f32,
            ]);
        }
        node = first;
        for (j, coordinate) in f.iter_mut().enumerate() {
            let high = usize::from(*coordinate >= 0.5);
            node += high << j;
            *coordinate = (2.0 * *coordinate - high as f32).clamp(0.0, 1.0);
        }
        size *= 0.5;
    }
}

impl Workspace {
    pub fn upload(
        &mut self,
        graph: &mut Graph,
        view: &PreparedView,
        volume: &BakedLighting,
        blend: f32,
        capsules: &[ShadowCapsule],
    ) -> Result<Option<ImageView>, GraphError> {
        if !self.encode(view.matrix(), view.extent, volume, blend, capsules)? {
            return Ok(None);
        }
        let image = graph.image("indirect shadow view", self.desc)?;
        graph.upload_image("indirect shadow upload", image, &self.bytes)?;
        Ok(Some(graph.image_view(image, 0, 0)?))
    }

    fn encode(
        &mut self,
        matrix: &[[f32; 4]; 4],
        extent: [u32; 2],
        volume: &BakedLighting,
        blend: f32,
        capsules: &[ShadowCapsule],
    ) -> Result<bool, GraphError> {
        self.0.encode(
            matrix,
            extent,
            |center| direction(volume, center, blend),
            capsules,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposing_scenario_directions_cancel_without_flipping_contact_shadows() {
        let mut bytes = BakedLighting::uniform([[1.; 3]; 2]).unwrap().into_rgba32f();
        for (texel, first) in [(10, 1.0f32), (14, -1.0)] {
            for channel in 0..3 {
                let at = texel * 16 + channel * 4;
                bytes[at..at + 4].copy_from_slice(&first.to_le_bytes());
            }
        }
        let volume = BakedLighting::from_texels(bytes).unwrap();
        assert_eq!(direction(&volume, [0.5; 3], 0.), Some([1., 0., 0., 1.]));
        assert_eq!(direction(&volume, [0.5; 3], 0.5), Some([0.; 4]));
        assert_eq!(direction(&volume, [0.5; 3], 1.), Some([-1., 0., 0., 1.]));
        assert_eq!(direction(&volume, [-0.01; 3], 0.), None);
    }

    #[test]
    fn offscreen_caster_is_retained_when_its_influence_reaches_the_view() {
        let matrix = crate::view::IDENTITY;
        let caster = |x| ShadowCapsule::new([x, 0., 0.5], [x, 0.1, 0.5], 0.05).unwrap();
        assert_eq!(tile_bounds(caster(1.15), &matrix).unwrap()[1][0], GRID - 1);
        assert!(tile_bounds(caster(1.5), &matrix).is_none());
    }

    #[test]
    fn tile_lists_match_all_active_capsules_across_word_boundaries() {
        let volume = BakedLighting::uniform([[1.; 3]]).unwrap();
        let matrix = crate::view::IDENTITY;
        for size in [0, 1, 16, 17, 33, 256] {
            let capsules: Vec<_> = (0..size)
                .map(|i| {
                    let point = [(i % 7) as f32 / 8.0, (i % 5) as f32 / 8.0, 0.5];
                    ShadowCapsule::new(point, point, if i % 8 == 0 { 1.0 } else { 0.03 }).unwrap()
                })
                .collect();
            let mut work = Workspace::new(size, None).unwrap();
            assert_eq!(
                work.encode(&matrix, [151, 93], &volume, 0.0, &capsules)
                    .unwrap(),
                size != 0
            );
            if size == 0 {
                continue;
            }
            let word = |i: usize| {
                f32::from_le_bytes(work.bytes[4 * i..4 * i + 4].try_into().unwrap()) as usize
            };
            for tile in 0..TILES {
                let start = word(4 * (1 + tile));
                let count = word(4 * (1 + tile) + 1);
                let actual: Vec<_> = (start..start + count)
                    .map(|i| (word(i) - 1 - TILES) / 3)
                    .collect();
                let expected: Vec<_> = capsules
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &c)| {
                        let [lo, hi] = tile_bounds(c, &matrix)?;
                        ((lo[0]..=hi[0]).contains(&(tile % GRID))
                            && (lo[1]..=hi[1]).contains(&(tile / GRID)))
                        .then_some(i)
                    })
                    .collect();
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn only_contributing_capsules_consume_capacity_and_a_failed_view_can_retry() {
        let volume = BakedLighting::uniform([[1.; 3]]).unwrap();
        let matrix = crate::view::IDENTITY;
        let mut workspace = Workspace::new(1, None).unwrap();
        let sphere = |z| ShadowCapsule::new([0.5, 0.5, z], [0.5, 0.5, z], 0.01).unwrap();
        let mut encode = |capsules: &[ShadowCapsule]| {
            workspace.encode(&matrix, [101, 81], &volume, 0.0, capsules)
        };
        assert!(!encode(&[sphere(-1.0), sphere(2.0)]).unwrap());
        assert!(encode(&[sphere(0.5), sphere(0.5)]).is_err());
        assert!(encode(&[sphere(2.0), sphere(0.5)]).unwrap());
        assert!(!encode(&[]).unwrap());
    }

    #[test]
    fn perspective_culling_distinguishes_behind_eye_from_eye_plane_crossings() {
        let mut matrix = crate::view::IDENTITY;
        matrix[2][3] = 1.0;
        matrix[3][3] = 0.0;
        let sphere = |z| ShadowCapsule::new([0.0, 0.0, z], [0.0, 0.0, z], 0.1).unwrap();
        assert_eq!(tile_bounds(sphere(-2.0), &matrix), None);
        assert_eq!(
            tile_bounds(sphere(-0.1), &matrix),
            Some([[0; 2], [GRID - 1; 2]])
        );
    }
}
