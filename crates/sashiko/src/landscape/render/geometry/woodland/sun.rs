//! Reuse the light-facing crowns and separate boles from the virtual caster
//! pass. This snapshot uses the resting pose, independent of per-view LOD.
use super::*;
use crate::landscape::render::distant::Map;

impl Source {
    pub(in crate::landscape::render) fn cast(&self, map: &mut Map, direction: Vec3) {
        for (key, model) in self.models.iter().enumerate() {
            let tree = &model.tree;
            let stem = facets::stem(&tree.parts[0].levels[2]);
            let crowns = std::array::from_fn::<_, VIEWS, _>(|view| {
                let surface = facets::surface(&tree.canopy, view);
                facets::crown(surface, view, &tree.parts[1].levels[0])
            });
            for site in self.sites.iter().filter(|s| s.key == key) {
                let [s, c] = site.turn;
                let local = Vec3::new(
                    c * direction.x() + s * direction.z(),
                    direction.y(),
                    -s * direction.x() + c * direction.z(),
                );
                let crown = &crowns[Canopy::view(local)];
                for (mesh, foliage) in [(&stem, false), (crown, true)] {
                    for tri in mesh.indices.as_chunks::<3>().0 {
                        let vertices = tri.map(|i| mesh.vertices[i as usize]);
                        let points = vertices.map(|v| {
                            let mut p = site.pose.transform_point(v.position.to_array());
                            p[1] += site.lift;
                            p
                        });
                        map.triangle(points, |x, y, [a, b, c]| {
                            if !foliage {
                                return true;
                            }
                            let texel = |i: usize| {
                                let uv = a * vertices[0].uv[i]
                                    + b * vertices[1].uv[i]
                                    + c * vertices[2].uv[i];
                                ((uv * Canopy::SIDE as f32) as usize).min(Canopy::SIDE - 1)
                            };
                            let alpha =
                                tree.canopy.color[4 * (texel(1) * Canopy::SIDE + texel(0)) + 3];
                            // Stochastic alpha coverage, anchored to this sun ray.
                            let h = (x as u32).wrapping_mul(0x9e3779b9)
                                ^ (y as u32).wrapping_mul(0x85ebca6b);
                            let threshold = (h ^ (h >> 16)) % 255;
                            u32::from(alpha) > threshold
                        });
                    }
                }
            }
        }
    }
}
