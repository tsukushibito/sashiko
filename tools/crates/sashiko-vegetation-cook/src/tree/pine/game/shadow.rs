//! Compact skeleton and small shoot clusters shared by the sun and probes.
//! The shadow map samples the spray mask. Probe rays see solid triangles.
use super::*;

pub(super) fn build(model: &Model) -> Shadow {
    let mut faces = Vec::new();
    for shaft in &model.topology.shafts {
        let part = &model.parts[shaft.part];
        let (sides, steps) = match (part.surface, shaft.sides) {
            (Surface::Bole, _) => (8, (shaft.rings - 1).div_ceil(26)),
            (Surface::Root, 56) => (4, 5),
            (Surface::Limb, 40) => (3, 5),
            _ => continue,
        };
        let stride = shaft.sides + 1;
        let vertex = |s: usize, t: usize| {
            let row = (shaft.rings - 1) * t / steps;
            let col = (shaft.sides * s + sides / 2) / sides;
            let at = |i: usize| part.mesh.vertices[shaft.first + row * stride + i].position;
            let p = at(col);
            // Keep the coarse caster inside the curved visible stem. A
            // protruding chord would paint a black wedge on the lit bark.
            let center = (at(0) + at(shaft.sides / 2)) * 0.5;
            let inset = if part.surface == Surface::Root {
                0.66
            } else {
                0.90
            };
            center + (p - center) * inset
        };
        for t in 0..steps {
            for s in 0..sides {
                let a = vertex(s, t);
                let b = vertex(s + 1, t);
                let c = vertex(s, t + 1);
                let d = vertex(s + 1, t + 1);
                faces.extend([[a, b, c], [c, b, d]]);
            }
        }
    }
    let wood = faces.len();
    let t = &model.topology;
    for (i, group) in t.fans.iter().enumerate() {
        let tips = &t.tips[group.start..t.fans.get(i + 1).map_or(t.tips.len(), |g| g.start)];
        let ends = || tips.iter().map(|&(id, p)| p.point(model.shoots[id].bud));
        let center = ends().fold(Vec3::ZERO, |s, p| s + p) / tips.len() as f32;
        let axis = (center - group.origin).normalize_or_zero();
        // One sample of the crown density per fan. Keep separate
        // inclinations to avoid a set of parallel probe occluders.
        let side = Vec3::Y.cross(axis).normalize_or_zero();
        let u = (side + radial(axis, unit(i as u64, 77) * TAU) * 0.48).normalize_or_zero();
        let span = |n: Vec3| {
            ends()
                .map(|p| ((p - center).dot(n)).abs())
                .fold(0., f32::max)
        };
        let x = u * (0.065 + span(u) * 0.74);
        let z = axis * (0.067 + span(axis) * 0.73);
        let p = center - Vec3::Y * 0.09 - axis * 0.06;
        faces.push([p - x + z * 0.52, p + x + z * 0.52, p - z * 1.21]);
    }
    let crown_uv = (0..faces.len() - wood)
        .map(super::crown::shadow_uv)
        .collect();
    Shadow {
        faces,
        wood,
        crown_uv,
    }
}
