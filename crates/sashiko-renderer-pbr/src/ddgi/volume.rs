use super::layout::{self, FRAME_BYTES};
use crate::core::graph::GraphError;

pub const RAYS_PER_PROBE: u64 = layout::RAYS_PER_PROBE as u64;
/// Bordered 6x6 irradiance, bordered 14x14 distance, world offset and state.
pub const PROBE_TEXELS: u32 = layout::PROBE_TEXELS as u32;
pub const MAX_PANELS: usize = layout::MAX_PANELS;

/// Axis-aligned world bounds in metres. The outer probes sit just inside the
/// bounds at the same offset used to bias a surface receiver.
#[derive(Clone, Copy, Debug)]
pub struct DdgiVolume {
    pub(crate) origin_bias: [f32; 4],
    pub(crate) step_limit: [f32; 4],
    pub(crate) counts: [u32; 3],
}
impl DdgiVolume {
    pub fn new(min: [f32; 3], max: [f32; 3], counts: [u32; 3]) -> Result<Self, GraphError> {
        let ext: [f32; 3] = std::array::from_fn(|i| max[i] - min[i]);
        if counts.iter().any(|n| !(2..=256).contains(n))
            || counts.iter().product::<u32>() > 65535
            || ext.iter().any(|e| !e.is_normal() || *e <= 0.)
        {
            return Err(GraphError::invalid_input(
                "invalid DDGI bounds or probe count",
            ));
        }
        let bias = (0..3)
            .map(|i| ext[i] / counts[i] as f32)
            .fold(f32::INFINITY, f32::min)
            * 0.1;
        let limit = 2. * ext.into_iter().fold(0., f32::max);
        let origin: [f32; 3] = std::array::from_fn(|i| min[i] + bias);
        let step: [f32; 3] = std::array::from_fn(|i| (ext[i] - 2. * bias) / (counts[i] - 1) as f32);
        if !(limit * limit).is_normal()
            || !(bias * 0.004).is_normal()
            || (0..3).any(|i| {
                origin[i] <= min[i]
                    || max[i] - bias >= max[i]
                    || !(origin[i] + step[i]).is_finite()
                    || origin[i] + step[i] <= origin[i]
            })
        {
            return Err(GraphError::invalid_input("unrepresentable DDGI grid"));
        }
        Ok(Self {
            origin_bias: [origin[0], origin[1], origin[2], bias],
            step_limit: [step[0], step[1], step[2], limit],
            counts,
        })
    }
    /// Override the default of twice the longest bound. Distance moments store
    /// metres and square metres, so both must fit the tracing representation.
    pub fn with_max_ray_distance(mut self, metres: f32) -> Result<Self, GraphError> {
        if !(metres * metres).is_normal() || metres <= self.origin_bias[3] * 0.004 {
            return Err(GraphError::invalid_input("invalid DDGI ray distance"));
        }
        self.step_limit[3] = metres;
        Ok(self)
    }
    pub fn probe_count(self) -> u32 {
        self.counts.iter().product()
    }
    pub fn atlas_bytes(self) -> u64 {
        layout::atlas_bytes(self.probe_count())
    }
    pub fn ray_bytes(self) -> u64 {
        layout::ray_bytes(self.probe_count(), layout::RAYS_PER_PROBE)
    }
    /// Dimensions of the sampled RGBA16F PBR publication image.
    pub fn image_extent(self) -> [u32; 2] {
        image_extent(self.probe_count(), 1)
    }
}
pub(super) fn image_extent(probes: u32, levels: u32) -> [u32; 2] {
    // Separate tile rows let PBR filter each bordered octahedron with one tap.
    const WIDTH: u32 = 2048;
    let metadata = (16 * levels + probes).div_ceil(WIDTH);
    let light = 8 * probes.div_ceil(WIDTH / 8);
    let depth = 16 * probes.div_ceil(WIDTH / 16);
    [WIDTH, metadata + light + depth]
}

/// An opaque, two-sided rectangular emitter; half edges are world-space vectors.
/// Keep its geometry out of the static TLAS: trace and shadow queries intersect
/// these rectangles analytically using the same snapshot as their lighting.
#[derive(Clone, Copy, Debug)]
pub struct DdgiPanel {
    rows: [[f32; 4]; 4],
}
impl DdgiPanel {
    /// Use the authored rectangle on both sides. Standard raster lights use
    /// the original and reversed faces; this single panel is their trace geometry.
    pub fn from_rect(light: crate::pbr::RectLight) -> Result<Self, GraphError> {
        let [u, v] = light.half_edges();
        Self::new(light.center(), u, v, light.rgb_nits())
    }

    pub fn new(
        center: [f32; 3],
        u: [f32; 3],
        v: [f32; 3],
        radiance: [f32; 3],
    ) -> Result<Self, GraphError> {
        let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f32>();
        let uu = dot(u, u);
        let vv = dot(v, v);
        if center
            .iter()
            .chain(&u)
            .chain(&v)
            .chain(&radiance)
            .any(|v| !v.is_finite())
            || radiance.iter().any(|v| *v < 0.)
            || !(uu * vv).is_normal()
            || dot(u, v).abs() > (uu * vv).sqrt() * 1e-4
        {
            return Err(GraphError::invalid_input("invalid DDGI panel"));
        }
        Ok(Self {
            rows: [center, u, v, radiance].map(|[x, y, z]| [x, y, z, 0.]),
        })
    }
}

