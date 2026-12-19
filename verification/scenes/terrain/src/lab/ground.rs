//! One prepared bed for walking, placement, rendering and rain contacts.
use super::Result;
use sashiko::{
    environment::water::Pond,
    math::{Pose3, Vec3},
    physics::{Bodies, CapsuleMotor, PhysicsWorld, PreparedStaticMesh},
    terrain::{PoolNetwork, TerrainChangeSet, TerrainDetail, TerrainQuery},
};
use sashiko_world_cook::terrain::TerrainCook;
use std::sync::Arc;

/// Limit both the active bed and one incoming generation at an edit boundary.
pub const FACE_BUDGET: usize = 1_600_000;

pub struct Ground {
    #[cfg(all(windows, feature = "native"))]
    pub habitat: Habitat,
    pub detail: TerrainDetail,
    pub pools: Arc<PoolNetwork>,
    parts: Vec<PreparedStaticMesh>,
    world: PhysicsWorld,
    motor: CapsuleMotor,
}

impl Ground {
    pub fn new(cook: &TerrainCook) -> Result<Self> {
        Self::build(cook, cook.detail(FACE_BUDGET)?, None)
    }
    pub fn rebuild(&self, cook: &TerrainCook) -> Result<(Self, TerrainChangeSet)> {
        let detail = cook.detail(FACE_BUDGET)?;
        let changes = detail.changes_from(&self.detail);
        let ground = Self::build(cook, detail, Some((self, &changes)))?;
        Ok((ground, changes))
    }
    fn build(
        cook: &TerrainCook,
        detail: TerrainDetail,
        previous: Option<(&Self, &TerrainChangeSet)>,
    ) -> Result<Self> {
        let grid = detail.base().grid();
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let mut parts = Vec::with_capacity(grid.tile_count());
        for (i, id) in grid.tiles().enumerate() {
            let part = match previous {
                Some((old, delta)) if !delta.collision.contains(&id) => old.parts[i].clone(),
                _ => {
                    let tile = detail.tile(id).unwrap();
                    PreparedStaticMesh::new(Pose3::IDENTITY, tile.vertices(), tile.triangles())?
                }
            };
            part.install(&mut world)?;
            parts.push(part);
        }
        world.synchronize();
        let motor = CapsuleMotor::new(0.26, 1.74, 0.28, 0.91, 0.23)?;
        let pools = Arc::new(detail.drainage(cook.hydrology().ok_or("missing drainage")?.clone())?);
        Ok(Self {
            #[cfg(all(windows, feature = "native"))]
            habitat: Habitat::new(&detail, cook),
            detail,
            pools,
            parts,
            world,
            motor,
        })
    }
    pub fn ray(&self, eye: Vec3, delta: Vec3) -> Option<Vec3> {
        self.world.ray(eye, delta, Bodies::Fixed).map(|h| h.point)
    }
    /// Preserve the authored biome distribution. Place props and test river
    /// depth on the same detailed faces seen by the capsule.
    pub fn query(&self, p: [f32; 2]) -> Option<TerrainQuery> {
        let mut q = self.detail.base().query(p)?;
        let hit = self.detail.hit(p)?;
        q.elevation = hit.ground.elevation;
        q.river_depth = self
            .pools
            .river()
            .visible_height(hit, 0.)
            .map_or(0., |y| y - q.elevation);
        Some(q)
    }
    pub fn feet(&self, [x, z]: [f32; 2]) -> Result<Vec3> {
        Ok(self
            .ray(Vec3::new(x, 256., z), -Vec3::Y * 512.)
            .ok_or("no ground at walk start")?
            + Vec3::Y * 0.02)
    }
    pub fn walk(&self, feet: Vec3, step: Vec3) -> Vec3 {
        feet + self
            .motor
            .resolve(&self.world, feet, step - Vec3::Y * 0.055, Bodies::Fixed)
            .translation
    }
    /// Topmost exposed contact and vertical depth above the identical bed.
    /// The channel keeps its authored free surface through every storm.
    pub fn contact(&self, p: [f32; 2], ponds: &[Pond]) -> Option<(f32, f32)> {
        let hit = self.detail.hit(p)?;
        let bed = hit.ground.elevation;
        let y = self
            .pools
            .river()
            .visible_height(hit, 0.)
            .or_else(|| {
                let pond = ponds.get(self.pools.at(hit)? as usize)?;
                (pond.level_m > bed).then_some(pond.level_m)
            })
            .unwrap_or(bed);
        Some((y, y - bed))
    }
    /// Intersect the falling segment with the exposed bed or water. A
    /// slanting drop may cross multiple faces and a receding shoreline.
    pub fn impact(&self, mut a: Vec3, mut b: Vec3, levels: &[Pond]) -> Option<Vec3> {
        let cell = self.pools.map().index([b.x(), b.z()])?;
        if b.y() > self.pools.ceiling()[cell] + 0.0001 {
            return None;
        }
        let distance = |p: Vec3| self.contact([p.x(), p.z()], levels).map(|(y, _)| p.y() - y);
        let mut end = distance(b)?;
        if end > 0. {
            return None;
        }
        let mut start = distance(a)?;
        if start < 0. {
            return None;
        }
        for step in 0..14 {
            let t = if step < 3 {
                start / (start - end).max(1e-7)
            } else {
                0.5
            };
            let p = a + (b - a) * t;
            let d = distance(p)?;
            if d.abs() < 0.00005 {
                return Some(p);
            }
            if d > 0. {
                a = p;
                start = d;
            } else {
                b = p;
                end = d;
            }
        }
        Some(b)
    }
}

