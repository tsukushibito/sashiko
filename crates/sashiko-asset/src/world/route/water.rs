//! Queries use the same bank vertices, winding and diagonal as the drawn
//! surface. At a bend the nearest point on the centre line is not enough.
use super::{Ribbon, Section, Station, cross, difference, length, mix};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Water {
    pub level: f32,
    pub depth: f32,
    pub velocity: [f32; 2],
}

impl Station {
    /// Consecutive pairs of bank vertices form one quad in the XZ plane.
    pub const TRIANGLES: [[usize; 3]; 2] = [[0, 1, 2], [2, 1, 3]];

    pub fn banks(self) -> [[f32; 2]; 2] {
        [-0.5, 0.5].map(|s| self.offset(s * self.point.width))
    }
}

pub(super) fn quad(a: Station, b: Station) -> [[f32; 2]; 4] {
    let [p, q] = a.banks();
    let [r, s] = b.banks();
    [p, q, r, s]
}

pub(super) fn area([a, b, c]: [[f32; 2]; 3]) -> f32 {
    cross(difference(b, a), difference(c, a))
}

fn fraction([a, b, c]: [[f32; 2]; 3], xz: [f32; 2]) -> Option<[f32; 3]> {
    let (u, v, p) = (difference(b, a), difference(c, a), difference(xz, a));
    let den = cross(u, v);
    let j = cross(p, v) / den;
    let k = cross(u, p) / den;
    let weights = [1. - j - k, j, k];
    weights.iter().all(|&w| w >= -1e-5).then_some(weights)
}

impl Ribbon {
    pub fn water(&self, xz: [f32; 2], ground: f32) -> Option<Water> {
        let Section::River { speed, .. } = self.section() else {
            return None;
        };
        if !ground.is_finite() {
            return None;
        }
        for (a, b) in self.segments(self.lookup.near(xz)) {
            let vertices = quad(a, b);
            for indices in Station::TRIANGLES {
                if let Some(w) = fraction(indices.map(|i| vertices[i]), xz) {
                    let t: f32 = indices
                        .into_iter()
                        .zip(w)
                        .filter_map(|(i, v)| (i >= 2).then_some(v))
                        .sum();
                    let level = mix(a.point.y, b.point.y, t.clamp(0., 1.));
                    let tangent = difference(b.point.xz, a.point.xz);
                    let run = length(tangent);
                    return (ground < level).then(|| Water {
                        level,
                        depth: level - ground,
                        velocity: tangent.map(|v| v / run * speed),
                    });
                }
            }
        }
        None
    }
}