impl DdgiVolume {
    pub(crate) fn frame_bytes(
        self,
        lighting: super::DdgiLighting<'_>,
    ) -> Result<[u8; FRAME_BYTES], GraphError> {
        use crate::pbr::LocalLight;
        let super::DdgiLighting {
            frame,
            seed,
            sky,
            panels,
            lights,
            sun,
        } = lighting;
        let (sky, hemisphere) = match sky {
            super::DdgiSky::Ambient(rgb) => (rgb, 0.),
            super::DdgiSky::UpperHemisphere(rgb) => (rgb, 1.),
        };
        if panels.len().saturating_add(lights.len()) > MAX_PANELS
            || sky.iter().any(|v| !v.is_finite() || *v < 0.)
        {
            return Err(GraphError::invalid_input(
                "invalid DDGI lighting snapshot or local light capacity exceeded",
            ));
        }
        let mut data = [0; FRAME_BYTES];
        let mut records = [[[0.; 4]; 4]; MAX_PANELS];
        let mut rectangles = panels.len();
        let mut punctual = 0;
        for (dst, panel) in records.iter_mut().zip(panels) {
            *dst = panel.rows;
        }
        let vec4 = |[x, y, z]: [f32; 3], w| [x, y, z, w];
        for &light in lights {
            let (point, spot) = match light {
                LocalLight::Rect(rect) | LocalLight::ShadowedRect(rect) => {
                    let [u, v] = rect.half_edges();
                    records[rectangles] = [
                        vec4(rect.center(), rect.range()),
                        vec4(u, 0.),
                        vec4(v, 0.),
                        vec4(rect.rgb_nits(), 0.),
                    ];
                    rectangles += 1;
                    continue;
                }
                LocalLight::Point(point) => (point, None),
                LocalLight::Spot(spot) => (spot.source, Some(spot)),
            };
            let record = &mut records[MAX_PANELS - 1 - punctual];
            record[0] = vec4(point.position(), point.range());
            record[3] = vec4(point.rgb_candela(), 0.);
            if let Some(spot) = spot {
                record[1] = vec4(spot.direction, spot.cosines[0]);
                record[2] = [spot.cosines[1], 1., 0., 0.];
            }
            punctual += 1;
        }
        let mut rows = data.as_chunks_mut::<16>().0.iter_mut();
        let mut row = |words: [u32; 4]| {
            rows.next()
                .unwrap()
                .copy_from_slice(words.map(u32::to_le_bytes).as_flattened())
        };
        row([frame, 0, seed, 0]);
        row(self.origin_bias.map(f32::to_bits));
        row(self.step_limit.map(f32::to_bits));
        row([
            self.counts[0],
            self.counts[1],
            self.counts[2],
            rectangles as u32,
        ]);
        row([sky[0], sky[1], sky[2], hemisphere].map(f32::to_bits));
        for record in records {
            for v in record {
                row(v.map(f32::to_bits));
            }
        }
        row(vec4(sun.direction(), 0.).map(f32::to_bits));
        let [r, g, b] = sun.rgb_lux().map(f32::to_bits);
        row([r, g, b, punctual as u32]);
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sky_semantics_are_part_of_the_lighting_snapshot() {
        use crate::ddgi::{DdgiLighting, DdgiSky};
        let grid = DdgiVolume::new([0.; 3], [1.; 3], [2; 3]).unwrap();
        let frame = |sky| grid.frame_bytes(DdgiLighting::from_panels(0, 3, sky, &[]));
        let sky = [1., 2., 3.];
        let ambient = frame(DdgiSky::Ambient(sky)).unwrap();
        let hemisphere = frame(DdgiSky::UpperHemisphere(sky)).unwrap();
        assert_eq!(&ambient[64..76], &hemisphere[64..76]);
        assert_eq!(ambient[76..80], 0f32.to_le_bytes());
        assert_eq!(hemisphere[76..80], 1f32.to_le_bytes());
        for v in [-1., f32::INFINITY, f32::NAN] {
            assert!(frame(DdgiSky::UpperHemisphere([0., v, 0.])).is_err());
            assert!(frame(DdgiSky::Ambient([0., v, 0.])).is_err());
        }
    }

    #[test]
    fn publication_accounts_for_partial_tiles_and_metadata_rows() {
        assert_eq!(image_extent(8, 1), [2048, 25]);
        assert_eq!(image_extent(256, 1), [2048, 41]);
        assert_eq!(image_extent(257, 1), [2048, 65]);
        assert_eq!(image_extent(2048, 2), [2048, 322]);
        assert_eq!(image_extent(1440, 2), [2048, 241]);
    }

    #[test]
    fn rejects_unrepresentable_grid_and_trace_ranges() {
        assert!(DdgiVolume::new([0.; 3], [1.; 3], [256; 3]).is_err());
        assert!(DdgiVolume::new([1e8; 3], [1e8 + 16.; 3], [8; 3]).is_err());
        let grid = DdgiVolume::new([3., -7., 10.], [5., -4., 14.], [5, 6, 7]).unwrap();
        assert_eq!(grid.probe_count(), 210);
        assert_eq!(grid.with_max_ray_distance(5.).unwrap().step_limit[3], 5.);
        for value in [0., -1., f32::NAN, f32::MAX] {
            assert!(grid.with_max_ray_distance(value).is_err());
        }
    }
}
