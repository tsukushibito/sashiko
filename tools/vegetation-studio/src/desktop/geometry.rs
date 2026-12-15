//! Prepared preview geometry. Skeleton inspection stays independent of the
//! polygon reduction level chosen for the two production meshes.
use super::{Result, editor::Mode};
use crate::studio::Preview;
use sashiko_renderer::{material::PbrParams, mesh::MeshData, pbr::PbrVertex};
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

pub(super) fn model(m: &Mesh) -> Result<MeshData> {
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

/// Diagnostics are generated on demand. Changing LOD only changes a
/// normal overlay. Exposure and skeleton views use the original axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Inspection {
    Normals(usize),
    Exposure,
    Skeleton,
}

impl Inspection {
    pub(super) fn for_view(mode: Mode, lod: usize) -> Option<Self> {
        match mode {
            Mode::Tree | Mode::Bare => None,
            Mode::Normals => Some(Self::Normals(lod)),
            Mode::Exposure => Some(Self::Exposure),
            Mode::Skeleton => Some(Self::Skeleton),
        }
    }

    pub(super) fn parts(self, p: &Preview) -> Result<Vec<(MeshData, PbrParams)>> {
        let mut out = Vec::new();
        if let Self::Normals(lod) = self {
            let level = &p.asset.lods[lod];
            if !level.foliage.indices.is_empty() {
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
        } else {
            let mut groups: [Lines; 4] = std::array::from_fn(|_| Lines::default());
            for (base, s) in p.tree.axes() {
                let group = if self == Self::Skeleton {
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
                let rgb = if self == Self::Skeleton {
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
}
