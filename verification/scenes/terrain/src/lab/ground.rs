//! One prepared bed for walking, placement, rendering and rain contacts.
use super::{Result, reflecting_pools};
use sashiko::{
    environment::water::TerrainWater,
    math::{Pose3, Vec3},
    physics::{Bodies, CapsuleMotor, PhysicsWorld, PreparedStaticMesh},
    terrain::{TerrainChangeSet, TerrainDetail, TerrainQuery, WaterSheet},
};
use sashiko_world_cook::terrain::TerrainCook;

/// Limit both the active bed and one incoming generation at an edit boundary.
pub const FACE_BUDGET: usize = 1_600_000;
pub const POOLS: usize = 2;

pub struct Ground {
    pub detail: TerrainDetail,
    pub river: WaterSheet,
    pub sheets: [WaterSheet; POOLS],
    pools: [Option<usize>; POOLS],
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
        let pools = reflecting_pools(cook);
        let map = cook.hydrology().ok_or("missing pool lattice")?;
        let mut sheets = std::array::from_fn(|_| WaterSheet::default());
        for (sheet, cell) in sheets.iter_mut().zip(pools) {
            if let Some(i) = cell {
                *sheet = detail.basin(map, i)?;
            }
        }
        Ok(Self {
            river: detail.river(),
            detail,
            pools,
            sheets,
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
            .river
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
    pub fn levels(&self, water: &TerrainWater) -> [Option<f32>; POOLS] {
        self.pools.map(|index| {
            index.and_then(|j| {
                let depth = water.levels()[j].pool_mm;
                (depth > 0.6).then(|| water.map().cells()[j].elevation + depth * 0.001)
            })
        })
    }
    /// Exposed surface in metres, and whether a reflecting pool owns it.
    pub fn contact(&self, p: [f32; 2], levels: [Option<f32>; POOLS]) -> Option<(f32, bool)> {
        let hit = self.detail.hit(p)?;
        let mut height = self
            .river
            .visible_height(hit, 0.)
            .unwrap_or(hit.ground.elevation);
        let mut pool = false;
        for (sheet, level) in self.sheets.iter().zip(levels) {
            if let Some(y) = level.and_then(|l| sheet.visible_height(hit, l))
                && y > height
            {
                height = y;
                pool = true;
            }
        }
        Some((height, pool))
    }
    /// Intersect the falling segment with the exposed bed or water. A
    /// slanting drop may cross multiple faces and a receding shoreline.
    pub fn impact(&self, mut a: Vec3, mut b: Vec3, levels: [Option<f32>; POOLS]) -> Option<Vec3> {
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
