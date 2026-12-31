//! Persistent trail furniture, small enough to walk over. Sample the same
//! triangles as the boots, including cut banks and wheel grooves. All pieces
//! share one masked material. Fixed spatial batches allow frustum culling.
use super::super::verge;
use super::*;
use sediment::{hash, unit};
use verge::{Chip, Cluster, Kind, across, axis, plane};
mod leaves;
use leaves::Leaf;
mod pieces;
#[cfg(test)]
mod tests;

const ROOTS: usize = 384;

fn uv(tile: u32, u: f32, v: f32) -> [f32; 2] {
    [
        (tile % 8) as f32 + 0.5 + u * 0.36,
        (tile / 8) as f32 + 0.5 + v * 0.36,
    ]
    .map(|v| v * 0.125)
}

struct Scatter<'a> {
    land: &'a Ground,
    mesh: &'a mut Buffer,
}

impl Scatter<'_> {
    fn level(&self, p: Vec3) -> Option<f32> {
        self.land.detail.height([p.x(), p.z()])
    }

    // All cut-outs and their tangent normals refer to the same patch of soil.
    // The UV axes are across and along each piece, including its orientation
    // on a sloping bank.
    fn add(&mut self, p: Vec3, lift: f32, n: Vec3, across: Vec3, uv: [f32; 2]) -> Result<()> {
        let y = self.level(p).unwrap_or(p.y());
        let n = n.normalize_or_zero();
        let tangent = (across - n * n.dot(across)).normalize_or_zero();
        self.mesh.vertices.push(PbrVertex::new(
            [p.x(), y + lift, p.z()],
            n.to_array(),
            [tangent.x(), tangent.y(), tangent.z(), 1.],
            uv,
        )?);
        Ok(())
    }

    fn cluster(&mut self, cluster: &Cluster) -> Result<()> {
        let mut leaves = Vec::new();
        cluster.scatter(self.land, |at, up, seed, kind| match kind {
            Kind::Leaf => {
                leaves.push(Leaf::new(at, up, seed));
                Ok(())
            }
            Kind::Moss { spread } => self.moss(at, up, seed, spread),
            Kind::Pebble(shape) => self.pebble(at, up, seed, shape),
        })?;
        self.leaves(&leaves)
    }

    fn branch(&mut self, cluster: &Cluster) -> Result<()> {
        let seed = cluster.seed;
        self.wood(
            cluster.center,
            TAU * unit(seed ^ 17),
            0.23 + 0.55 * unit(seed ^ 42),
            0.007 + 0.014 * unit(seed ^ 96),
            seed ^ 535,
            false,
        )
    }

    // Windrows do not have a regular pitch. Leave some thin areas of just
    // fragments, some fresh leaves and a few small heaps over the old layer.
    fn pocket(&mut self, p: verge::Pocket) -> Result<()> {
        let along = Vec3::Y.cross(p.right);
        let mut leaves = Vec::new();
        let count = if p.moss {
            2 + p.seed % 4
        } else {
            6 + (unit(p.seed ^ 326).powi(2) * 31.) as u32
        };
        for i in 0..count {
            let s = hash(p.seed.wrapping_add(441 + i));
            let local = hash(p.seed ^ (i % 3 + 379));
            let u = (unit(local ^ 72) - 0.5) * 0.37 + (unit(s ^ 64) - 0.5) * 0.28;
            let v = (unit(local ^ 34) - 0.5) * 0.45 + (unit(s ^ 48) - 0.5) * 0.29;
            let at = p.at + p.right * (u * p.size[0]) + along * (v * p.size[1]);
            if verge::dry(self.land, at).is_none_or(|c| c > 0.29) {
                continue;
            }
            let Some((at, up)) = verge::contact(self.land, at) else {
                continue;
            };
            if p.moss {
                self.moss(at, up, s, verge::spread(s))?;
            } else if up.y() > 0.69 {
                leaves.push(Leaf::new(at, up, s));
            }
        }
        self.leaves(&leaves)
    }

    // Taper a living root back into the bank, or leave a broken fork
    // lying on it. The child starts on the parent, not on a parallel line.
    fn wood(
        &mut self,
        start: Vec3,
        angle: f32,
        length: f32,
        radius: f32,
        seed: u32,
        root: bool,
    ) -> Result<()> {
        let dir = axis(angle);
        let side = across(dir);
        let tile = 48 + (seed & 15);
        let mut fork = start;
        let segments = if root { 7 } else { 4 };
        let mut previous = None;
        let bend = length * (unit(seed ^ 98) - 0.5) * 0.31;
        for i in 0..=segments {
            let t = i as f32 / segments as f32;
            let offset =
                bend * (t * 4.9).sin() + length * 0.046 * t * (unit(seed ^ (17 + i)) - 0.5);
            let p = start + dir * (length * t) + side * offset;
            if verge::dry(self.land, p).is_none_or(|c| c > 0.56) {
                break;
            }
            let Some(y) = self.level(p) else { break };
            if i == 2 {
                fork = p
            }
            let r = radius * (1. - 0.83 * t) * (0.84 + 0.32 * unit(seed ^ (36 + i)));
            let k = self.mesh.vertices.len() as u32;
            for u in [-1_f32, 0., 1.] {
                let lift = if u == 0. { r * 1.37 } else { -0.003 };
                self.add(
                    p + Vec3::Y * y + side * (r * u),
                    lift,
                    Vec3::Y + side * (1.85 * u),
                    side,
                    uv(tile, u, t * 2. - 1.),
                )?;
            }
            if let Some(a) = previous {
                self.mesh.indices.extend([
                    a,
                    a + 1,
                    k,
                    a + 1,
                    k + 1,
                    k,
                    a + 1,
                    a + 2,
                    k + 1,
                    a + 2,
                    k + 2,
                    k + 1,
                ]);
            }
            previous = Some(k);
        }
        if fork != start && (root || radius > 0.009) {
            self.wood(
                fork,
                angle + if seed & 1 == 0 { 0.52 } else { -0.69 },
                length * 0.48,
                (radius * 0.39).min(0.009),
                seed ^ 235,
                false,
            )?;
        }
        Ok(())
    }
}

