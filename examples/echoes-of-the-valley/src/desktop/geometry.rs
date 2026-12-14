use echoes_of_the_valley::valley::{self, Layout, Surface};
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
// The same slope must face the sun on both sides of the streaming boundary.
fn terrain_vertex(p: Vec3, height: impl Fn(f32, f32) -> f32) -> PbrVertex {
    terrain_sample(p, height, [p.x() / 5., p.z() / 5.])
}
fn terrain_sample(p: Vec3, height: impl Fn(f32, f32) -> f32, uv: [f32; 2]) -> PbrVertex {
    let (x, z) = (p.x(), p.z());
    let normal = Vec3::new(
        height(x - 1., z) - height(x + 1., z),
        2.,
        height(x, z - 1.) - height(x, z + 1.),
    );
    vert(p, normal, uv)
}

/// Coarse all-weather fallback. A recessed border hides LOD gaps while
/// neighbours change resolution independently.
pub fn proxy(i: usize, layout: &Layout) -> Result<MeshData> {
    let r = valley::cell(i);
    // Edited cells keep every 2 m sample, including odd lattice addresses.
    // Preserve the original 4 m distant mesh on untouched terrain.
    let edited = layout.changed(&Layout::default(), r);
    let ground = |x, z| {
        if edited {
            layout.height(x, z)
        } else {
            valley::ground(x, z)
        }
    };
    let segments = if edited { 50 } else { 25 };
    let grid = sashiko::physics::HeightGrid::sample(
        Vec3::new((r.x * 100 - 250) as f32, 0., (r.z * 100 - 250) as f32),
        segments,
        100. / segments as f32,
        ground,
    )?;
    let mut v: Vec<_> = grid
        .vertices()
        .iter()
        .map(|&p| terrain_vertex(p, ground))
        .collect();
    let mut indices = grid.triangles().as_flattened().to_vec();
    let n = segments as u32;
    let stride = n + 1;
    for j in 0..n {
        for (a, b) in [
            (j, j + 1),
            (n * stride + j, n * stride + j + 1),
            (j * stride, (j + 1) * stride),
            (j * stride + n, (j + 1) * stride + n),
        ] {
            let k = v.len() as u32;
            for index in [a, b] {
                let p = grid.vertices()[index as usize] - Vec3::Y * 16.;
                v.push(terrain_vertex(p, ground));
            }
            indices.extend([a, b, k, k, b, k + 1]);
        }
    }
    Ok(MeshData::pbr(&v, &indices)?)
}

// Half-step vertices interpolate along the exact parent triangle diagonal
// (south west to north east). Keep the shared perimeter fixed across cells.
fn parent_height(points: &[Vec3], index: usize) -> f32 {
    let (x, z) = (index % 51, index / 51);
    if x == 0 || z == 0 || x == 50 || z == 50 {
        return points[index].y();
    }
    let d = match (x % 2, z % 2) {
        (1, 1) => 50,
        (1, 0) => 1,
        (0, 1) => 51,
        _ => 0,
    };
    (points[index - d].y() + points[index + d].y()) * 0.5
}

pub fn plane(surface: &Surface) -> Result<[MeshData; 2]> {
    let grid = &surface.grid;
    let ground = |x, z| surface.layout.height(x, z);
    let vertices: Vec<_> = grid
        .vertices()
        .iter()
        .enumerate()
        .map(|(i, &p)| terrain_sample(p, ground, [parent_height(grid.vertices(), i), 0.2]))
        .collect();
    // Partition the actual collider triangles. Both materials share positions and normals.
    let mut soil = Vec::new();
    let mut cliff = Vec::new();
    for tri in grid.triangles() {
        let [a, b, c] = tri.map(|i| grid.vertices()[i as usize]);
        let n = (b - a).cross(c - a).normalize_or_zero();
        if n.y().abs() < 0.91 {
            cliff.extend_from_slice(tri)
        } else {
            soil.extend_from_slice(tri)
        }
    }
    // The upload pool uses exact byte classes. Non-rasterizing padding lets
    // the cliff/soil split change on every stroke without growing that pool.
    soil.resize(15000, 0);
    cliff.resize(15000, 0);
    Ok([
        MeshData::pbr(&vertices, &soil)?,
        MeshData::pbr(&vertices, &cliff)?,
    ])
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
const SPHERE_STEPS: u32 = 10;
pub const COSTUME_VERTICES: u32 = (SPHERE_STEPS + 1) * (SPHERE_STEPS * 2 + 1) * BONES as u32;
fn sphere(v: &mut Vec<PbrVertex>, idx: &mut Vec<u32>, irregular: bool) {
    let steps = SPHERE_STEPS;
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
            v.push(vert(n * r, n, [u, w]));
            if i < steps * 2 && j < steps {
                let k = offset + j * (steps * 2 + 1) + i;
                let l = k + steps * 2 + 1;
                idx.extend([k, k + 1, l, k + 1, l + 1, l]);
            }
        }
    }
}
pub fn globe(rough: bool) -> Result<MeshData> {
    let mut v = vec![];
    let mut i = vec![];
    sphere(&mut v, &mut i, rough);
    Ok(MeshData::pbr(&v, &i)?)
}
pub const BONES: usize = 10;
/// The cooked tile stores tuft and cluster centers as local u16 coordinates.
pub const TUFTS: usize = 4800;
pub const CLUSTERS: usize = 400;

