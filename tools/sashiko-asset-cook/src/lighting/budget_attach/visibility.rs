use super::{BakeScene, Drawing};
use glam::{Vec2, Vec3};
use sashiko_lighting::SurfaceSample;

/// The two sides of a budget chart share UVs. Trace each ray from the side
/// of the geometric plane it leaves. The shader selects the visible hemisphere.
#[derive(Clone, Copy)]
struct Site {
    position: Vec3,
    normal: Vec3,
    distance: f32,
}

pub(super) struct Receivers {
    size: [usize; 2],
    sites: Vec<Site>,
}

impl Receivers {
    pub(super) fn new(size: [usize; 2]) -> Self {
        Self {
            size,
            sites: vec![
                Site {
                    position: Vec3::ZERO,
                    normal: Vec3::ZERO,
                    distance: f32::INFINITY
                };
                size[0] * size[1]
            ],
        }
    }

    pub(super) fn add(&mut self, draw: &Drawing) {
        let [w, h] = self.size;
        let extent = Vec2::new(w as f32, h as f32);
        for tri in draw.indices.as_chunks::<3>().0 {
            let uv = tri.map(|i| {
                let b = &draw.coordinates[i as usize * 8..][..8];
                Vec2::new(
                    f32::from_le_bytes(b[..4].try_into().unwrap()),
                    f32::from_le_bytes(b[4..].try_into().unwrap()),
                ) * extent
            });
            let world = tri.map(|i| Vec3::from(draw.vertices[i as usize].position));
            let Some(normal) = (world[1] - world[0])
                .cross(world[2] - world[0])
                .try_normalize()
            else {
                continue;
            };
            let [a, b, c] = uv;
            let area = (b - a).perp_dot(c - a);
            if area == 0. {
                continue;
            }
            // Only centres within a bilinear footprint can contribute. Prefer an
            // interior owner over an edge extension, including for subtexel faces.
            let lo = (a.min(b).min(c) - 1.).floor().max(Vec2::ZERO).as_uvec2();
            let hi = (a.max(b).max(c) + 1.).ceil().min(extent).as_uvec2();
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let site = &mut self.sites[y as usize * w + x as usize];
                    if site.distance == 0. {
                        continue;
                    }
                    let u = (p - a).perp_dot(c - a) / area;
                    let v = (b - a).perp_dot(p - a) / area;
                    let mut bary = Vec3::new(1. - u - v, u, v);
                    let mut distance = 0.;
                    if bary.min_element() < 0. {
                        distance = f32::INFINITY;
                        for i in 0..3 {
                            let j = (i + 1) % 3;
                            let edge = uv[j] - uv[i];
                            let t = ((p - uv[i]).dot(edge) / edge.length_squared()).clamp(0., 1.);
                            let d = p.distance_squared(uv[i] + t * edge);
                            if d < distance {
                                distance = d;
                                bary = Vec3::ZERO;
                                bary[i] = 1. - t;
                                bary[j] = t;
                            }
                        }
                    }
                    if distance < site.distance && distance <= 2. {
                        *site = Site {
                            position: world[0]
                                + bary.y * (world[1] - world[0])
                                + bary.z * (world[2] - world[0]),
                            normal,
                            distance,
                        };
                    }
                }
            }
        }
    }

    pub(super) fn trace(self, scene: &BakeScene) -> Vec<u32> {
        let mut masks = vec![0; self.sites.len()];
        let workers = std::thread::available_parallelism().map_or(1, usize::from);
        let chunk = masks.len().div_ceil(workers);
        std::thread::scope(|scope| {
            for (out, sites) in masks.chunks_mut(chunk).zip(self.sites.chunks(chunk)) {
                scope.spawn(move || {
                    for (mask, s) in out.iter_mut().zip(sites) {
                        if s.distance.is_finite() {
                            let mut job = SurfaceSample {
                                position: s.position.into(),
                                normal: s.normal.into(),
                            };
                            *mask = scene.surface_sky_mask(job);
                            job.normal = (-s.normal).into();
                            *mask |= scene.surface_sky_mask(job);
                        }
                    }
                });
            }
        });
        masks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_asset::MeshVertex;
    use sashiko_lighting::{BakeMaterial, Triangle};

    #[test]
    fn a_thin_roof_occludes_the_receiver_and_preserves_the_open_underside() {
        let roof = [
            [-20., 1., -20.],
            [20., 1., -20.],
            [20., 1., 20.],
            [-20., 1., 20.],
        ];
        let triangles = [[0, 1, 2], [0, 2, 3]].map(|tri| Triangle {
            positions: tri.map(|i| roof[i]),
            uv: [[0.; 2]; 3],
            uv1: [[0.; 2]; 3],
            material: 0,
        });
        let scene =
            BakeScene::new(triangles.to_vec(), vec![BakeMaterial::default()], vec![]).unwrap();
        let mut draw = Drawing::default();
        for (position, uv) in [
            ([0., 0., 0.], [0.25, 0.25]),
            ([0., 0., 1.], [0.25, 0.75]),
            ([1., 0., 0.], [0.75, 0.25]),
        ] {
            draw.corner(
                MeshVertex {
                    position,
                    ..Default::default()
                },
                uv,
            )
            .unwrap();
        }
        let mut receivers = Receivers::new([8, 8]);
        receivers.add(&draw);
        let masks = receivers.trace(&scene);
        // Dominant +Y and -Y directions occupy bits 8..12 and 12..16.
        for i in [2 * 8 + 2, 8 + 2] {
            assert_eq!(masks[i] & 0xff00, 0xf000);
        }
        assert_eq!(masks[63], 0);
    }
}
