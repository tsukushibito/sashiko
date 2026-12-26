use crate::valley::{self, Layout, Surface};
use sashiko::{
    math::Vec3,
    terrain::{HeightGrid, surface_normal},
};
use sashiko_renderer_pbr::{
    PipelineResult as Result,
    mesh::{MeshData, ShadowPartition},
    pbr::{PbrVertex, Transform},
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
    let normal = surface_normal(p, 1., height);
    vert(p, normal, uv)
}

/// All reaches of a fixed world share one immutable mesh. The same pair of
/// vertices forms the seam between adjacent segments, including region edges.
pub fn water(routes: &sashiko::asset::world::route::Routes) -> Result<Option<MeshData>> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for line in routes.lines().iter().filter(|r| r.section().is_river()) {
        for (i, station) in line.stations().iter().enumerate() {
            let k = vertices.len() as u32;
            for (side, [x, z]) in station.banks().into_iter().enumerate() {
                vertices.push(vert(
                    Vec3::new(x, station.point.y, z),
                    Vec3::Y,
                    [side as f32, station.distance],
                ));
            }
            if i > 0 {
                for triangle in sashiko::asset::world::route::Station::TRIANGLES {
                    indices.extend(triangle.map(|i| k - 2 + i as u32));
                }
            }
        }
    }
    if indices.is_empty() {
        return Ok(None);
    }
    Ok(Some(MeshData::surface(&vertices, &indices)?))
}

#[cfg(feature = "capture")]
pub fn trial_floor() -> Result<MeshData> {
    use crate::valley::forest_trial::height;
    let grid = HeightGrid::sample(Vec3::new(-1000., 0., -1000.), 250, 8., height)?;
    let vertices: Vec<_> = grid
        .vertices()
        .iter()
        .map(|&p| terrain_vertex(p, height))
        .collect();
    Ok(MeshData::surface(
        &vertices,
        grid.triangles().as_flattened(),
    )?)
}

/// Coarse all-weather fallback. A recessed border hides LOD gaps while
/// neighbours change resolution independently.
pub fn proxy(i: usize, layout: &Layout) -> Result<MeshData> {
    let r = valley::cell(i);
    // Edited cells keep every 2 m sample, including odd lattice addresses.
    // Preserve the original 4 m distant mesh on untouched terrain.
    let edited = layout.detailed_proxy(r);
    let ground = |x, z| {
        if edited {
            layout.height(x, z)
        } else {
            valley::ground(x, z)
        }
    };
    let segments = if edited { 50 } else { 25 };
    let grid = HeightGrid::sample(
        Vec3::new((r.x * 100 - 250) as f32, 0., (r.z * 100 - 250) as f32),
        segments,
        100. / segments as f32,
        ground,
    )?;
    let (v, indices) = grid.skirted_mesh(16., |p| terrain_vertex(p, ground))?;
    Ok(MeshData::surface(&v, &indices)?)
}

// Fixed-size region upload classes. Partition the 50 x 50 cells into
// 8 x 8 blocks of at most 7 x 7 quads (64 vertices and 98 triangles).
// Both streams together still fit the two ordinary soil/cliff allocations.
const GRID_BLOCKS: usize = 8;
pub(super) const SHADOW_GRID_SIZE: [usize; 2] = [GRID_BLOCKS * GRID_BLOCKS * 64, 15000 * 2];

fn grid_label(triangle: &[u32; 3]) -> u32 {
    let x = triangle.iter().map(|i| i % 51).min().unwrap();
    let z = triangle.iter().map(|i| i / 51).min().unwrap();
    let blocks = GRID_BLOCKS as u32;
    x * blocks / 50 + (z * blocks / 50) * blocks
}

pub fn plane(surface: &Surface, terrain_meshlets: bool) -> Result<(MeshData, Option<MeshData>)> {
    let grid = &surface.grid;
    let ground = |x, z| surface.layout.height(x, z);
    let vertices: Vec<_> = grid
        .morph_vertices()
        .map(|(p, parent)| terrain_sample(p, ground, [parent, 0.2]))
        .collect();
    if surface.layout.landscape.is_some() {
        let triangles = grid.triangles();
        let indices = triangles.as_flattened();
        let land = if terrain_meshlets {
            let labels: Vec<_> = triangles.iter().map(grid_label).collect();
            MeshData::surface_with_shadow_meshlets(
                &vertices,
                indices,
                ShadowPartition::Labels(&labels),
            )?
        } else {
            MeshData::surface(&vertices, indices)?
        };
        return Ok((land, None));
    }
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
    Ok((
        MeshData::surface(&vertices, &soil)?,
        Some(MeshData::surface(&vertices, &cliff)?),
    ))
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
    Ok(MeshData::surface(&v, &idx)?)
}
const SPHERE_STEPS: u32 = 10;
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
    Ok(MeshData::surface(&v, &i)?)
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
    Ok(MeshData::surface(&v, &idx)?)
}
pub fn model(folder: &Path, name: &str) -> Result<MeshData> {
    let raw = std::fs::read(folder.join(format!("{name}.mesh")))?;
    decode_mesh(&raw, None, generic_vertex, false)
}

