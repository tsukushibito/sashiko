//! Prepared landscape for games and live previews. No dependency on a generator or editor.
pub use crate::asset::terrain::TerrainAsset;
pub use crate::asset::terrain::atlas::TerrainAtlas;
mod atlas;
use crate::{
    environment::water::{Pond, TerrainWater},
    math::Vec3,
    terrain::{BedrockMap, PoolNetwork, RockField, TerrainChangeSet, TerrainDetail, TerrainQuery},
};
#[cfg(feature = "physics")]
use crate::{
    math::Pose3,
    physics::{Bodies, CapsuleMotor, PhysicsWorld, PreparedStaticMesh},
};
pub use atlas::AtlasTerrain;
mod climate;
pub use climate::Climate;
mod current;
#[cfg(feature = "physics")]
pub use collision::stream::{CollisionStats, CollisionStream};
pub use current::{StreamContact, StreamSurface};
use std::sync::Arc;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[cfg(all(windows, feature = "terrain-rendering"))]
pub mod render;
#[cfg(all(windows, feature = "terrain-rendering"))]
pub use render::{ShadowQuality, TerrainRenderer, TerrainSettings};

#[cfg(feature = "physics")]
mod collision;
#[cfg(feature = "physics")]
pub struct TerrainPhysics {
    parts: Vec<PreparedStaticMesh>,
    field: Option<Arc<RockField>>,
    outcrops: Vec<collision::SolidPatch>,
    rock_colliders: Vec<crate::physics::ColliderId>,
    columns: collision::columns::Columns,
    highest_rock: f32,
    structures: Option<collision::Structures>,
    world: PhysicsWorld,
    walking: Option<PhysicsWorld>,
    trunks: Option<PreparedStaticMesh>,
    motor: CapsuleMotor,
}
#[cfg(feature = "physics")]
impl TerrainPhysics {
    pub fn world(&self) -> &PhysicsWorld {
        &self.world
    }
    pub fn parts(&self) -> &[PreparedStaticMesh] {
        &self.parts
    }
    fn build(
        detail: &TerrainDetail,
        scene: &crate::terrain::TerrainLayout,
        field: Option<Arc<RockField>>,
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
                    if let Some((old, _)) = previous {
                        old.parts[i].edited(tile.vertices(), tile.triangles())?
                    } else {
                        PreparedStaticMesh::new(Pose3::IDENTITY, tile.vertices(), tile.triangles())?
                    }
                }
            };
            part.install(&mut world)?;
            parts.push(part);
        }
        let outcrops = collision::prepare(field.as_deref(), previous.map(|p| p.0))?;
        let mut rock_colliders = Vec::with_capacity(outcrops.len());
        for p in &outcrops {
            rock_colliders.push(p.install(&mut world)?);
        }
        let structures = collision::Structures::prepare(&scene.blocks, grid, &mut world)?;
        world.synchronize();
        // Picking and walking share both the detailed bed and the solid
        // outcrops. Only the walking and camera world adds tree trunks.
        let (walking, trunks) = if scene.plants.iter().any(|p| p.trunk > 0.) {
            let mut solid = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
            for part in &parts {
                part.install(&mut solid)?;
            }
            for p in &outcrops {
                p.install(&mut solid)?;
            }
            if let Some(s) = &structures {
                s.mesh.install(&mut solid)?;
            }
            let mut vertices = Vec::new();
            let mut triangles = Vec::new();
            for tree in scene.plants.iter().filter(|p| p.trunk > 0.) {
                let [x, z] = tree.xz;
                if let Some(grove) = &scene.grove
                    && grove.asset == tree.asset
                {
                    let y = crate::terrain::TreeGrove::foundation(detail, tree)
                        .ok_or("missing tree support")?;
                    collision::stem(tree, y, &grove.stem, &mut vertices, &mut triangles);
                    continue;
                }
                let y = detail.height(tree.xz).ok_or("missing tree support")?;
                let base = vertices.len() as u32;
                let radius = (tree.trunk * tree.scale).max(0.025);
                for i in 0..12 {
                    let (s, c) = (i as f32 * std::f32::consts::TAU / 12.).sin_cos();
                    for h in [-0.32, 2.5 * tree.scale.max(0.4)] {
                        vertices.push(Vec3::new(x + c * radius, y + h, z + s * radius));
                    }
                    let a = base + i * 2;
                    let b = base + (i + 1) % 12 * 2;
                    triangles.extend([[a, a + 1, b], [b, a + 1, b + 1]]);
                }
            }
            let trunks = PreparedStaticMesh::new(Pose3::IDENTITY, &vertices, &triangles)?;
            trunks.install(&mut solid)?;
            solid.synchronize();
            (Some(solid), Some(trunks))
        } else {
            (None, None)
        };
        let motor = CapsuleMotor::new(0.26, 1.74, 0.28, 0.91, 0.23)?;

        Ok(Self {
            parts,
            columns: collision::columns::Columns::build(grid, field.as_deref()),
            field,
            highest_rock: outcrops
                .iter()
                .map(|part| part.top)
                .fold(f32::NEG_INFINITY, f32::max),
            outcrops,
            rock_colliders,
            structures,
            world,
            walking,
            trunks,
            motor,
        })
    }
}
/// Inputs shared by placement, rendering and ground queries. The authored
/// channel is available before the standing water has finished routing.
#[derive(Clone, Copy)]
pub struct TerrainSurface<'a> {
    pub bedrock: Option<&'a BedrockMap>,
    pub rocks: Option<&'a RockField>,
    pub scene: &'a crate::terrain::TerrainLayout,
    pub detail: &'a TerrainDetail,
    pub habitat: &'a Habitat,
    pub river: &'a crate::terrain::WaterSheet,
    pub drainage: &'a crate::terrain::HydrologyMap,
}
impl TerrainSurface<'_> {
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
}

