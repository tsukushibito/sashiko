//! Two scales of clumping. Each tuft uses the same organ rules as an individual
//! plant. One instance covers a small patch even in the highest detail level.
use super::{
    Error, HerbAsset, HerbDesign, HerbKind, HerbSkeleton, Vec3,
    mesh::{self, finish, top},
};
use crate::{Mesh, mix, unit};
use std::sync::Arc;

const TUFTS: usize = 7;
const GROUPS: usize = 6;
pub(super) const GRASSES: usize = GROUPS * TUFTS;
pub(super) const LIMITS: [usize; 4] = [
    TUFTS * GROUPS * HerbKind::Grass.budgets()[0],
    TUFTS * GROUPS * 4,
    GROUPS * 4,
    0,
];

pub(super) fn build(plant: &HerbSkeleton) -> Result<HerbAsset, Error> {
    let clump = mesh::single(plant)?;
    if clump.kind != HerbKind::Grass {
        return cluster(&plant.design, &clump);
    }
    // The first atlas cell holds a tuft, the second a whole group.
    let tuft = clump.projection(false);
    let cards = mesh::cross(HerbKind::Grass, tuft.height, tuft.half, Some(false));
    let d = &plant.design;
    let mut group = Mesh::default();
    let mut middle = Mesh::default();
    for i in 0..TUFTS {
        let pose = Offset::tuft(d, i);
        pose.append(&clump.lods[0], &mut group);
        pose.append(&cards, &mut middle);
    }
    let mut projection = clump.projection(false);
    projection.half = group
        .vertices
        .iter()
        .map(|v| v.position.z().abs())
        .fold(0., f32::max);
    projection.height = top(&group);
    projection.mesh = Arc::new(group);
    let far = mesh::cross(
        HerbKind::Grass,
        projection.height,
        projection.half,
        Some(true),
    );
    let mut levels = [Mesh::default(), Mesh::default(), Mesh::default()];
    for i in 0..GROUPS {
        let pose = Offset::group(d, i);
        for (src, dst) in [&*projection.mesh, &middle, &far]
            .into_iter()
            .zip(&mut levels)
        {
            pose.append(src, dst);
        }
    }
    finish(d.herb, levels, None, Some([tuft, projection]))
}

// Understory groups keep the main rosette and add smaller satellite plants.
// Flowers use these for authoring only. Trails still place individual plants.
fn cluster(d: &HerbDesign, clump: &HerbAsset) -> Result<HerbAsset, Error> {
    let mut levels = std::array::from_fn(|_| Mesh::default());
    let mut shadow = clump.shadow.as_ref().map(|_| Mesh::default());
    for i in 0..d.herb.clumps() {
        let pose = Offset::group(d, i);
        for (src, dst) in clump.lods.iter().zip(&mut levels) {
            pose.append(src, dst);
        }
        if let (Some(src), Some(dst)) = (&clump.shadow, &mut shadow) {
            pose.append(src, dst);
        }
    }
    finish(
        d.herb,
        levels,
        shadow,
        Some([clump.projection(false), clump.projection(true)]),
    )
}
struct Offset {
    translation: Vec3,
    scale: f32,
    rotation: (f32, f32),
}
pub(super) fn axis(d: &HerbDesign, index: usize, curve: [Vec3; 3]) -> [Vec3; 3] {
    if !d.patch {
        return curve;
    }
    if d.herb == HerbKind::Grass {
        let a = Offset::tuft(d, index % TUFTS);
        let b = Offset::group(d, index / TUFTS);
        curve.map(|p| b.point(a.point(p)))
    } else {
        let g = Offset::group(d, index);
        curve.map(|p| g.point(p))
    }
}
impl Offset {
    fn tuft(d: &HerbDesign, i: usize) -> Self {
        Self::new(d.seed, i, TUFTS, d.spread * 1.52)
    }
    fn group(d: &HerbDesign, i: usize) -> Self {
        let (count, radius) = match d.herb {
            HerbKind::Grass => (GROUPS, d.spread * 4.),
            HerbKind::Sasa => (d.herb.clumps(), d.spread * 2.58),
            _ => (d.herb.clumps(), d.spread * 1.15),
        };
        let mut pose = Self::new(!d.seed, i, count, radius);
        if d.herb != HerbKind::Grass {
            pose.scale = if i == 0 { 1. } else { pose.scale * 0.8 };
        }
        pose
    }
    fn point(&self, p: Vec3) -> Vec3 {
        self.rotate(p) * self.scale + self.translation
    }
    fn rotate(&self, v: Vec3) -> Vec3 {
        let (s, c) = self.rotation;
        Vec3::new(c * v.x() - s * v.z(), v.y(), s * v.x() + c * v.z())
    }
    fn new(seed: u64, index: usize, count: usize, radius: f32) -> Self {
        let rand = |stream| unit(mix(index as u64) ^ seed, stream);
        let angle = index as f32 * 2.399_963_1 + (rand(1) - 0.5) * 0.92;
        let r = (index as f32 / (count - 1) as f32).sqrt() * radius * (0.86 + rand(2) * 0.32);
        Self {
            translation: Vec3::new(angle.cos(), 0., angle.sin()) * r,
            scale: 0.73 + rand(3) * 0.4,
            rotation: (rand(4) * std::f32::consts::TAU).sin_cos(),
        }
    }
    fn append(&self, src: &Mesh, dst: &mut Mesh) {
        let base = dst.vertices.len() as u32;
        dst.vertices
            .extend(src.vertices.iter().copied().map(|mut v| {
                v.position = self.point(v.position);
                v.normal = self.rotate(v.normal);
                let [x, y, z, w] = v.tangent;
                let [x, y, z] = self.rotate(Vec3::new(x, y, z)).to_array();
                v.tangent = [x, y, z, w];
                v
            }));
        dst.indices.extend(src.indices.iter().map(|i| base + i));
    }
}