fn plant_vertex(v: sashiko::vegetation::cooked::SurfaceVertex) -> Result<PbrVertex> {
    Ok(PbrVertex::new(
        v.position.into(),
        v.normal.into(),
        v.tangent,
        v.uv,
    )?)
}

pub fn tree_model(
    folder: &Path,
    name: &str,
    center: Vec3,
    meshlets: bool,
) -> Result<(MeshData, f32)> {
    measured_model(folder, name, center, meshlets, |bytes| {
        plant_vertex(sashiko::vegetation::cooked::decode(bytes)?)
    })
}

pub fn quiver_model(folder: &Path, name: &str, center: Vec3) -> Result<(MeshData, f32)> {
    measured_model(folder, name, center, false, generic_vertex)
}

fn measured_model<const STRIDE: usize>(
    folder: &Path,
    name: &str,
    center: Vec3,
    meshlets: bool,
    decode: impl Fn(&[u8; STRIDE]) -> Result<PbrVertex>,
) -> Result<(MeshData, f32)> {
    let raw = std::fs::read(folder.join(format!("{name}.mesh")))?;
    // Measure about the same centre used by each placement. A sphere
    // around the root would extend a whole tree height below the ground.
    let mut squared = 0f32;
    let mesh = decode_mesh(
        &raw,
        None,
        |bytes| {
            let vertex = decode(bytes)?;
            let p = Vec3::from_array(vertex.position()) - center;
            squared = squared.max(p.dot(p));
            Ok(vertex)
        },
        meshlets,
    )?;
    Ok((mesh, squared.sqrt()))
}

pub fn herb_mesh(folder: &Path, name: &str, [v, i]: [usize; 2], radius: f32) -> Result<MeshData> {
    use std::io::Read;
    let mut file = std::fs::File::open(folder.join(format!("{name}.mesh")))?;
    let size = 8 + v * sashiko::vegetation::cooked::STRIDE + i * 4;
    if file.metadata()?.len() != size as u64 {
        return Err("invalid herb size".into());
    }
    let mut raw = vec![0; size];
    file.read_exact(&mut raw)?;
    decode_mesh(
        &raw,
        Some((v, i)),
        |bytes| {
            let vertex = sashiko::vegetation::cooked::decode(bytes)?;
            if vertex.position.length() > radius
                || !vertex.uv.iter().all(|u| (0.0..=1.).contains(u))
            {
                return Err("herb outside cooked bounds".into());
            }
            plant_vertex(vertex)
        },
        false,
    )
}
fn generic_vertex(bytes: &[u8; 32]) -> Result<PbrVertex> {
    let words = bytes.as_chunks::<4>().0;
    let a: [f32; 8] = std::array::from_fn(|i| f32::from_le_bytes(words[i]));
    let p = Vec3::new(a[0], a[1], a[2]);
    let normal = Vec3::new(a[3], a[4], a[5]);
    if !a.iter().all(|x| x.is_finite()) || normal.length() < 0.01 {
        return Err("mesh vertex".into());
    }
    Ok(vert(p, normal, [a[6], a[7]]))
}

fn decode_mesh<const STRIDE: usize>(
    raw: &[u8],
    expected: Option<(usize, usize)>,
    decode: impl FnMut(&[u8; STRIDE]) -> Result<PbrVertex>,
    meshlets: bool,
) -> Result<MeshData> {
    if raw.len() < 8 {
        return Err("mesh header".into());
    }
    let uint = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    let n = uint(raw) as usize;
    let m = uint(&raw[4..]) as usize;
    if expected.is_some_and(|e| e != (n, m))
        || n > 500000
        || m > 1500000
        || raw.len() != 8 + n * STRIDE + m * 4
    {
        return Err("mesh size".into());
    }
    let end = 8 + n * STRIDE;
    let v = raw[8..end]
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .map(decode)
        .collect::<Result<Vec<_>>>()?;
    let idx = raw[end..]
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect::<Vec<_>>();
    Ok(if meshlets {
        MeshData::surface_with_shadow_meshlets(&v, &idx, ShadowPartition::Spatial)?
    } else {
        MeshData::surface(&v, &idx)?
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ground_partitions_fit_the_fixed_streaming_classes() {
        let mut groups = std::collections::BTreeMap::<u32, std::collections::BTreeSet<u32>>::new();
        for z in 0..50 {
            for x in 0..50 {
                let a = z * 51 + x;
                let tri = [a, a + 51, a + 1];
                let label = grid_label(&tri);
                assert_eq!(grid_label(&[a + 51, a + 52, a + 1]), label);
                groups
                    .entry(label)
                    .or_default()
                    .extend([a, a + 1, a + 51, a + 52]);
            }
        }
        assert!(groups.values().all(|g| g.len() <= 64));
        assert_eq!(groups.len() * 64, SHADOW_GRID_SIZE[0]);
    }
}
