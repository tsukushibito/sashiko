//! Prepared preview geometry. Skeleton inspection stays independent of the
//! polygon reduction level chosen for the two production meshes.
use super::{Result, editor::Mode};
use crate::studio::Preview;
use sashiko_renderer::{
    core::runtime::ManagedImage, material::PbrParams, mesh::MeshData, pbr::PbrVertex,
};
use sashiko_vegetation::{Mesh, Vec3};

pub const EXPOSURE: [(&str, u32); 4] = [
    ("0–25", 0x5660aa),
    ("25–50", 0x169da8),
    ("50–75", 0xe7b14e),
    ("75–100", 0xff6740),
];

fn tangent(n: Vec3) -> Vec3 {
    n.cross(if n.y().abs() < 0.95 { Vec3::Y } else { Vec3::Z })
        .normalize_or_zero()
}

fn vertex(p: Vec3, n: Vec3, uv: [f32; 2]) -> Result<PbrVertex> {
    let [x, y, z] = tangent(n).to_array();
    Ok(PbrVertex::new(p.into(), n.into(), [x, y, z, 1.], uv)?)
}

fn model(m: &Mesh) -> Result<MeshData> {
    let v = m
        .vertices
        .iter()
        .map(|v| {
            Ok(PbrVertex::new(
                v.position.into(),
                v.normal.into(),
                v.tangent,
                v.uv,
            )?)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(MeshData::pbr(&v, &m.indices)?)
}

pub fn floor() -> Result<MeshData> {
    let mut vertices = vec![vertex(Vec3::new(0., -0.006, 0.), Vec3::Y, [0.; 2])?];
    let mut indices = Vec::new();
    for i in 0..96 {
        let t = std::f32::consts::TAU * i as f32 / 96.;
        let p = Vec3::new(4.7 * t.sin(), -0.006, 4.7 * t.cos());
        vertices.push(vertex(p, Vec3::Y, [0.; 2])?);
        indices.extend([0, i + 1, 1 + (i + 1) % 96]);
    }
    Ok(MeshData::pbr(&vertices, &indices)?)
}
#[derive(Default)]
struct Lines {
    vertices: Vec<PbrVertex>,
    indices: Vec<u32>,
}
impl Lines {
    fn add(&mut self, a: Vec3, b: Vec3, r: f32) -> Result<()> {
        let d = (b - a).normalize_or_zero();
        let u = tangent(d);
        let v = d.cross(u);
        let first = self.vertices.len() as u32;
        for (i, n) in [u, v, -u, -v].into_iter().enumerate() {
            for p in [a, b] {
                self.vertices.push(vertex(p + n * r, n, [0.; 2])?);
            }
            let j = first + 2 * i as u32;
            let k = first + 2 * ((i + 1) % 4) as u32;
            self.indices.extend([j, k, k + 1, j, k + 1, j + 1]);
        }
        Ok(())
    }
}

pub fn parts(
    p: &Preview,
    mode: Mode,
    lod: usize,
    maps: &[ManagedImage],
) -> Result<Vec<(MeshData, PbrParams)>> {
    let mut out = Vec::new();
    if matches!(mode, Mode::Tree | Mode::Bare | Mode::Normals) {
        let level = &p.asset.lods[lod];
        let mut wood = PbrParams::color([1.; 4]);
        wood.textures.base_color = Some(maps[0].snapshot().clone().into());
        wood.textures.normal = Some(maps[1].snapshot().clone().into());
        wood.textures.orm = Some(maps[2].snapshot().clone().into());
        wood.factors.roughness = 1.;
        wood.factors.normal_scale = sashiko_vegetation::cooked::BARK_NORMAL_SCALE as f32;
        wood.textures.emissive = wood.textures.base_color.clone();
        wood.factors.emissive_nits = [0.18, 0.20, 0.24];
        out.push((model(&level.wood)?, wood));
        if mode != Mode::Bare && !level.foliage.indices.is_empty() {
            let mut leaves = PbrParams::leaf_cluster(
                maps[3].snapshot().clone().into(),
                maps[4].snapshot().clone().into(),
                crate::texture::TWIG_CUTOFF as f32,
            );
            // The isolated preview has no sky probe. Approximate its diffuse
            // fill independently of the directional transmission response.
            leaves.factors.emissive_nits = [0.46, 0.51, 0.44];
            out.push((model(&level.foliage)?, leaves));
            if mode == Mode::Normals {
                // Bound the overlay independently of production mesh resolution.
                let vertices = &level.foliage.vertices;
                let step = vertices.len().div_ceil(1200);
                let mut lines = Lines::default();
                let l = p.asset.height * 0.022;
                for v in vertices.iter().step_by(step) {
                    lines.add(v.position, v.position + v.normal * l, l * 0.035)?;
                }
                let mut ink = PbrParams::color([0.03, 0.8, 0.98, 1.]);
                ink.factors.double_sided = true;
                ink.factors.emissive_nits = [0.05, 1.4, 2.0];
                out.push((MeshData::pbr(&lines.vertices, &lines.indices)?, ink));
            }
        }
    } else {
        let mut groups: [Lines; 4] = std::array::from_fn(|_| Lines::default());
        for (base, s) in p.tree.axes() {
            let group = if mode == Mode::Skeleton {
                0
            } else {
                ((s.exposure * 4.) as usize).min(3)
            };
            let ratio = if s.order == 0 { 0.0025 } else { 0.0013 };
            groups[group].add(base, s.tip, p.asset.height * ratio)?;
        }
        for (group, (_, color)) in groups.into_iter().zip(EXPOSURE) {
            if group.indices.is_empty() {
                continue;
            }
            let rgb = if mode == Mode::Skeleton {
                0x342b20
            } else {
                color
            };
            let [r, g, b, _] = super::panel::rgba(rgb);
            let mut material = PbrParams::color([r, g, b, 1.]);
            material.factors.double_sided = true;
            material.factors.emissive_nits = [r, g, b];
            out.push((MeshData::pbr(&group.vertices, &group.indices)?, material));
        }
    }
    Ok(out)
}
