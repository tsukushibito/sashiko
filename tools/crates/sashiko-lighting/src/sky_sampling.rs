//! Balance surface or volume transport rays with solid-angle importance sampling of HDR skies.
use crate::{Texture, Vec3, dot};
use std::f32::consts::{PI, TAU};

impl crate::BakeScene {
    pub(super) fn sky_table(&self, light: crate::Lighting) -> Option<(&Texture, f32)> {
        let map = light.environment?;
        let index = self.textures[map.texture].sky_distribution?;
        Some((&self.textures[index], map.yaw_radians))
    }
}

pub(super) fn distribution(texture: &Texture) -> Option<Texture> {
    let (w, h) = (texture.width, texture.height);
    let row_area = |y: usize| {
        let angle = std::f64::consts::PI / h as f64;
        std::f64::consts::TAU / w as f64
            * ((angle * y as f64).cos() - (angle * (y + 1) as f64).cos())
    };
    let luminance = |p: &[f32; 4]| {
        0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
    };
    let mut integral = 0.;
    let mut peak = 0.0_f64;
    for (y, row) in texture.pixels.chunks_exact(w).enumerate() {
        let area = row_area(y);
        for p in row {
            let value = luminance(p);
            integral += value * area;
            peak = peak.max(value);
        }
    }
    // Cosine sampling integrates a constant sky exactly.
    if peak <= 8. * integral / (4. * std::f64::consts::PI) {
        return None;
    }
    let mut cumulative = 0.;
    let mut previous = 0.;
    let mut pixels = Vec::with_capacity(w * h);
    for (y, row) in texture.pixels.chunks_exact(w).enumerate() {
        let area = row_area(y);
        for p in row {
            cumulative += luminance(p) * area;
            let cdf = (cumulative / integral) as f32;
            // UV-space density / (2*pi); divide by sin(theta) for PDF * pi.
            let density = f64::from(cdf - previous) * (w * h) as f64 / std::f64::consts::TAU;
            pixels.push([cdf, density as f32, previous, 0.]);
            previous = cdf;
        }
    }
    Some(Texture {
        width: w,
        height: h,
        pixels,
        sky_distribution: None,
    })
}

pub(super) fn mixture_ray(
    table: &Texture,
    yaw: f32,
    normal: Option<Vec3>,
    j: u32,
    samples: u32,
) -> (Vec3, f32) {
    let sky_count = samples / 2;
    let domain_count = samples - sky_count;
    let (ray, u, v, radial) = if j < sky_count {
        let sample = ((j as f32 + 0.5) / sky_count as f32).min(1.0_f32.next_down());
        let cell = table.pixels.partition_point(|p| p[0] <= sample);
        let [cdf, _, previous, _] = table.pixels[cell];
        // Jitter with the same tent kernel as bilinear radiance lookup. A
        // single bright texel is sampled throughout its footprint, including
        // across the seam. Reflection at a pole reproduces the clamped row.
        let tent = |u: f32| {
            if u < 0.5 {
                (2. * u).sqrt() - 1.
            } else {
                1. - (2. * (1. - u)).sqrt()
            }
        };
        let sub_row = (sample - previous) / (cdf - previous);
        let sub_col = (j.reverse_bits() as f32 / 4294967296. + 0.5 / sky_count as f32).fract();
        let u = ((cell % table.width) as f32 + 0.5 + tent(sub_col)) / table.width as f32;
        let v = ((cell / table.width) as f32 + 0.5 + tent(sub_row)) / table.height as f32;
        let v = v.abs().min(2. - v);
        let (radial, z) = (PI * v).sin_cos();
        let (sin, cos) = (TAU * (u - 0.5) - yaw).sin_cos();
        ([radial * cos, z, radial * sin], u, v, radial)
    } else {
        let i = j - sky_count;
        let ray = match normal {
            Some(n) => crate::transport::hemisphere(
                n,
                (i as f32 + 0.5) / domain_count as f32,
                i.reverse_bits() as f32 / 4294967296.,
            ),
            None => super::probes::probe_ray(i, domain_count),
        };
        let u = 0.5 + (ray[2].atan2(ray[0]) + yaw) / TAU;
        let v = ray[1].clamp(-1., 1.).acos() / PI;
        (ray, u, v, ray[0].hypot(ray[2]))
    };
    let half = 0.5 / table.height as f32;
    let density =
        table.sample([u, v.clamp(half, 1. - half)], Default::default())[1] / radial.max(1e-10);
    // Both densities are expressed as PDF times pi; the uniform sphere gives 1/4.
    let domain = normal.map_or(0.25, |n| dot(n, ray).max(0.));
    let mixture = (domain_count as f32 * domain + sky_count as f32 * density) / samples as f32;
    (ray, if domain > 0. { domain / mixture } else { 0. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BakeScene, Lighting, SurfaceSample};

    #[test]
    fn bright_sky_patch_keeps_its_projected_energy_as_the_receiver_tilts() {
        let (w, h) = (128, 64);
        let mut pixels = vec![[0.1; 4]; w * h];
        // Centre the patch on one of the original 64 cosine rays.
        let ray = crate::transport::hemisphere(
            [0., 1., 0.],
            54.5 / 64.,
            54u32.reverse_bits() as f32 / 4294967296.,
        );
        let x = ((0.5 + ray[2].atan2(ray[0]) / TAU) * w as f32) as usize;
        let y = (ray[1].acos() / PI * h as f32) as usize;
        pixels[y * w + x] = [1500., 900., 300., 1.];
        let tex = Texture::new(w, h, pixels).unwrap();
        let mut scene = BakeScene::new(vec![], vec![], vec![]).unwrap();
        let sky = scene.add_sky_map(tex, 0.2).unwrap();
        let light = Lighting::environment_map(sky, 1.);
        for tilt in [-0.15_f32, 0., 0.15] {
            let normal = [tilt.sin(), tilt.cos(), 0.];
            let sample = SurfaceSample {
                normal,
                position: [0.; 3],
            };
            let computed = scene.reference_irradiance(&[sample], light, 64).unwrap()[0];
            // Midpoint quadrature over the complete filtered panorama is independent
            // of the two proposals and also checks yaw and per-channel energy.
            let mut reference = [0.0_f64; 3];
            for y in 0..4 * h {
                let theta = PI * (y as f32 + 0.5) / (4 * h) as f32;
                let area = theta.sin() * PI * TAU / (16 * w * h) as f32;
                for x in 0..4 * w {
                    let phi = TAU * ((x as f32 + 0.5) / (4 * w) as f32 - 0.5);
                    let d = [
                        theta.sin() * phi.cos(),
                        theta.cos(),
                        theta.sin() * phi.sin(),
                    ];
                    let rgb = scene.sky_radiance(light, d);
                    for c in 0..3 {
                        reference[c] += f64::from(area * dot(normal, d).max(0.) * rgb[c]);
                    }
                }
            }
            for (actual, expected) in computed.into_iter().zip(reference) {
                assert!(
                    (f64::from(actual) / expected - 1.).abs() < 0.15,
                    "{actual} vs {expected}"
                );
            }
        }
    }
}
