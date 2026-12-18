use crate::{BakeError, BakeScene, Triangle, Vec3, cross, dot, sub};

/// Preorder BVH. A missed box skips directly to its escape index, on CPU or GPU.
pub(crate) struct Node {
    pub lo: Vec3,
    pub hi: Vec3,
    pub start: u32,
    pub count: u32,
    pub escape: u32,
}
pub(crate) struct Bvh(pub Vec<Node>);
impl Bvh {
    pub fn new(tris: &mut [Triangle]) -> Result<Self, BakeError> {
        if tris.len() > u32::MAX as usize / 2 {
            return Err(BakeError("bake BVH exceeds 32-bit addressing"));
        }
        let mut tree = Self(Vec::new());
        if !tris.is_empty() {
            tree.build(tris, 0);
        }
        Ok(tree)
    }
    fn build(&mut self, tris: &mut [Triangle], start: u32) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in tris.iter().flat_map(|t| t.positions.iter()) {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let id = self.0.len();
        self.0.push(Node {
            lo,
            hi,
            start,
            count: tris.len() as u32,
            escape: 0,
        });
        if tris.len() > 8 {
            let extent = sub(hi, lo);
            let axis = (0..3)
                .max_by(|&a, &b| extent[a].total_cmp(&extent[b]))
                .unwrap();
            let mid = tris.len() / 2;
            let center = |t: &Triangle| t.positions.iter().map(|p| f64::from(p[axis])).sum::<f64>();
            tris.select_nth_unstable_by(mid, |a, b| center(a).total_cmp(&center(b)));
            let (left, right) = tris.split_at_mut(mid);
            self.0[id].count = 0;
            self.build(left, start);
            self.build(right, start + mid as u32);
        }
        self.0[id].escape = self.0.len() as u32;
    }
}
impl Node {
    fn intersects(&self, o: Vec3, d: Vec3, mut far: f32) -> bool {
        let mut near = 0f32;
        for i in 0..3 {
            if d[i] == 0. {
                if o[i] < self.lo[i] || o[i] > self.hi[i] {
                    return false;
                }
            } else {
                let a = (self.lo[i] - o[i]) / d[i];
                let b = (self.hi[i] - o[i]) / d[i];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
                if near > far {
                    return false;
                }
            }
        }
        true
    }
}
pub(crate) struct Hit {
    pub distance: f32,
    pub backface: bool,
    pub normal: Vec3,
    pub material: usize,
}

struct Intersection<'a> {
    triangle: &'a Triangle,
    distance: f32,
    det: f32,
    u: f32,
    v: f32,
}

impl Intersection<'_> {
    fn uv(&self) -> [[f32; 2]; 2] {
        let (u, v) = (self.u, self.v);
        [self.triangle.uv, self.triangle.uv1].map(|coords| {
            std::array::from_fn(|i| {
                coords[0][i] * (1. - u - v) + coords[1][i] * u + coords[2][i] * v
            })
        })
    }

    fn geometry(&self) -> Hit {
        let n = self.triangle.normal();
        let scale = self.det.signum() / dot(n, n).sqrt();
        Hit {
            distance: self.distance,
            backface: self.det < 0.,
            normal: n.map(|x| x * scale),
            material: self.triangle.material,
        }
    }
}

impl BakeScene {
    /// Move a texel sample out from under a nearly coincident, co-oriented sheet.
    /// The first facing surface remains an occluder, including a thin closed shell.
    pub fn exposed_receiver(&self, position: Vec3, normal: Vec3, reach: f32) -> Vec3 {
        let origin = crate::transport::offset(position, normal);
        if let Some(hit) = self.trace(origin, normal, reach)
            && hit.backface
            && dot(hit.normal, normal) < -0.95
        {
            let surface = std::array::from_fn(|i| origin[i] + normal[i] * hit.distance);
            return crate::transport::offset(surface, normal);
        }
        origin
    }

    pub(crate) fn occluded(&self, o: Vec3, d: Vec3, limit: f32) -> bool {
        self.intersect::<true>(o, d, limit).is_some()
    }

    pub(crate) fn trace(&self, o: Vec3, d: Vec3, limit: f32) -> Option<Hit> {
        Some(self.intersect::<false>(o, d, limit)?.geometry())
    }

