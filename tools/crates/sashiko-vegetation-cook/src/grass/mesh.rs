use super::{Axis, GrassSkeleton, growth::Part};
use crate::{Error, Mesh, Vec3, Vertex, geometry::tangent_frame, unit};

pub use sashiko_vegetation::grass::Joint;
#[derive(Default, Debug)]
pub struct Section {
    pub mesh: Mesh,
    pub joints: Vec<Joint>,
    pub joint: Vec<u16>,
}
pub struct GrassReference {
    pub sections: Vec<Section>,
    pub height: f32,
    pub span: f32,
    pub count: [usize; 2],
    pub triangles: usize,
}
pub(super) fn divisions(a: &Axis, stand: bool) -> (usize, usize) {
    let [x, y, z] = a.curve;
    let bend = 1. - (y - x).normalize_or_zero().dot((z - y).normalize_or_zero());
    match a.part {
        Part::Silk => (if stand { 3 } else { 5 }, 1),
        Part::Stem | Part::Culm => (1, 3),
        Part::Leaf => {
            let n = (bend * 5. + a.twist.abs() * 1.5) as usize;
            if stand {
                (4 + n.min(4) + usize::from(a.tile >= 8) * (6 + n.min(3)), 2)
            } else {
                (15 + 3 * n, 8)
            }
        }
    }
}
pub fn tessellate(g: &GrassSkeleton, cancel: impl Fn() -> bool) -> Result<GrassReference, Error> {
    tessellate_with(g, Default::default(), cancel)
}
pub fn tessellate_with(
    g: &GrassSkeleton,
    s: super::lod::Settings,
    cancel: impl Fn() -> bool,
) -> Result<GrassReference, Error> {
    s.validate(0)?;
    let mut vertices = 0;
    for a in &g.axes {
        let Some((n, w)) = super::lod::fine(a, g.stand, s) else {
            continue;
        };
        vertices += (n + 1) * (w + 1)
    }
    if vertices > 3_500_000 {
        return Err(Error::Capacity(
            "reference exceeds vertex budget; reduce density or area",
        ));
    }
    let mut sections = vec![Section::default()];
    let mut last = None;
    for a in &g.axes {
        if cancel() {
            return Err(Error::Cancelled);
        }
        let Some(grid) = super::lod::fine(a, g.stand, s) else {
            continue;
        };
        let key = (
            if g.stand {
                Vec3::new((a.root.x() * 10.).floor(), 0., (a.root.z() * 10.).floor())
            } else {
                a.root
            },
            matches!(a.part, Part::Silk | Part::Culm),
        );
        if last != Some(key) || (!g.stand && a.part == Part::Leaf) {
            if sections.last().unwrap().joints.len() == 127 {
                sections.push(Section::default())
            }
            let lag = if key.1 {
                0.55
            } else if g.stand {
                unit(a.seed, 58) * 0.48
            } else {
                unit(a.seed, 48) * 0.24
            };
            sections.last_mut().unwrap().joints.push(Joint {
                root: a.root,
                flexibility: (1. - a.stiffness * 0.84) * (0.78 + unit(a.seed, 14) * 0.32),
                lag,
            });
            last = Some(key);
        }
        emit(sections.last_mut().unwrap(), a, grid);
    }
    let mut span = 0f32;
    let mut height = 0f32;
    let mut triangles = 0;
    for s in &sections {
        triangles += s.mesh.indices.len() / 3;
        for v in &s.mesh.vertices {
            height = height.max(v.position.y());
            span = span.max(v.position.x().abs().max(v.position.z().abs()) * 2.);
        }
    }
    Ok(GrassReference {
        sections,
        height,
        span,
        count: g.count,
        triangles,
    })
}
pub(super) fn emit(s: &mut Section, a: &Axis, (n, w): (usize, usize)) {
    let m = &mut s.mesh;
    let [p, q, r] = a.curve;
    let stem = matches!(a.part, Part::Stem | Part::Culm);
    let leaf = a.part == Part::Leaf;
    for i in 0..=n {
        let linear = i as f32 / n as f32;
        // Put more rings near the tightest part of a bowed blade.
        let t = if leaf && n >= 4 {
            linear + 0.055 * (linear * std::f32::consts::TAU).sin()
        } else {
            linear
        };
        let dir = ((q - p) * (1. - t) + (r - q) * t).normalize_or_zero();
        let face = dir.cross(a.side).normalize_or_zero();
        let (sn, cs) = (t * a.twist).sin_cos();
        let across = face.cross(dir) * cs + face * sn;
        let up = dir.cross(across);
        let center = a.point(t);
        let taper = if stem {
            1. - 0.2 * t
        } else if leaf {
            (0.58 + 0.42 * (t * 5.).min(1.)) * (1. - 0.985 * t.powf(2.25))
        } else {
            1. - 0.79 * t
        };
        for j in 0..=w {
            let u = j as f32 / w as f32;
            let x = 2. * u - 1.;
            let (shift, normal, tan) = if stem {
                let (sn, cs) = (u * std::f32::consts::TAU).sin_cos();
                let radial = up * cs + across * sn;
                (radial, radial, across * cs - up * sn)
            } else {
                let ridge = if a.tile >= 8 && leaf { 0.108 } else { 0. };
                let steep = 2. * x * a.fold
                    - if x.abs() < 0.27 {
                        ridge * 3.6 * x.signum()
                    } else {
                        0.
                    };
                let relief = a.fold * x * x + ridge * (1. - x.abs() * 4.).max(0.);
                let ragged = if x.abs() > 0.9 && t > 0.61 {
                    a.damage * unit(a.seed, i as u64)
                } else {
                    0.
                };
                (
                    across * x * (1. - ragged) + up * relief,
                    (up - across * steep).normalize_or_zero(),
                    across + up * steep,
                )
            };
            let pos = center + shift * (a.width * 0.5 * taper);
            // The basal sheaths are fixed. The culm and every filament above it
            // share one root-space shear, including at the attachment point.
            let amt = match a.part {
                Part::Stem => 0.,
                Part::Leaf => t * (0.7 + 0.3 * t),
                Part::Culm => t,
                Part::Silk => 1.,
            };
            let amt = if pos.y() - a.root.y() < 0.001 {
                0.
            } else {
                amt
            };
            let idx = m.vertices.len() as u32;
            m.vertices.push(Vertex {
                position: pos,
                normal,
                uv: [
                    (a.tile as f32 + 0.04 + 0.92 * u) / 16.,
                    0.002
                        + 0.996
                            * if leaf {
                                t * (a.ambient + (1. - a.ambient) * t)
                            } else {
                                t
                            },
                ],
                tangent: tangent_frame(normal, tan, -1.),
                wind: [amt, t],
            });
            s.joint.push(s.joints.len() as u16);
            if i > 0 && j > 0 {
                let b = idx - (w as u32 + 1);
                m.indices.extend([b - 1, idx - 1, b, b, idx - 1, idx]);
            }
        }
    }
}
