//! Unit-sky reflection fixture for the rain route. Baked once on scene load.
//! SSR handles local parallax. Misses use a lat-long probe over the right pool.
use super::*;
use std::f32::consts::{PI, TAU};

pub(super) const PROBE: ImageDesc = ImageDesc {
    mip_levels: 7,
    ..ImageDesc::rgba16_float(512, 256)
};
pub(super) const LUT: ImageDesc = ImageDesc::rgba16_float(64, 64);

fn pixel(bytes: &mut Vec<u8>, c: [f32; 3]) {
    for channel in [c[0], c[1], c[2], 1.] {
        bytes.extend(half::f16::from_f32(channel).to_le_bytes());
    }
}

// As in the asset cooker's split sum, integrate GGX half vectors for the
// F0 and F90 coefficients separately. A small table suffices for the lab.
pub(super) fn brdf() -> Vec<u8> {
    const SAMPLES: u32 = 128;
    let mut bytes = Vec::new();
    for y in 0..LUT.height {
        let a2 = ((y as f32 + 0.5) / LUT.height as f32).powi(4).max(1e-6);
        let half = std::array::from_fn::<_, { SAMPLES as usize }, _>(|i| {
            let u = (i as u32).reverse_bits() as f32 / 4294967296.;
            let z = ((1. - u) / (1. + (a2 - 1.) * u)).sqrt();
            let x = (1. - z * z).sqrt() * (TAU * i as f32 / SAMPLES as f32).cos();
            (x, z)
        });
        for x in 0..LUT.width {
            let nv = (x as f32 + 0.5) / LUT.width as f32;
            let vx = (1. - nv * nv).sqrt();
            let g = |n: f32| (a2 + (1. - a2) * n * n).sqrt();
            let (mut scale, mut bias) = (0., 0.);
            for &(hx, hz) in &half {
                let vh = vx * hx + nv * hz;
                let nl = 2. * vh * hz - nv;
                if nl > 0. {
                    let weight = (2. * nl * vh) / (hz * (nv * g(nl) + nl * g(nv))) / SAMPLES as f32;
                    let f = (1. - vh).powi(5);
                    scale += weight * (1. - f);
                    bias += weight * f;
                }
            }
            pixel(&mut bytes, [scale, bias, 0.]);
        }
    }
    bytes
}

pub(super) fn scene(geo: &geometry::Geometry) -> Vec<u8> {
    let eye = Vec3::new(2.4, 0.09, 3.35);
    let faces: Vec<_> = geo
        .triangles
        .iter()
        .zip(geo.records.as_chunks::<32>().0)
        .map(|(triangle, record)| {
            let [a, b, c] = triangle.map(Vec3::from);
            let color = std::array::from_fn(|i| {
                let k = 16 + 4 * i;
                f32::from_le_bytes(record[k..k + 4].try_into().unwrap()) / PI
            });
            (eye - a, b - a, c - a, Vec3::from(color))
        })
        .collect();
    let sample = |ray: Vec3, candidates: &[(Vec3, Vec3, Vec3, Vec3)]| {
        let y = ray.y().max(0.);
        let mut value = Vec3::new(0.39 - 0.2 * y, 0.42 - 0.14 * y, 0.47 - 0.06 * y);
        let mut depth = f32::INFINITY;
        for &(delta, ab, ac, albedo) in candidates {
            let p = ray.cross(ac);
            let det = ab.dot(p);
            if det.abs() < 1e-7 {
                continue;
            }
            let u = delta.dot(p) / det;
            if !(0.0..=1.).contains(&u) {
                continue;
            }
            let q = delta.cross(ab);
            let v = ray.dot(q) / det;
            if v < 0. || u + v > 1. {
                continue;
            }
            let t = ac.dot(q) / det;
            if t > 0. && t < depth {
                depth = t;
                value = albedo * (0.5 + 0.5 * ab.cross(ac).normalize_or_zero().y());
            }
        }
        value
    };
    let (mut w, mut h) = (PROBE.width as usize, PROBE.height as usize);
    let mut data = vec![Vec3::ZERO; w * h];
    let mut candidates = Vec::with_capacity(faces.len());
    // All latitudes at one longitude share a plane through the probe.
    // Intersect rays only with triangles that straddle that plane.
    for x in 0..w {
        let (s, c) = (TAU * ((x as f32 + 0.5) / w as f32 - 0.5)).sin_cos();
        let side = Vec3::new(s, 0., -c);
        candidates.clear();
        candidates.extend(faces.iter().copied().filter(|&(delta, ab, ac, _)| {
            let a = side.dot(delta);
            let b = a - side.dot(ab);
            let c = a - side.dot(ac);
            a.min(b).min(c) <= 1e-5 && a.max(b).max(c) >= -1e-5
        }));
        for y in 0..h {
            let (r, up) = (PI * (y as f32 + 0.5) / h as f32).sin_cos();
            data[y * w + x] = sample(Vec3::new(c * r, up, s * r), &candidates);
        }
    }
    let mut bytes = Vec::new();
    for mip in 0..PROBE.mip_levels {
        if mip > 0 {
            for y in 0..h / 2 {
                for x in 0..w / 2 {
                    let i = 2 * (y * w + x);
                    data[y * w / 2 + x] =
                        (data[i] + data[i + 1] + data[i + w] + data[i + w + 1]) * 0.25;
                }
            }
            w /= 2;
            h /= 2;
        }
        for p in &data[..w * h] {
            pixel(&mut bytes, p.to_array());
        }
    }
    bytes
}
