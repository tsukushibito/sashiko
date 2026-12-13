use echoes_of_the_valley::valley::{self, ground};
use sashiko::math::Vec3;
use sashiko_renderer::{
    mesh::{JointWeights, MeshData},
    pbr::{PbrVertex, Transform},
    pipeline::PipelineResult as Result,
};
use std::{
    f32::consts::{PI, TAU},
    path::Path,
};

pub fn basis(p: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Transform {
    Transform::new(std::array::from_fn(|i| {
        [
            x.to_array()[i],
            y.to_array()[i],
            z.to_array()[i],
            p.to_array()[i],
        ]
    }))
    .unwrap()
}
pub fn pose(p: Vec3, s: Vec3, yaw: f32) -> Transform {
    let (a, b) = yaw.sin_cos();
    basis(
        p,
        Vec3::new(b, 0., a) * s.x(),
        Vec3::Y * s.y(),
        Vec3::new(-a, 0., b) * s.z(),
    )
}
pub fn link(a: Vec3, b: Vec3, r: f32, right: Vec3) -> Transform {
    let d = (b - a) * 0.5;
    let z = right.cross(d).normalize_or_zero();
    basis(
        (a + b) * 0.5,
        d.cross(z).normalize_or_zero() * r,
        d * 1.16,
        z * r,
    )
}
fn vert(p: Vec3, n: Vec3, uv: [f32; 2]) -> PbrVertex {
    let n = n.normalize_or_zero();
    let t = if n.x().abs() < 0.97 { Vec3::X } else { Vec3::Z };
    let [x, y, z] = n.cross(t).cross(n).normalize_or_zero().to_array();
    PbrVertex::new(p.to_array(), n.to_array(), [x, y, z, 1.], uv).unwrap()
}
pub fn plane(i: usize) -> Result<MeshData> {
    let grid = valley::grid(valley::cell(i));
    let vertices: Vec<_> = grid
        .vertices()
        .iter()
        .map(|&p| {
            let (x, z) = (p.x(), p.z());
            let normal = Vec3::new(
                ground(x - 1., z) - ground(x + 1., z),
                2.,
                ground(x, z - 1.) - ground(x, z + 1.),
            );
            vert(p, normal, [x / 5., z / 5.])
        })
        .collect();
    Ok(MeshData::pbr(&vertices, grid.triangles().as_flattened())?)
}
pub fn cube() -> Result<MeshData> {
    let mut v = vec![];
    let mut idx = vec![];
    for (normal, t) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
        for n in [normal, -normal] {
            let b = n.cross(t);
            let a = v.len() as u32;
            for (u, w) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
                v.push(vert(n + t * (u * 2. - 1.) + b * (w * 2. - 1.), n, [u, w]));
            }
            idx.extend([a, a + 1, a + 2, a, a + 2, a + 3]);
        }
    }
    Ok(MeshData::pbr(&v, &idx)?)
}
fn sphere(v: &mut Vec<PbrVertex>, idx: &mut Vec<u32>, sky: bool, irregular: bool) {
    let steps = if sky { 56 } else { 10 };
    let offset = v.len() as u32;
    for j in 0..=steps {
        let w = j as f32 / steps as f32;
        let (s, c) = (PI * w).sin_cos();
        for i in 0..=steps * 2 {
            let u = i as f32 / (steps * 2) as f32;
            let (a, b) = ((u - 0.5) * TAU).sin_cos();
            let n = Vec3::new(b * s, c, a * s);
            let r = if irregular {
                1. + (n.x() * 5. + n.z() * 3.).sin() * 0.15 + (n.y() * 6.).cos() * 0.08
            } else {
                1.
            };
            v.push(vert(
                n * r,
                if sky { -n } else { n },
                [u, if sky { w * 0.68 } else { w }],
            ));
            if i < steps * 2 && j < steps {
                let k = offset + j * (steps * 2 + 1) + i;
                let l = k + steps * 2 + 1;
                if sky {
                    idx.extend([k, l, k + 1, k + 1, l, l + 1]);
                } else {
                    idx.extend([k, k + 1, l, k + 1, l + 1, l]);
                }
            }
        }
    }
}
pub fn globe(sky: bool, rough: bool) -> Result<MeshData> {
    let mut v = vec![];
    let mut i = vec![];
    sphere(&mut v, &mut i, sky, rough);
    Ok(MeshData::pbr(&v, &i)?)
}
pub const BONES: usize = 10;
/// Short stems and sun-facing petals in drifts along both routes.
pub fn drifts(i: usize) -> Result<(MeshData, MeshData)> {
    let mut stems = vec![];
    let mut stem_indices = vec![];
    let tile = valley::cell(i);
    let mut seed = 7513u32 + i as u32;
    let mut rng = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    let mut v = Vec::new();
    let mut indices = Vec::new();
    for _ in 0..2100 {
        let center_x = tile.x as f32 * 100. - 250. + rng() * 100.;
        let center_z = tile.z as f32 * 100. - 250. + rng() * 100.;
        let trail = (center_x.abs() - (194. - center_z)).abs();
        if trail > 14.
            && (center_x * 0.17 + center_z * 0.14).sin() + 0.55 * (center_z * 0.4).sin() < 0.83
        {
            continue;
        }
        if center_x.abs() < 1.8 || (center_z > 200. && center_x.abs() < 6.) {
            continue;
        }
        for _ in 0..6 {
            let x = center_x + rng() * 3. - 1.5;
            let z = center_z + rng() * 3. - 1.5;
            let p = Vec3::new(x, ground(x, z) + 0.19 + 0.16 * rng(), z);
            let r = 0.034 + 0.04 * rng();
            let root = Vec3::new(x, ground(x, z) - 0.09, z);
            let b = stems.len() as u32;
            for d in [Vec3::X, Vec3::Z] {
                stems.push(vert(root - d * 0.015, Vec3::Y, [0., 0.]));
                stems.push(vert(root + d * 0.015, Vec3::Y, [1., 0.]));
                stems.push(vert(p, Vec3::Y, [0., 1.]));
            }
            stem_indices.extend([b, b + 1, b + 2, b + 3, b + 4, b + 5]);
            let a = v.len() as u32;
            let n = Vec3::Y + Vec3::Z * (rng() * 0.65);
            v.push(vert(p, n, [0., 0.]));
            for j in 0..6 {
                let (s, c) = (j as f32 * TAU / 6.).sin_cos();
                v.push(vert(p + Vec3::new(c, 0.31 - s * n.z(), s) * r, n, [1., 1.]));
                indices.extend([a, a + 1 + (j + 1) % 6, a + 1 + j]);
            }
        }
    }
    Ok((
        MeshData::pbr(&v, &indices)?,
        MeshData::pbr(&stems, &stem_indices)?,
    ))
}
/// Crossed, tapered seed heads scattered over the curved terrain. One mesh
/// per patch rather than a draw and a transform per plant.
pub fn meadow(i: usize) -> Result<MeshData> {
    let tile = valley::cell(i);
    let mut seed = 1573u32 + i as u32;
    let mut rng = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    let mut v = Vec::new();
    let mut indices = Vec::new();
    for _ in 0..8500 {
        let x = tile.x as f32 * 100. - 250. + rng() * 100.;
        let z = tile.z as f32 * 100. - 250. + rng() * 100.;
        if x.abs() < 2.5 || (x * 0.08).cos() + (z * 0.12).sin() < -0.45 {
            continue;
        }
        let h = 0.18 + 0.45 * rng();
        let p = Vec3::new(x, ground(x, z) - 0.04, z);
        for j in 0..6 {
            let a = rng() * TAU;
            let d = Vec3::new(a.cos(), 0., a.sin());
            let pos = p + d * (0.16 * rng());
            let r = d * 0.048;
            let n = d.cross(Vec3::Y) + Vec3::Y;
            let base = v.len() as u32;
            v.push(vert(pos - r, n, [0., 0.]));
            v.push(vert(pos + r, n, [1., 0.]));
            v.push(vert(
                pos + Vec3::Y * (h * (0.55 + 0.15 * j as f32)) + d * 0.12,
                n,
                [1., 1.],
            ));
            indices.extend([base, base + 1, base + 2]);
        }
    }
    Ok(MeshData::pbr(&v, &indices)?)
}
pub fn costume() -> Result<MeshData> {
    let mut v = vec![];
    let mut idx = vec![];
    let mut w = vec![];
    for bone in 0..BONES {
        sphere(&mut v, &mut idx, false, false);
        w.resize(
            v.len(),
            JointWeights {
                weights: [1., 0., 0., 0.],
                joints: [bone as u16, 0, 0, 0],
            },
        );
    }
    Ok(MeshData::skinned_pbr(&v, &idx, BONES, &w)?)
}
pub fn ring() -> Result<MeshData> {
    let mut v = vec![];
    let mut idx = vec![];
    for k in 0..=96 {
        let (s, c) = (k as f32 * TAU / 96.).sin_cos();
        for r in [0.977, 1.] {
            v.push(vert(Vec3::new(s * r, 0., c * r), Vec3::Y, [0., 0.]));
        }
        let i = 2 * k;
        if k < 96 {
            idx.extend([i, i + 1, i + 2, i + 1, i + 3, i + 2]);
        }
    }
    Ok(MeshData::pbr(&v, &idx)?)
}
pub fn model(folder: &Path, name: &str) -> Result<MeshData> {
    let raw = std::fs::read(folder.join(format!("{name}.mesh")))?;
    if raw.len() < 8 {
        return Err("mesh header".into());
    }
    let uint = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    let n = uint(&raw) as usize;
    let m = uint(&raw[4..]) as usize;
    if n > 500000 || m > 1500000 || raw.len() != 8 + n * 32 + m * 4 {
        return Err("mesh size".into());
    }
    let mut v = Vec::with_capacity(n);
    for bytes in raw[8..8 + n * 32].as_chunks::<32>().0 {
        let a: [f32; 8] = std::array::from_fn(|i| f32::from_bits(uint(&bytes[i * 4..])));
        let p = Vec3::new(a[0], a[1], a[2]);
        let normal = Vec3::new(a[3], a[4], a[5]);
        if !a.iter().all(|x| x.is_finite()) || normal.length() < 0.01 {
            return Err("mesh vertex".into());
        }
        v.push(vert(p, normal, [a[6], a[7]]));
    }
    let idx = raw[8 + n * 32..]
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect::<Vec<_>>();
    Ok(MeshData::pbr(&v, &idx)?)
}
