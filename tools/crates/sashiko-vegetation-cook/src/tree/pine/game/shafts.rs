//! Resample the original section rings after the branch collar solver. A
//! decimator operating across touching charts can sever a fork or pull the
//! UV seam apart. Keep both copies of a seam and both ends of every shaft.
use super::*;

/// The centre line after sampling can differ from the master by several
/// centimetres. Reattach the first ring and the spray pivot to this line.
#[derive(Default)]
pub(super) struct Axes {
    points: Vec<Vec3>,
    shafts: Vec<Range<usize>>,
}

impl Axes {
    pub(super) fn attach(&self, parent: Option<usize>, p: Vec3) -> Vec3 {
        let Some(id) = parent else { return p };
        let mut nearest = p;
        let mut best = f32::INFINITY;
        for pair in self.points[self.shafts[id].clone()].windows(2) {
            let a = pair[0];
            let axis = pair[1] - a;
            let t = ((p - a).dot(axis) / axis.dot(axis).max(1e-12)).clamp(0., 1.);
            let q = a + axis * t;
            let error = (q - p).dot(q - p);
            if error < best {
                best = error;
                nearest = q;
            }
        }
        debug_assert!(best.is_finite(), "a reduced child needs its parent");
        nearest
    }
}

// Number of sides and longitudinal intervals. Preserve the joined ring
// where a very long bole was split for the author's 16-bit index buffers.
fn sampling(kind: Surface, shaft: &Shaft, level: usize) -> Option<(usize, usize)> {
    let last = shaft.rings - 1;
    let (sides, steps) = match kind {
        Surface::Bole => ([96, 32, 12][level], last.div_ceil([3, 11, 31][level])),
        Surface::Root => match shaft.sides {
            56 => [(28, 52), (10, 13), (5, 5)][level],
            18 if level < 2 => [(7, 12), (4, 4)][level],
            _ if level == 0 => (4, 5),
            _ => return None,
        },
        Surface::Limb => match shaft.sides {
            40 => [(14, 24), (7, 12), (4, 6)][level],
            18 => [(9, 7), (4, 3), (3, 2)][level],
            // Far fans now sit on individual second-order forks. Keep
            // the supporting bough and its bend at every level.
            14 => [(6, 7), (4, 4), (3, 2)][level],
            9 | 8 if level < 2 => [(4, 4), (3, 2)][level],
            5 if level == 0 => (3, 1),
            _ => return None,
        },
        _ => unreachable!(),
    };
    Some((sides.min(shaft.sides), steps.min(last)))
}

fn reduce(model: &Model, shaft: &Shaft, mesh: &mut Mesh, level: usize, axes: &mut Axes) {
    let part = &model.parts[shaft.part];
    let Some((sides, steps)) = sampling(part.surface, shaft, level) else {
        return;
    };
    let source = &part.mesh.vertices[shaft.first..];
    let stride = shaft.sides + 1;
    let start = mesh.vertices.len() as u32;
    let out = (sides + 1) as u32;
    let mut shift = Vec3::ZERO;
    for row in 0..=steps {
        // Retain extra samples in the flare of thick branches and roots.
        let f = row as f32 / steps as f32;
        let f = if part.surface != Surface::Bole && shaft.sides >= 40 {
            0.65 * f + 0.35 * f * f
        } else {
            f
        };
        let at = (f * (shaft.rings - 1) as f32).round() as usize * stride;
        for i in 0..=sides {
            let col = (i * shaft.sides + sides / 2) / sides;
            let mut v = source[at + col];
            if part.surface == Surface::Limb && shaft.sides <= 14 && level != 0 {
                // Preserve a sub-pixel connection to the spray. The extra
                // radius falls below a third of a pixel at the switch.
                v.position += v.normal * if level == 1 { 0.002 } else { 0.004 };
            }
            mesh.vertices.push(v);
            if row != 0 && i < sides {
                let k = start + row as u32 * out + i as u32;
                join(mesh, k - out, k);
            }
        }
        if part.surface == Surface::Limb {
            let first = mesh.vertices.len() - out as usize;
            let ring = &mut mesh.vertices[first..];
            // The last vertex repeats the first at the texture seam.
            let center = ring[..sides]
                .iter()
                .fold(Vec3::ZERO, |sum, v| sum + v.position)
                / sides as f32;
            if row == 0 {
                shift = axes.attach(shaft.parent, center) - center;
            }
            let correction = shift * (1. - f).powi(3);
            for v in ring {
                v.position += correction;
            }
            axes.points.push(center + correction);
        }
    }
    if level == 1 && part.surface == Surface::Limb && matches!(shaft.sides, 8 | 9) {
        let axis = &axes.points[axes.points.len() - steps - 1..];
        support_spray(&mut mesh.vertices[start as usize..], axis, sides);
    }
    // At range, the spray covers the subpixel end cap on each twig.
    if shaft.cap && (level == 0 || shaft.sides >= 14) {
        let tip = source[shaft.rings * stride
            + if part.surface == Surface::Bole {
                stride
            } else {
                0
            }];
        let center = mesh.vertices.len() as u32;
        mesh.vertices.push(tip);
        for i in center - out..center - 1 {
            mesh.indices.extend([center, i, i + 1]);
        }
    }
}

// A long diagonal can fall entirely between pixel centres after its
// terminal rings have been reduced to triangles. Bound the slenderness
// of just the shafts supporting middle cards, preserving every pivot.
fn support_spray(vertices: &mut [Vertex], axis: &[Vec3], sides: usize) {
    let length = axis.windows(2).map(|p| (p[1] - p[0]).length()).sum::<f32>();
    let radius = |ring: &[Vertex], center: Vec3| {
        ring[..sides]
            .iter()
            .map(|v| (v.position - center).length())
            .sum::<f32>()
            / sides as f32
    };
    let base = radius(vertices, axis[0]);
    // Leave short forks under half a metre alone and limit the tip
    // radius on metre-long stems to 9 mm. Never widen past the base.
    let tip = ((length - 0.5) * 0.018).clamp(0., 0.009).min(0.90 * base);
    for (i, (ring, &center)) in vertices
        .chunks_exact_mut(sides + 1)
        .zip(axis)
        .enumerate()
        .skip(1)
    {
        let current = radius(ring, center);
        let target = tip * (1.1 - 0.1 * i as f32 / (axis.len() - 1) as f32);
        if current > 0. && current < target {
            for v in ring {
                v.position = center + (v.position - center) * (target / current);
            }
        }
    }
}

pub(super) fn build(model: &Model) -> ([[Mesh; 3]; 3], [Axes; 3]) {
    let mut wood = <[[Mesh; 3]; 3]>::default();
    let mut axes = <[Axes; 3]>::default();
    for shaft in &model.topology.shafts {
        let slot = match model.parts[shaft.part].surface {
            Surface::Root => 0,
            Surface::Bole => 1,
            Surface::Limb => 2,
            _ => unreachable!(),
        };
        for (level, mesh) in wood[slot].iter_mut().enumerate() {
            let links = &mut axes[level];
            let start = links.points.len();
            reduce(model, shaft, mesh, level, links);
            links.shafts.push(start..links.points.len());
        }
    }
    (wood, axes)
}

#[cfg(test)]
mod tests;
