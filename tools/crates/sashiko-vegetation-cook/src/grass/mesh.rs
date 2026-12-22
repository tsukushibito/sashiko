use super::{Axis, GrassSkeleton, growth::Part};
use crate::{Error, Mesh, Vec3, unit};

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
        // Silvergrass carries paired spikelets along the full bowed
        // raceme. Individual short silk fibres need much less subdivision.
        Part::Silk if a.tile == super::growth::susuki::RACEME_TILE => {
            (if stand { 8 } else { 16 }, 1)
        }
        Part::Silk => (if stand { 3 } else { 5 }, 1),
        Part::Stem if a.sheath() => (a.rings(), if stand { 6 } else { 24 }),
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
        if last != Some(key) {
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
pub(super) fn emit(s: &mut Section, a: &Axis, grid: (usize, usize)) {
    a.emit(&mut s.mesh, grid);
    s.joint.resize(s.mesh.vertices.len(), s.joints.len() as u16);
}
