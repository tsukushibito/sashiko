//! Prepared preview geometry. Skeleton inspection stays independent of the
//! polygon reduction level chosen for the two production meshes.
use super::{Result, editor::Mode};
use crate::studio::Preview;
use sashiko_renderer_pbr::{material::graph as ir, mesh::MeshData, pbr::PbrVertex};
use sashiko_vegetation_cook::{Mesh, Vec3};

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
    Ok(MeshData::surface(&v, &m.indices)?)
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
    Ok(MeshData::surface(&vertices, &indices)?)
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
    Wire(usize),
    Proxy,
}

impl Inspection {
    pub(super) fn for_view(mode: Mode, lod: usize) -> Option<Self> {
        match mode {
            Mode::Tree | Mode::Bare => None,
            Mode::Normals => Some(Self::Normals(lod)),
            Mode::Exposure => Some(Self::Exposure),
            Mode::Skeleton => Some(Self::Skeleton),
            Mode::Wire => Some(Self::Wire(lod)),
            Mode::Proxy => Some(Self::Proxy),
        }
    }

    pub(super) fn parts(self, p: &Preview) -> Result<Vec<(MeshData, ir::MaterialGraph)>> {
        let mut out = Vec::new();
        if let Self::Normals(lod) | Self::Wire(lod) = self {
            let mut lines = Lines::default();
            let mut inspect = |mesh: &Mesh| -> Result<()> {
                if mesh.indices.is_empty() {
                    return Ok(());
                }
                let v = &mesh.vertices;
                if matches!(self, Self::Wire(_)) {
                    let mut edges = std::collections::BTreeSet::new();
                    for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
                        for (i, j) in [(a, b), (b, c), (c, a)] {
                            if edges.insert((i.min(j), i.max(j))) {
                                lines.add(
                                    v[i as usize].position,
                                    v[j as usize].position,
                                    p.height() * 0.0011,
                                )?;
                            }
                        }
                    }
                } else {
                    let length = p.height() * 0.033;
                    for vertex in v.iter().step_by(v.len().div_ceil(1200)) {
                        lines.add(
                            vertex.position,
                            vertex.position + vertex.normal * length,
                            length * 0.035,
                        )?;
                    }
                }
                Ok(())
            };
            match p {
                Preview::Pine(_) => unreachable!(),
                Preview::Grass(g) => {
                    for section in g.mesh.sections.iter().take(1) {
                        inspect(&section.mesh)?;
                    }
                }
                // The woodland editor inspects leaf normals. Keep the
                // bark in the wireframe, but out of both A/B overlays.
                Preview::Imported(tree)
                    if tree.woodland.is_some() && matches!(self, Self::Normals(_)) =>
                {
                    inspect(&tree.model.parts[1].levels[lod])?;
                }
                Preview::Imported(tree) => {
                    for part in &tree.model.parts {
                        inspect(&part.levels[lod])?;
                    }
                }
                Preview::Herb(h) => inspect(&h.asset.lods[lod])?,
                Preview::Tree(t) => {
                    let level = &t.asset.lods[lod];
                    if matches!(self, Self::Wire(_)) {
                        inspect(&level.wood)?;
                    }
                    inspect(&level.foliage)?;
                }
            }
            if !lines.indices.is_empty() {
                let fill = if matches!(self, Self::Wire(_)) {
                    [0.02, 0.12, 0.13]
                } else {
                    [0.05, 1.4, 2.]
                };
                let ink = overlay([0.03, 0.8, 0.98], fill);
                out.push((MeshData::surface(&lines.vertices, &lines.indices)?, ink));
            }
        } else if let Preview::Grass(g) = p {
            let mut lines = Lines::default();
            for a in g.skeleton.axes.iter().take(6000) {
                for i in 0..5 {
                    lines.add(
                        a.point(i as f32 * 0.2),
                        a.point((i + 1) as f32 * 0.2),
                        0.00032,
                    )?;
                }
            }
            out.push((
                MeshData::surface(&lines.vertices, &lines.indices)?,
                overlay([0.12, 0.29, 0.09], [0.05, 0.13, 0.06]),
            ));
        } else if let Preview::Herb(h) = p {
            let ink = overlay([0.12, 0.29, 0.09], [0.05, 0.13, 0.06]);
            if self == Self::Proxy {
                if let Some(shadow) = &h.asset.shadow {
                    out.push((model(shadow)?, ink));
                }
            } else {
                let mut lines = Lines::default();
                for [a, b, c] in h.plant.axes() {
                    let mut start = a;
                    for i in 1..=6 {
                        let t = i as f32 / 6.;
                        let end = a * ((1. - t) * (1. - t)) + b * (2. * t * (1. - t)) + c * (t * t);
                        if (end - start).length() > 1e-7 {
                            lines.add(start, end, p.height() * 0.0028)?;
                        }
                        start = end;
                    }
                }
                out.push((MeshData::surface(&lines.vertices, &lines.indices)?, ink));
            }
        } else if let Preview::Tree(p) = p {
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
                let material = overlay([r, g, b], [r, g, b]);
                out.push((
                    MeshData::surface(&group.vertices, &group.indices)?,
                    material,
                ));
            }
        }
        Ok(out)
    }
}

fn overlay(color: [f32; 3], fill: [f32; 3]) -> ir::MaterialGraph {
    ir::Material::dielectric()
        .base_color(color)
        .emission_nits(fill)
        .with_coverage(ir::Coverage {
            double_sided: true,
            ..Default::default()
        })
}