pub fn tile_bytes(
    folder: &Path,
    kind: &str,
    i: usize,
    magic: [u8; 4],
    size: usize,
) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut file = std::fs::File::open(folder.join(format!("{kind}-{i:02}.tile")))?;
    if file.metadata()?.len() != size as u64 + 8 {
        return Err("invalid region asset length".into());
    }
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    if header[..4] != magic || header[4..] != (i as u32).to_le_bytes() {
        return Err("region asset header or address mismatch".into());
    }
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub fn vegetation(folder: &Path, i: usize, layout: &Layout) -> Result<[MeshData; 3]> {
    let bytes = tile_bytes(folder, "meadow", i, *b"VLY1", (TUFTS + CLUSTERS) * 4)?;
    let tile = valley::cell(i);
    let position = |p: &[u8; 4]| {
        let coord = |cell: i32, a, b| {
            cell as f32 * 100. - 250. + f32::from(u16::from_le_bytes([a, b])) * (100. / 65536.)
        };
        (coord(tile.x, p[0], p[1]), coord(tile.z, p[2], p[3]))
    };
    let (grass, flowers) = bytes.split_at(TUFTS * 4);
    let (petals, stems) = drifts(i, layout, flowers.as_chunks::<4>().0.iter().map(position))?;
    Ok([
        meadow(i, layout, grass.as_chunks::<4>().0.iter().map(position))?,
        petals,
        stems,
    ])
}

fn drifts(
    i: usize,
    layout: &Layout,
    positions: impl Iterator<Item = (f32, f32)>,
) -> Result<(MeshData, MeshData)> {
    let mut stems = Vec::with_capacity(CLUSTERS * 36);
    let mut stem_indices = Vec::with_capacity(CLUSTERS * 36);
    let mut seed = 7513u32 + i as u32;
    let mut rng = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    let mut v = Vec::with_capacity(CLUSTERS * 42);
    let mut indices = Vec::with_capacity(CLUSTERS * 108);
    for (center_x, center_z) in positions {
        for _ in 0..6 {
            let x = center_x + rng() * 3. - 1.5;
            let z = center_z + rng() * 3. - 1.5;
            let p = Vec3::new(x, layout.height(x, z) + 0.19 + 0.16 * rng(), z);
            let r = 0.034 + 0.04 * rng();
            let root = Vec3::new(x, layout.height(x, z) - 0.09, z);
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
fn meadow(
    i: usize,
    layout: &Layout,
    positions: impl Iterator<Item = (f32, f32)>,
) -> Result<MeshData> {
    let mut seed = 1573u32 + i as u32;
    let mut rng = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    let mut v = Vec::with_capacity(TUFTS * 18);
    let mut indices = Vec::with_capacity(TUFTS * 18);
    for (x, z) in positions {
        let moisture = (0.5 + (x * 0.11).sin() * 0.3 + (z * 0.17).cos() * 0.2).clamp(0., 1.);
        let h = (0.18 + 0.45 * rng()) * (0.62 + 0.74 * moisture);
        let p = Vec3::new(x, layout.height(x, z) - 0.04, z);
        let cell = valley::cell(i);
        let uv = [
            (x + 250.) / 100. - cell.x as f32,
            (z + 250.) / 100. - cell.z as f32,
        ];
        for j in 0..6 {
            let a = rng() * TAU;
            let d = Vec3::new(a.cos(), 0., a.sin());
            let pos = p + d * (0.16 * rng());
            let r = d * 0.048;
            let n = d.cross(Vec3::Y) + Vec3::Y;
            let base = v.len() as u32;
            v.push(vert(pos - r, n, uv));
            v.push(vert(pos + r, n, uv));
            v.push(vert(
                pos + Vec3::Y * (h * (0.55 + 0.15 * j as f32)) + d * 0.12,
                n,
                uv,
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
        sphere(&mut v, &mut idx, false);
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
    decode_mesh(&raw, None)
}
pub fn bounded_model(folder: &Path, name: &str, v: usize, i: usize) -> Result<MeshData> {
    use std::io::Read;
    let mut file = std::fs::File::open(folder.join(format!("{name}.mesh")))?;
    let size = 8 + v * 32 + i * 4;
    if file.metadata()?.len() != size as u64 {
        return Err("invalid model size".into());
    }
    let mut raw = vec![0; size];
    file.read_exact(&mut raw)?;
    decode_mesh(&raw, Some((v, i)))
}
fn decode_mesh(raw: &[u8], expected: Option<(usize, usize)>) -> Result<MeshData> {
    if raw.len() < 8 {
        return Err("mesh header".into());
    }
    let uint = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    let n = uint(raw) as usize;
    let m = uint(&raw[4..]) as usize;
    if expected.is_some_and(|e| e != (n, m))
        || n > 500000
        || m > 1500000
        || raw.len() != 8 + n * 32 + m * 4
    {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn morph_preserves_shared_boundary_and_matches_parent_diagonal() {
        let points: Vec<_> = (0..51 * 51)
            .map(|i| {
                let (x, z) = ((i % 51) as f32, (i / 51) as f32);
                Vec3::new(x, x * z + x * x + z * z, z)
            })
            .collect();
        for i in [0, 1, 50, 51, 101, 51 * 50 + 5] {
            assert_eq!(parent_height(&points, i), points[i].y());
        }
        assert_eq!(
            parent_height(&points, 52),
            (points[2].y() + points[102].y()) * 0.5
        );
        assert_eq!(parent_height(&points, 104), points[104].y());
    }
}