pub struct TerrainRuntime {
    /// Local river geometry and its time-dependent contact surface.
    pub stream: Arc<StreamSurface>,
    /// Published world. Outside the resident range the overview supplies the bed.
    pub atlas: Option<AtlasTerrain>,
    pub bedrock: Option<BedrockMap>,
    pub rocks: Option<Arc<RockField>>,
    pub scene: crate::terrain::TerrainLayout,
    pub detail: TerrainDetail,
    pub pools: Arc<PoolNetwork>,
    pub habitat: Arc<Habitat>,
    #[cfg(feature = "physics")]
    pub physics: Arc<TerrainPhysics>,
}
impl TerrainRuntime {
    pub fn new(asset: &TerrainAsset) -> Result<Self> {
        Self::build(
            asset.detail.clone(),
            &asset.scene,
            &asset.palette,
            asset.pools.clone().ok_or("missing drainage")?,
            asset.bedrock.clone(),
            asset.rocks.clone(),
            None,
        )
    }
    pub fn water(&self, key: [u8; 32], seconds: u16) -> Result<TerrainWater> {
        Ok(TerrainWater::detailed(self.pools.clone(), key, 0, seconds)?)
    }
    /// Stage the stream for a bed-only edit, before drainage is ready.
    /// The sheet must be the river produced from the edited detail.
    pub fn edited_stream(
        &self,
        detail: &TerrainDetail,
        river: &crate::terrain::WaterSheet,
    ) -> Result<Arc<StreamSurface>> {
        if detail.base().grid() != self.detail.base().grid() {
            return Err("terrain edit changed stream grid".into());
        }
        Ok(Arc::new(StreamSurface::prepare(
            detail,
            river,
            self.scene.stream,
            self.rocks.as_deref(),
        )))
    }
    /// Stage collision on an edited surface before pooling completes.
    /// The scene is unchanged and the delta is relative to this runtime.
    #[cfg(feature = "physics")]
    pub fn edited_physics(
        &self,
        detail: &TerrainDetail,
        delta: &TerrainChangeSet,
    ) -> Result<Arc<TerrainPhysics>> {
        if detail.base().grid() != self.detail.base().grid() {
            return Err("terrain edit changed collision grid".into());
        }
        if delta.collision.is_empty() {
            return Ok(self.physics.clone());
        }
        Ok(Arc::new(TerrainPhysics::build(
            detail,
            &self.scene,
            self.rocks.clone(),
            Some((&self.physics, delta)),
        )?))
    }
    /// Compare with the installed revision, also when an undo bypasses
    /// regeneration. Ownership is independent of the changed bed tiles.
    pub fn changes_to(
        &self,
        detail: &TerrainDetail,
        bedrock: Option<&BedrockMap>,
        rocks: Option<&RockField>,
    ) -> TerrainChangeSet {
        let mut delta = detail.changes_from(&self.detail);
        let grid = detail.base().grid();
        if self.bedrock.is_some() || bedrock.is_some() {
            for id in grid.tiles() {
                let a = self.bedrock.as_ref().and_then(|m| m.tile(id));
                let b = bedrock.and_then(|m| m.tile(id));
                if !a.zip(b).is_some_and(|(a, b)| Arc::ptr_eq(a, b) || a == b) {
                    delta.bedrock.push(id);
                }
            }
        }
        delta.rocks = crate::terrain::RockChanges::between(grid, self.rocks.as_deref(), rocks);
        delta
    }
    /// Recompute changed sites using the existing palette and the new runoff.
    pub fn edited_habitat(
        &self,
        detail: &TerrainDetail,
        map: &crate::terrain::HydrologyMap,
        delta: &TerrainChangeSet,
    ) -> Result<Arc<Habitat>> {
        if detail.base().grid() != self.detail.base().grid()
            || map.grid() != detail.base().grid()
            || map.stride() != self.pools.map().stride()
        {
            return Err("terrain edit changed habitat grid".into());
        }
        let mut habitat = Arc::new(Habitat::rebuild(self, detail, map, delta));
        Habitat::stamp(&mut habitat, self.rocks.as_deref(), detail, map);
        Ok(habitat)
    }
    pub fn build(
        detail: TerrainDetail,
        scene: &crate::terrain::TerrainLayout,
        palette: &crate::terrain::GroundPalette,
        pools: Arc<PoolNetwork>,
        bedrock: Option<BedrockMap>,
        rocks: Option<Arc<RockField>>,
        previous: Option<(&Self, &TerrainChangeSet)>,
    ) -> Result<Self> {
        if bedrock
            .as_ref()
            .is_some_and(|m| m.grid() != detail.base().grid())
        {
            return Err("bedrock grid differs from terrain".into());
        }
        if let Some(field) = &rocks {
            if !previous.is_some_and(|(old, _)| {
                old.rocks
                    .as_ref()
                    .is_some_and(|r| Arc::ptr_eq(&field.library, &r.library))
            }) {
                field.library.validate()?;
            }
            field.validate_placements(detail.base().grid())?;
        }
        if detail.base().grid() != pools.map().grid() {
            return Err("ground and water grids differ".into());
        }
        scene.validate_scenery(detail.base().grid())?;
        let previous = previous.filter(|(old, _)| old.detail.base().grid() == detail.base().grid());
        #[cfg(feature = "physics")]
        let physics = match previous {
            Some((old, delta))
                if delta.collision.is_empty()
                    && old.scene.plants == scene.plants
                    && old.scene.blocks == scene.blocks
                    && match (&old.rocks, &rocks) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.same_solids(b),
                        (None, None) => true,
                        _ => false,
                    } =>
            {
                old.physics.clone()
            }
            _ => Arc::new(TerrainPhysics::build(
                &detail,
                scene,
                rocks.clone(),
                previous.map(|(o, d)| (&*o.physics, d)),
            )?),
        };
        let mut habitat = match previous {
            Some((old, d))
                if old.habitat.palette == *palette
                    && d.samples.is_empty()
                    && d.shading.is_empty()
                    && Arc::ptr_eq(&old.pools, &pools) =>
            {
                old.habitat.clone()
            }
            Some((old, d))
                if old.habitat.palette == *palette
                    && detail.shares_geometry(&old.detail)
                    && Arc::ptr_eq(&old.pools, &pools) =>
            {
                let mut h = (*old.habitat).clone();
                let surface = detail.base();
                let grid = surface.grid();
                let w = grid.dimensions()[0];
                for &id in &d.samples {
                    let [x, z] = grid.tile_origin(id);
                    for j in z..=z + grid.cells() {
                        for i in x..=x + grid.cells() {
                            let k = j * w + i;
                            if surface.vertex([i, j]) != old.detail.base().vertex([i, j]) {
                                h.sites[k] = crate::terrain::GroundCover::at(
                                    surface,
                                    pools.map(),
                                    [i, j],
                                    h.bank[k],
                                    palette,
                                );
                            }
                        }
                    }
                }
                Arc::new(h)
            }
            Some((old, delta))
                if old.habitat.palette == *palette
                    && old.pools.map().stride() == pools.map().stride() =>
            {
                Arc::new(Habitat::rebuild(old, &detail, pools.map(), delta))
            }
            _ => Arc::new(Habitat::new(&detail, pools.map(), palette)),
        };
        let unchanged = previous.is_some_and(|(old, _)| {
            Arc::ptr_eq(&habitat, &old.habitat)
                && matches!((&old.rocks,&rocks),(Some(a),Some(b)) if Arc::ptr_eq(a,b))
        });
        if !unchanged {
            Habitat::stamp(&mut habitat, rocks.as_deref(), &detail, pools.map());
        }
        // with_materials shares geometry only after checking the bed,
        // river depth and flow. Painting ground cover can dirty samples
        // without changing any of the inputs to the stream.
        let stream = match previous {
            Some((old, _))
                if old.scene.stream == scene.stream
                    && Arc::ptr_eq(&old.pools, &pools)
                    && old.detail.shares_geometry(&detail)
                    && match (&old.rocks, &rocks) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    } =>
            {
                old.stream.clone()
            }
            _ => Arc::new(StreamSurface::prepare(
                &detail,
                pools.river(),
                scene.stream,
                rocks.as_deref(),
            )),
        };
        Ok(Self {
            stream,
            atlas: None,
            detail,
            bedrock,
            rocks,
            scene: scene.clone(),
            pools,
            habitat,
            #[cfg(feature = "physics")]
            physics,
        })
    }
    #[cfg(feature = "physics")]
    pub fn ray(&self, eye: Vec3, delta: Vec3) -> Option<Vec3> {
        if let Some(local) = self.local()
            && local.covers(eye, eye + delta, 0.)
        {
            return local.world.ray(eye, delta, Bodies::Fixed).map(|h| h.point);
        }
        self.physics
            .world
            .ray(eye, delta, Bodies::Fixed)
            .map(|h| h.point)
    }
    /// Preserve the authored biome distribution. Place props and test river
    /// depth on the same detailed faces seen by the capsule.
    pub fn query(&self, p: [f32; 2]) -> Option<TerrainQuery> {
        #[cfg(feature = "physics")]
        if let Some(bed) = self.local().and_then(|l| l.bed(p)) {
            return bed.query(p);
        }
        self.surface().query(p)
    }
    pub fn surface(&self) -> TerrainSurface<'_> {
        TerrainSurface {
            bedrock: self.bedrock.as_ref(),
            rocks: self.rocks.as_deref(),
            detail: &self.detail,
            scene: &self.scene,
            habitat: &self.habitat,
            river: self.pools.river(),
            drainage: self.pools.map(),
        }
    }
    #[cfg(feature = "physics")]
    pub fn feet(&self, [x, z]: [f32; 2]) -> Result<Vec3> {
        let bed = self
            .bed_height([x, z])
            .ok_or("outside the walkable terrain")?;
        let mut top = self.local().map_or(self.physics.highest_rock, |l| l.top);
        if let Some(s) = &self.physics.structures {
            top = top.max(s.top);
        }
        let start = bed.max(top) + 1.;
        self.feet_below(Vec3::new(x, start, z), start - bed + 1.)
            .ok_or_else(|| "no ground at walk start".into())
    }
    #[cfg(feature = "physics")]
    pub fn walk(&self, feet: Vec3, step: Vec3) -> Vec3 {
        let world = if self.atlas.is_some() {
            let Some(local) = self.local() else {
                return feet;
            };
            if !local.covers(feet, feet + step, 2.)
                || self
                    .detail
                    .height([feet.x() + step.x(), feet.z() + step.z()])
                    .is_none()
            {
                return feet;
            }
            local.walking()
        } else {
            self.physics.walking.as_ref().unwrap_or(&self.physics.world)
        };
        feet + self
            .physics
            .motor
            .resolve(world, feet, step - Vec3::Y * 0.055, Bodies::Fixed)
            .translation
    }
    /// Topmost exposed contact and vertical depth above the identical bed.
    /// The channel keeps its authored free surface through every storm.
    pub fn contact(&self, p: [f32; 2], ponds: &[Pond]) -> Option<(f32, f32)> {
        #[cfg(feature = "physics")]
        if let Some(local) = self.local().and_then(|l| l.bed(p)) {
            let (bed, depth) = local.bed_and_depth(p)?;
            if depth > 0. || ponds.is_empty() {
                return Some((bed + depth, depth));
            }
            let level = self
                .detail
                .hit(p)
                .and_then(|hit| self.pools.at(hit))
                .and_then(|i| ponds.get(i as usize))
                .map_or(bed, |pool| pool.level_m.max(bed));
            return Some((level, level - bed));
        }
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
    pub fn impact(&self, a: Vec3, b: Vec3, levels: &[Pond]) -> Option<Vec3> {
        self.intersection(a, b, 0., |p| self.contact(p, levels).map(|q| q.0))
    }
    fn intersection(
        &self,
        mut a: Vec3,
        mut b: Vec3,
        rise: f32,
        level: impl Fn([f32; 2]) -> Option<f32>,
    ) -> Option<Vec3> {
        let cell = self.pools.map().index([b.x(), b.z()])?;
        if self.atlas.is_none() && b.y() > self.pools.ceiling()[cell] + rise + 0.0001 {
            return None;
        }
        let distance = |p: Vec3| level([p.x(), p.z()]).map(|y| p.y() - y);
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

#[derive(Clone)]
pub struct Habitat {
    pub palette: crate::terrain::GroundPalette,
    pub bank: Vec<f32>,
    pub sites: Vec<crate::terrain::GroundCover>,
    pub phase: Vec<f32>,
    /// Near-bed shell coverage. Empty on terrain without solid rocks.
    pub contacts: Arc<[u8]>,
}
impl Habitat {
    fn stamp(
        current: &mut Arc<Self>,
        rocks: Option<&RockField>,
        detail: &TerrainDetail,
        map: &crate::terrain::HydrologyMap,
    ) {
        let surface = detail.base();
        let field = rocks.filter(|f| {
            f.instances
                .iter()
                .any(|p| p.kind != crate::terrain::RockKind::Scree)
        });
        if field.is_none() && current.contacts.is_empty() {
            return;
        }
        let next = field.map(|f| f.contacts(surface)).unwrap_or_default();
        let w = surface.grid().dimensions()[0];
        let value = Arc::make_mut(current);
        for (k, site) in value.sites.iter_mut().enumerate() {
            if next.get(k) == Some(&255) {
                *site = crate::terrain::GroundCover([0.; 5]);
            } else if value.contacts.get(k) == Some(&255) {
                // A removed solid uncovers the original authored cover. Use
                // the current catchment, including edits beneath the rock.
                *site = crate::terrain::GroundCover::at(
                    surface,
                    map,
                    [k % w, k / w],
                    value.bank[k],
                    &value.palette,
                );
            }
        }
        value.contacts = next.into();
    }
    // A raised ridge can redirect runoff well outside the edited tiles.
    // Compare the routed catchment and bank values for the whole grid, but
    // evaluate the material rules only where an input actually changed.
    fn rebuild(
        old: &TerrainRuntime,
        detail: &TerrainDetail,
        map: &crate::terrain::HydrologyMap,
        delta: &TerrainChangeSet,
    ) -> Self {
        let surface = detail.base();
        let grid = surface.grid();
        let [w, h] = grid.dimensions();
        let mut changed = vec![false; w * h];
        for &id in &delta.samples {
            let [x, z] = grid.tile_origin(id);
            for j in z..=z + grid.cells() {
                for i in x..=x + grid.cells() {
                    let p = surface.vertex([i, j]);
                    let q = old.detail.base().vertex([i, j]);
                    if p != q {
                        changed[j * w + i] = true;
                        // Central height differences affect adjacent sites.
                        if p.elevation != q.elevation {
                            for y in j.saturating_sub(1)..=(j + 1).min(h - 1) {
                                changed[y * w + i.saturating_sub(1)..=y * w + (i + 1).min(w - 1)]
                                    .fill(true);
                            }
                        }
                    }
                }
            }
        }
        let bank = banks(detail);
        let mut sites = old.habitat.sites.clone();
        let before = old.pools.map().cells();
        let previous = &old.habitat;
        for (i, site) in sites.iter_mut().enumerate() {
            let p = [i % w, i / w];
            if changed[i]
                || previous.bank[i] != bank[i]
                || map
                    .index(grid.world(p))
                    .is_some_and(|k| before[k].catchment_m2 != map.cells()[k].catchment_m2)
            {
                *site =
                    crate::terrain::GroundCover::at(surface, map, p, bank[i], &previous.palette);
            }
        }
        Self {
            sites,
            bank,
            palette: previous.palette.clone(),
            phase: previous.phase.clone(),
            contacts: previous.contacts.clone(),
        }
    }

    pub fn new(
        detail: &TerrainDetail,
        drainage: &crate::terrain::HydrologyMap,
        palette: &crate::terrain::GroundPalette,
    ) -> Self {
        let surface = detail.base();
        let grid = surface.grid();
        let [w, _] = grid.dimensions();
        let bank = banks(detail);
        let sites = bank
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                crate::terrain::GroundCover::at(surface, drainage, [i % w, i / w], b, palette)
            })
            .collect();
        let phase = (0..bank.len())
            .map(|i| {
                let [x, z] = grid.world([i % w, i / w]);
                cover_phase(x, z)
            })
            .collect();
        Self {
            palette: palette.clone(),
            bank,
            sites,
            phase,
            contacts: Arc::default(),
        }
    }
}
fn cover_phase(x: f32, z: f32) -> f32 {
    (x * 0.85 + z * 1.25).sin() * 0.57 + (z * 0.31 - x * 1.28).cos() * 0.43
}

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