    pub(crate) fn trace_surface(
        &self,
        o: Vec3,
        d: Vec3,
    ) -> Option<(Hit, sashiko_material::Response)> {
        let hit = self.intersect::<false>(o, d, f32::INFINITY)?;
        let surface = self.project_surface(hit.triangle.material, hit.uv())?;
        Some((hit.geometry(), surface))
    }

    fn intersect<const ANY: bool>(
        &self,
        o: Vec3,
        d: Vec3,
        mut limit: f32,
    ) -> Option<Intersection<'_>> {
        let mut hit = None;
        let mut index = 0;
        while let Some(node) = self.bvh.0.get(index) {
            if !node.intersects(o, d, limit) {
                index = node.escape as usize;
                continue;
            }
            index += 1;
            for t in &self.triangles[node.start as usize..(node.start + node.count) as usize] {
                let [a, b, c] = t.positions;
                let e = sub(b, a);
                let f = sub(c, a);
                let h = cross(d, f);
                let det = dot(e, h);
                if det == 0. {
                    continue;
                }
                let delta = sub(o, a);
                let u = dot(delta, h) / det;
                let q = cross(delta, e);
                let v = dot(d, q) / det;
                let dist = dot(f, q) / det;
                if !(u >= 0. && v >= 0. && u + v <= 1. && dist > 0. && dist < limit) {
                    continue;
                }
                let candidate = Intersection {
                    triangle: t,
                    distance: dist,
                    det,
                    u,
                    v,
                };
                if !self.materials[t.material].covered(|| candidate.uv(), &self.textures) {
                    continue;
                }
                if ANY {
                    return Some(candidate);
                }
                hit = Some(candidate);
                limit = dist;
            }
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Material, Triangle};

    #[test]
    fn visibility_and_nearest_surface_agree_through_a_transformed_mask() {
        use sashiko_material::{AlphaMode, Channel, MaterialGraph, texture};
        let mut mask = texture("alpha");
        mask.uv.set = 1;
        mask.uv.scale[0] = -1.;
        mask.uv.offset[0] = 1.;
        let mut g = MaterialGraph::from(sashiko_material::Material::dielectric());
        g.coverage.mode = AlphaMode::Mask;
        g.coverage.opacity = mask.channel(Channel::A);
        let front =
            crate::BakeMaterial::from_template(&g.compile().unwrap(), vec![Some(0)]).unwrap();
        let rear = Material {
            diffuse: [0., 1., 0.],
            ..Default::default()
        };
        let tri = |z, material| Triangle {
            positions: [[-1., -1., z], [1., -1., z], [-1., 1., z]],
            uv: [[0.25, 0.]; 3],
            uv1: [[0., 0.], [1., 0.], [0., 0.]],
            material,
        };
        let scene = BakeScene::from_surfaces(
            vec![tri(2., 1), tri(1., 0)],
            vec![front, rear.into()],
            vec![crate::Texture::new(2, 1, vec![[0.5; 4], [0.; 4]]).unwrap()],
        )
        .unwrap();
        let dir = [0., 0., 1.];
        for (x, covered, expected) in [(-0.5, false, 1), (0.5, true, 0)] {
            let origin = [x, -0.75, 0.];
            assert!(!scene.occluded(origin, dir, 1.));
            assert_eq!(scene.occluded(origin, dir, 1.5), covered);
            assert!(scene.occluded(origin, dir, 3.));
            let (hit, surface) = scene.trace_surface(origin, dir).unwrap();
            assert_eq!(hit.material, expected);
            assert_eq!(
                surface.diffuse,
                if covered { [1.; 3] } else { rear.diffuse }
            );
        }
    }

    #[test]
    fn receiver_moves_only_through_a_close_cooriented_sheet() {
        let position = [0., 0., 0.];
        let up = [0., 1., 0.];
        let sheet = [[-1., 0.005, -1.], [0., 0.005, 1.], [1., 0.005, -1.]];
        let world = |positions| {
            BakeScene::new(
                vec![Triangle {
                    positions,
                    uv: [[0.; 2]; 3],
                    uv1: [[0.; 2]; 3],
                    material: 0,
                }],
                vec![Material::default()],
                vec![],
            )
            .unwrap()
        };
        assert!(world(sheet).exposed_receiver(position, up, 0.01)[1] > 0.005);
        assert!(world(sheet).exposed_receiver(position, up, 0.001)[1] < 0.001);
        let [a, b, c] = sheet;
        assert!(world([a, c, b]).exposed_receiver(position, up, 0.01)[1] < 0.001);
    }
}
