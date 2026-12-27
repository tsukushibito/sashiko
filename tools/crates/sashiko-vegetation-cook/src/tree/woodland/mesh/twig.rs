//! Terminal shoots are thick enough to hold the last leaf. Cedar axes
//! end in needles and can taper to points even at close range.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Twig {
    Bud,
    Cone,
    Strip,
    Triangle,
}

impl Twig {
    pub(super) fn at(lod: usize, cedar: bool) -> Self {
        match (lod, cedar) {
            (0, false) => Self::Bud,
            (0, true) => Self::Cone,
            (1, false) => Self::Strip,
            _ => Self::Triangle,
        }
    }

    pub(super) fn emit(self, wood: &mut Mesh, a: Vec3, b: Vec3, r: f32, h: f32) {
        let v = b - a;
        if v.dot(v) < 1e-9 {
            return;
        }
        let length = v.length();
        let f = v / length;
        let side = radial(f, 0.);
        let down = side.cross(f);
        let i = wood.vertices.len() as u32;
        // Parameterize along the wood, including horizontal stems.
        let origin = 0.17 * a.x() + 0.38 * a.z();
        let offset = 0.72 - a.y() * 0.53;
        let mut point = |p: Vec3, n: Vec3, tangent: Vec3, u: f32, t: f32| {
            wood.vertices.push(Vertex {
                position: p,
                normal: n,
                uv: [origin + u, offset - t * 1.83],
                tangent: tangent_frame(n, tangent, -1.),
                wind: [(p.y() / h).clamp(0., 1.).powi(2), 0.],
            });
        };
        let radius = match self {
            Self::Bud | Self::Strip => (r * 0.52).min(0.0011),
            Self::Cone | Self::Triangle => 0.,
        };
        let end = b + f * (0.25 * radius);
        if matches!(self, Self::Strip | Self::Triangle) {
            point(a - side * r, down, side, 0., 0.);
            point(a + side * r, down, side, r * 4., 0.);
            point(end - side * radius, down, side, (r - radius) * 2., length);
            wood.indices.extend([i, i + 1, i + 2]);
            if radius > 0. {
                point(end + side * radius, down, side, (r + radius) * 2., length);
                wood.indices.extend([i + 2, i + 1, i + 3]);
            }
            return;
        }
        // Embed the base and close the tip just beyond the petiole axis.
        let sides = if r >= 0.006 {
            6
        } else if r >= 0.0028 {
            4
        } else {
            3
        };
        let base = a - f * (r * 0.74);
        let extent = r * TAU / 0.62;
        let slope = if radius > 0. {
            (r - radius) / (end - base).length()
        } else {
            (r / length).min(1.)
        };
        let mut prev = i;
        for k in 0..=sides {
            let t = k as f32 / sides as f32;
            let ray = radial(f, t * TAU);
            let n = facing(ray + f * slope, ray);
            let across = f.cross(ray);
            point(base + ray * r, n, across, t * extent, 0.);
            let j = i + 2 * k;
            if radius > 0. {
                point(end + ray * radius, n, across, t * extent, length);
                if k > 0 {
                    wood.indices.extend([j - 2, j, j - 1, j - 1, j, j + 1]);
                }
                if k >= 2 && k < sides {
                    wood.indices.extend([i + 1, j - 1, j + 1]);
                }
            } else if k > 0 {
                let mid = radial(f, (t - 0.5 / sides as f32) * TAU);
                point(
                    b,
                    facing(mid + f * slope, mid),
                    f.cross(mid),
                    (t - 0.5 / sides as f32) * extent,
                    length,
                );
                wood.indices.extend([prev, j - 1, j]);
                prev = j - 1;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn petiole_sits_inside_a_closed_bud_and_straddles_the_strip() {
        for (r, sides) in [(0.001, 3), (0.005, 4), (0.008, 6)] {
            let tip = Vec3::new(0.012, 0.052, 0.095);
            let f = tip.normalize_or_zero();
            let mut wood = Mesh::default();
            Twig::at(0, false).emit(&mut wood, Vec3::ZERO, tip, r, 1.);
            sashiko_vegetation::model::validate(&wood).unwrap();
            assert_eq!(wood.indices.len() / 3, 3 * sides - 2);
            let mut caps = 0;
            for tri in wood.indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| wood.vertices[i as usize].position - tip);
                let n = (b - a).cross(c - a);
                assert!(n.dot(a) > 0., "bud axis must be inside the shoot");
                if a.dot(f) > 0. && b.dot(f) > 0. && c.dot(f) > 0. {
                    assert!(n.dot(f) > 0.);
                    caps += 1;
                }
            }
            assert_eq!(caps, sides - 2);

            let mut ribbon = Mesh::default();
            Twig::at(1, false).emit(&mut ribbon, Vec3::ZERO, tip, r, 1.);
            sashiko_vegetation::model::validate(&ribbon).unwrap();
            let a = ribbon.vertices[2].position - tip;
            let b = ribbon.vertices[3].position - tip;
            assert!(a.dot(b) < 0. && a.dot(f) > 0. && b.dot(f) > 0.);
        }
    }
}
