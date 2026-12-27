//! Compact skeleton and small shoot clusters shared by the sun and probes.
//! The shadow map samples the spray mask. Probe rays see solid triangles.
use super::*;

/// The distant outline fits each individual fan. Integrate its projected
/// opaque area from the same atlas instead of estimating it by stem length.
/// Stratified samples in triangle coordinates keep the cook deterministic.
fn opacity(atlas: &Atlas, uv: [[f32; 2]; 3]) -> f32 {
    const N: usize = 16;
    let [a, b, c] = uv;
    let mut sum = 0u32;
    for j in 0..N {
        for i in 0..N {
            let mut x = (i as f32 + 0.25) / N as f32;
            let mut y = (j as f32 + 0.5) / N as f32;
            if x + y > 1. {
                x = 1. - x;
                y = 1. - y;
            }
            let at = |k: usize| {
                let t = a[k] + x * (b[k] - a[k]) + y * (c[k] - a[k]);
                ((t * atlas.side as f32) as usize).min(atlas.side - 1)
            };
            sum += u32::from(atlas.pixels[at(1) * atlas.side + at(0)][3]);
        }
    }
    sum as f32 / (255 * N * N) as f32
}
fn area([a, b, c]: [Vec3; 3]) -> f32 {
    0.5 * (b - a).cross(c - a).length()
}
fn projected(atlas: &Atlas, far: &Mesh, fan: usize) -> f32 {
    // One six-sided silhouette (four triangles) per fan.
    far.indices[12 * fan..12 * fan + 12]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|face| {
            let v = face.map(|id| &far.vertices[id as usize]);
            area(v.map(|p| p.position)) * opacity(atlas, v.map(|p| p.uv))
        })
        .sum()
}
pub(super) fn build(model: &Model, far: &Mesh, atlas: &Atlas) -> Shadow {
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
        let offsets = [-x + z * 0.52, x + z * 0.52, -z * 1.21];
        let mask = opacity(atlas, super::crown::shadow_uv(i));
        let original = area(offsets) * mask;
        // Preserve the measured fan's inclination. Limit the reach of a
        // sparse mask so that it cannot cast across an unrelated branch.
        let scale = (projected(atlas, far, i) / original.max(0.00001))
            .sqrt()
            .clamp(0.68, 1.86);
        faces.push(offsets.map(|v| p + v * scale));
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

#[cfg(test)]
pub(super) fn audit(tree: &Game) -> [f32; 2] {
    let mut reference = 0.;
    let mut shadow = 0.;
    for (i, (face, uv)) in tree.shadow.faces[tree.shadow.wood..]
        .iter()
        .zip(&tree.shadow.crown_uv)
        .enumerate()
    {
        reference += projected(&tree.atlas, &tree.levels[3][2], i);
        shadow += area(*face) * opacity(&tree.atlas, *uv);
    }
    [reference, shadow]
}