#[cfg(all(windows, feature = "native"))]
pub struct Habitat {
    pub bank: Vec<f32>,
    pub sites: Vec<sashiko::terrain::GroundCover>,
    pub phase: Vec<f32>,
}
#[cfg(all(windows, feature = "native"))]
impl Habitat {
    pub fn new(detail: &TerrainDetail, cook: &TerrainCook) -> Self {
        let surface = detail.base();
        let drainage = cook.hydrology().expect("lab requires drainage");
        let grid = surface.grid();
        let [w, _] = grid.dimensions();
        let bank = banks(detail);
        let sites = bank
            .iter()
            .enumerate()
            .map(|(i, &b)| sashiko::terrain::GroundCover::at(surface, drainage, [i % w, i / w], b))
            .collect();
        let phase = (0..bank.len())
            .map(|i| {
                let [x, z] = grid.world([i % w, i / w]);
                (x * 0.85 + z * 1.25).sin() * 0.57 + (z * 0.31 - x * 1.28).cos() * 0.43
            })
            .collect();
        Self { bank, sites, phase }
    }
}
#[cfg(all(windows, feature = "native"))]
// Influence falls away with both distance and height above the channel.
// Bake across tile boundaries so moving a river clears its old banks.
fn banks(surface: &TerrainDetail) -> Vec<f32> {
    let bed = surface.base();
    let g = bed.grid();
    let [w, h] = g.dimensions();
    let mut bank = vec![0f32; w * h];
    for j in 0..h {
        for i in 0..w {
            let q = bed.vertex([i, j]);
            if q.river_depth <= 0. {
                continue;
            }
            let level = q.elevation + q.river_depth;
            for z in j.saturating_sub(5)..=(j + 5).min(h - 1) {
                for x in i.saturating_sub(5)..=(i + 5).min(w - 1) {
                    let d = (x.abs_diff(i) as f32).hypot(z.abs_diff(j) as f32) * g.spacing();
                    let y = (bed.vertex([x, z]).elevation - level).max(0.);
                    let factor = (1. - d / 2.6).max(0.) * (1. - y / 1.2).max(0.);
                    bank[z * w + x] = bank[z * w + x].max(factor);
                }
            }
        }
    }
    bank
}
