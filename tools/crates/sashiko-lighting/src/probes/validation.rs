//! Cook-time interpolation check using the same SH and visibility convention as the renderer.
use super::*;
use sashiko_renderer_pbr::pbr::BakedLighting;

fn interpolate(volume: &BakedLighting, p: Vec3, n: Vec3) -> Vec3 {
    let data = volume.rgba32f();
    let word =
        |at: usize, c: usize| f32::from_le_bytes(data[16 * at + c * 4..][..4].try_into().unwrap());
    let keys = volume.scenario_count();
    let header = 2 + keys.max(2);
    let nodes = word(1, 0) as usize;
    let mut size = word(0, 3);
    let mut f: Vec3 = std::array::from_fn(|k| (p[k] - word(0, k)) / size);
    if f.iter().any(|v| !(0.0..=1.).contains(v)) {
        return std::array::from_fn(|k| word(2, k));
    }
    let mut node = 0;
    loop {
        let first = word(header + 3 * node, 0) as usize;
        if first == 0 {
            break;
        }
        let side = f.map(|v| usize::from(v >= 0.5));
        node = first + side[0] + 2 * side[1] + 4 * side[2];
        f = std::array::from_fn(|k| (2. * f[k] - side[k] as f32).clamp(0., 1.));
        size *= 0.5;
    }
    let [x, y, z] = n;
    let basis = [
        1.,
        x,
        y,
        z,
        x * y,
        y * z,
        x * z,
        x * x - y * y,
        3. * z * z - 1.,
    ];
    let coeff = volume.sh_order().coefficient_count();
    let mut sum = [0.; 3];
    let mut norm = 0.;
    for i in 0..8 {
        let corner = corner(i);
        let id = word(header + 3 * node + 1 + i / 4, i % 4) as usize;
        let at = header + 3 * nodes + id * (2 + keys * coeff);
        let delta = std::array::from_fn(|k| (f[k] - corner[k] as f32) * size - word(at + 2 + k, 3));
        let back = crate::dot(delta, n) > 0.;
        let fade = (size * 0.05).max(1e-6);
        let mut vis = 1f32;
        let mut weight = word(at, 3);
        for k in 0..3 {
            weight *= if corner[k] == 0 { 1. - f[k] } else { f[k] };
            let dist = delta[k].abs()
                + if back {
                    (delta[k].signum() * n[k]).max(0.) * fade
                } else {
                    0.
                };
            vis = vis.min(
                (1. + (word(at + usize::from(delta[k] >= 0.), k) - dist) / fade).clamp(0., 1.),
            );
        }
        weight *= vis;
        norm += weight;
        for (c, v) in sum.iter_mut().enumerate() {
            *v += weight
                * basis[..coeff]
                    .iter()
                    .enumerate()
                    .map(|(k, b)| b * word(at + 2 + k, c))
                    .sum::<f32>();
        }
    }
    sum.map(|v| (v / norm.max(1e-6)).max(0.))
}

impl BakeScene {
    /// Compare single-scenario grid resolutions on independently traced surface
    /// receivers. Both the mean and upper tail must support the finer layout.
    pub fn prefer_finer_volume(
        &self,
        coarse: &BakedLighting,
        fine: &BakedLighting,
        light: Lighting,
    ) -> Result<bool, BakeError> {
        let spacing = self
            .bvh
            .0
            .first()
            .map_or(1., |b| {
                (0..3).map(|k| b.hi[k] - b.lo[k]).fold(0., f32::max) / 40.
            })
            .max(0.5);
        let sites: Vec<_> = self
            .area_receiver_rays(spacing, 1024, 9349)?
            .into_iter()
            .filter_map(|(eye, dir)| {
                let h = self.trace(eye, dir, f32::INFINITY)?;
                (!h.backface).then(|| crate::SurfaceSample {
                    position: std::array::from_fn(|k| eye[k] + h.distance * dir[k]),
                    normal: h.normal,
                })
            })
            .collect();
        if sites.is_empty() {
            return Ok(false);
        }
        let truth = self.reference_irradiance(&sites, light, 256)?;
        let metrics = |v: &BakedLighting| {
            let mut errors: Vec<_> = sites
                .iter()
                .zip(&truth)
                .map(|(s, r)| {
                    let rgb = interpolate(v, s.position, s.normal);
                    (0..3).map(|k| (rgb[k] - r[k]).abs() as f64).sum::<f64>() / 3.
                })
                .collect();
            errors.sort_unstable_by(f64::total_cmp);
            (
                errors.iter().sum::<f64>() / errors.len() as f64,
                errors[(errors.len() * 95).div_ceil(100) - 1],
            )
        };
        let (mean, tail) = metrics(coarse);
        let (m, t) = metrics(fine);
        Ok(m <= mean * 1.02 && t <= tail * 1.02 && (m < mean || t < tail))
    }
}