// Keep a whole cluster in the same mesh. The bounds computed from the
// vertices include overhangs even when a group straddles a map boundary.
#[derive(Default)]
struct Pages(std::collections::BTreeMap<[i32; 2], Buffer>);

impl Pages {
    fn at<'a>(&'a mut self, land: &'a Ground, at: Vec3) -> Scatter<'a> {
        let cell = [at.x(), at.z()].map(|x| (x / 16.).floor() as i32);
        Scatter {
            land,
            mesh: self.0.entry(cell).or_default(),
        }
    }

    fn roots(&mut self, land: &Ground, wood: &mut Scatter) -> Result<()> {
        let mut trees = Vec::new();
        for tree in &land.scene.plants {
            if tree.trunk <= 0. || !land.scene.woodland.contains_key(&tree.asset) {
                continue;
            }
            let trunk = plane(tree.xz);
            let nearest = land
                .scene
                .tracks
                .values()
                .map(|t| t.distance_squared(tree.xz))
                .fold(f32::INFINITY, f32::min);
            if nearest < 100. {
                trees.push((nearest, trunk, (tree.trunk * tree.scale).clamp(0.07, 0.44)));
            }
        }
        trees.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (_, base, radius) in trees.into_iter().take(ROOTS) {
            let seed = hash(hash(base.x().to_bits()) ^ base.z().to_bits());
            let phase = TAU * unit(seed ^ 375);
            for i in 0..5 {
                let s = hash(seed ^ i);
                let angle = phase + TAU * (i as f32 + 0.47 * unit(s ^ 21)) / 5.;
                let length = (4. + 5.7 * unit(s ^ 65)) * radius;
                wood.wood(base, angle, length, 0.47 * radius, s, true)?;
            }
            self.at(land, base)
                .cluster(&Cluster::roots(base + axis(phase) * (radius * 2.1), seed))?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(in crate::landscape::render) struct Trail {
    pub pages: Vec<MeshData>,
    pub wood: Option<MeshData>,
}

impl Trail {
    pub(in crate::landscape::render) fn len(&self) -> usize {
        self.pages.len() + usize::from(self.wood.is_some())
    }
}

pub(in crate::landscape::render) fn trail_debris(ground: &Ground) -> Result<Trail> {
    let mut pages = Pages::default();
    // Long roots and branches remain at full detail.
    let mut buffer = Buffer::default();
    let mut wood = Scatter {
        land: ground,
        mesh: &mut buffer,
    };
    verge::clusters(ground, |cluster| {
        if cluster.branch {
            wood.branch(&cluster)?;
        }
        pages.at(ground, cluster.center).cluster(&cluster)
    })?;
    pages.roots(ground, &mut wood)?;
    verge::stations(ground, |lane, at, dir, seed| {
        if let Some(pocket) = verge::pocket(ground, lane, at, dir, seed) {
            pages.at(ground, pocket.at).pocket(pocket)?;
        }
        Ok(())
    })?;
    let pages = pages
        .0
        .into_values()
        .filter(|mesh| !mesh.indices.is_empty())
        .map(Buffer::caster)
        .collect::<Result<Vec<_>>>()?;
    let wood = (!buffer.indices.is_empty())
        .then(|| buffer.caster())
        .transpose()?;
    Ok(Trail { pages, wood })
}

// Small debris is a stable set of objects in the landscape prefix. Use
// the actual mesh bounds (including overhangs) for visibility. The ground
// relief remains visible beyond the last individual leaves and loose stones.
pub(in crate::landscape::render) struct TrailPage {
    slot: usize,
    center: Vec3,
    radius: f32,
}

impl TrailPage {
    pub(in crate::landscape::render) fn new(slot: usize, bounds: Bounds) -> Self {
        let lo = Vec3::from(bounds.min());
        let hi = Vec3::from(bounds.max());
        Self {
            slot,
            center: (lo + hi) * 0.5,
            radius: (hi - lo).length() * 0.5,
        }
    }

    fn coverage(&self, camera: &Camera) -> u8 {
        let Some(depth) = camera.depth(self.center, self.radius) else {
            return 0;
        };
        // A 65 mm fragment fades between two pixels and one. Even at
        // low resolutions keep the first ten metres at full detail.
        let end = (0.065 * camera.focal).max(20.);
        (255. * (2. - 2. * depth / end)).round() as u8
    }

    pub(in crate::landscape::render) fn select(
        &self,
        camera: &Camera,
        local: bool,
        objects: &mut [RenderObject],
    ) {
        let draw = &mut objects[self.slot];
        let coverage = self.coverage(camera);
        draw.camera_visible = coverage > 0;
        draw.transform = draw.transform.with_lod_coverage(coverage, false);
        // Off-screen branches must still shadow sunlit receivers. Use the
        // same padded sweep as the outcrops, independently of camera LOD.
        draw.casts_shadow = local || camera.casts(self.center, self.radius);
    }
}
