//! The gameplay neighbourhood is independent of the renderer. The reader
//! builds the BVHs and owns the final references until a sector is retired.
//! The update thread only moves fixed-capacity handles into the query world.
use super::*;
use crate::asset::terrain::atlas::{AtlasStream, Sector, StreamStats};
use crate::physics::{BodyId, ColliderId, Hit, PhysicsCapacity, PhysicsConfig};
use crate::terrain::{TerrainSnapshot, atlas::AtlasLayout};
use std::io;

const WIDTH: u16 = 3;
const COUNT: usize = (WIDTH * WIDTH) as usize;

fn slot([x, z]: TileId) -> usize {
    usize::from((z % WIDTH) * WIDTH + x % WIDTH)
}

struct Shape {
    id: TileId,
    bed: TerrainSnapshot,
    terrain: PreparedStaticMesh,
    rocks: Option<SolidPatch>,
    columns: columns::Columns,
}
struct Active {
    shape: Arc<Shape>,
    picking: Installed,
    walking: Option<Installed>,
}
struct Installed {
    terrain: BodyId,
    solid: Option<(BodyId, ColliderId)>,
}
impl Installed {
    fn new(shape: &Shape, world: &mut PhysicsWorld) -> Result<Self> {
        let (terrain, _) = shape.terrain.install(world)?;
        let solid = match shape
            .rocks
            .as_ref()
            .map(|p| p.mesh.install(world))
            .transpose()
        {
            Ok(s) => s,
            Err(e) => {
                world.remove_body(terrain)?;
                world.synchronize();
                return Err(e.into());
            }
        };
        Ok(Self { terrain, solid })
    }
    fn remove(self, world: &mut PhysicsWorld) -> Result<()> {
        world.remove_body(self.terrain)?;
        if let Some((body, _)) = self.solid {
            world.remove_body(body)?;
        }
        Ok(())
    }
}

fn prepare(layout: AtlasLayout, field: Option<&RockField>, page: &Sector) -> Result<Shape> {
    let id = page.id();
    let g = layout.window(id, [1, 1])?;
    let bed = TerrainSnapshot::from_tiles(g, 1, vec![page.tile().clone()])?;
    let n = g.cells();
    let mut vertices = Vec::with_capacity((n + 1).pow(2));
    let mut triangles = Vec::with_capacity(2 * n * n);
    for j in 0..=n {
        for i in 0..=n {
            let a = vertices.len() as u32;
            let [x, z] = g.world([i, j]);
            vertices.push(Vec3::new(x, bed.vertex([i, j]).elevation, z));
            if i < n && j < n {
                let c = a + n as u32 + 1;
                triangles.extend([[a, c, a + 1], [a + 1, c, c + 1]]);
            }
        }
    }
    let terrain = PreparedStaticMesh::new(Pose3::IDENTITY, &vertices, &triangles)?;
    let mut actors = page
        .rocks()
        .iter()
        .filter(|p| p.kind != RockKind::Scree)
        .peekable();
    let rocks = if actors.peek().is_some() {
        Some(solids(field.ok_or("missing rock library")?, id, actors)?)
    } else {
        None
    };
    let columns = columns::Columns::for_sites(g, field, page.rocks());
    Ok(Shape {
        id,
        bed,
        terrain,
        rocks,
        columns,
    })
}

pub(in crate::landscape) struct Local {
    key: Arc<()>,
    layout: AtlasLayout,
    active: [Option<Active>; COUNT],
    pub(in crate::landscape) world: PhysicsWorld,
    walking: Option<PhysicsWorld>,
    pub(in crate::landscape) top: f32,
}

impl Local {
    pub(in crate::landscape) fn walking(&self) -> &PhysicsWorld {
        self.walking.as_ref().unwrap_or(&self.world)
    }
    fn get(&self, id: TileId) -> Option<&Active> {
        self.active[slot(id)].as_ref().filter(|p| p.shape.id == id)
    }
    fn update(&mut self, reader: &mut AtlasStream<Arc<Shape>>, point: [f32; 2]) -> Result<()> {
        if !reader.move_to(point) {
            return Err("collision focus outside terrain".into());
        }
        let mut dirty = false;
        for p in &mut self.active {
            if p.as_ref()
                .is_some_and(|p| reader.window().get(p.shape.id).is_none())
            {
                let old = p.take().unwrap();
                old.picking.remove(&mut self.world)?;
                if let Some(pair) = old.walking {
                    pair.remove(self.walking.as_mut().expect("paired walking scene"))?;
                }
                dirty = true;
            }
        }
        // Remove before polling: all displaced trees still have their
        // final owner on the reader's return path, including after cuts.
        reader.poll()?;
        for id in reader.window().sectors() {
            let entry = &mut self.active[slot(id)];
            if entry.is_none()
                && let Some(shape) = reader.prepared(id)
            {
                let picking = Installed::new(shape, &mut self.world)?;
                let walking = match self
                    .walking
                    .as_mut()
                    .map(|w| Installed::new(shape, w))
                    .transpose()
                {
                    Ok(pair) => pair,
                    Err(e) => {
                        picking.remove(&mut self.world)?;
                        self.world.synchronize();
                        return Err(e);
                    }
                };
                *entry = Some(Active {
                    shape: shape.clone(),
                    picking,
                    walking,
                });
                dirty = true;
            }
        }
        if dirty {
            self.top = self
                .active
                .iter()
                .flatten()
                .filter_map(|p| p.shape.rocks.as_ref())
                .map(|s| s.top)
                .fold(f32::NEG_INFINITY, f32::max);
            self.world.synchronize();
            if let Some(w) = &mut self.walking {
                w.synchronize();
            }
        }
        Ok(())
    }

    pub(in crate::landscape) fn bed(&self, p: [f32; 2]) -> Option<&TerrainSnapshot> {
        Some(&self.get(self.layout.sector(p)?)?.shape.bed)
    }
    pub(in crate::landscape) fn covers(&self, a: Vec3, b: Vec3, r: f32) -> bool {
        let bounds = self.layout.grid().bounds();
        let lo = [a.x().min(b.x()) - r, a.z().min(b.z()) - r];
        let hi = [a.x().max(b.x()) + r, a.z().max(b.z()) + r];
        if !(0..2).all(|i| hi[i] >= bounds[0][i] && lo[i] <= bounds[1][i]) {
            return false;
        }
        let Some(start) = self
            .layout
            .sector(std::array::from_fn(|i| lo[i].max(bounds[0][i])))
        else {
            return false;
        };
        let Some(end) = self
            .layout
            .sector(std::array::from_fn(|i| hi[i].min(bounds[1][i])))
        else {
            return false;
        };
        (start[1]..=end[1]).all(|z| (start[0]..=end[0]).all(|x| self.get([x, z]).is_some()))
    }
    pub(super) fn hit(&self, from: Vec3, delta: Vec3) -> Option<Hit> {
        if from.y().min(from.y() + delta.y()) > self.top {
            return None;
        }
        if !self
            .active
            .iter()
            .flatten()
            .any(|p| p.shape.columns.touches(from, from + delta))
        {
            return None;
        }
        let h = self.world.ray(from, delta, Bodies::Fixed)?;
        self.active
            .iter()
            .flatten()
            .any(|a| a.picking.solid.is_some_and(|(_, id)| id == h.collider))
            .then_some(h)
    }
}

/// The stream is owned by a simulation or view. Only the associated
/// terrain can consume it, even when two revisions use the same grid.
pub struct CollisionStream {
    key: Arc<()>,
    reader: AtlasStream<Arc<Shape>>,
}

#[derive(Debug, Copy, Clone)]
pub struct CollisionStats {
    pub reads: StreamStats,
    pub complete: bool,
    pub resident_bytes: usize,
}

impl CollisionStream {
    /// One nonblocking read completion per tick. Retain the previous
    /// neighbourhood on an invalid request. Retry failures explicitly.
    pub fn advance(&mut self, ground: &mut TerrainRuntime, point: [f32; 2]) -> Result<()> {
        let state = ground
            .atlas
            .as_mut()
            .and_then(|a| a.collision.as_mut())
            .filter(|p| Arc::ptr_eq(&p.key, &self.key))
            .ok_or("unrelated terrain collision reader")?;
        state.update(&mut self.reader, point)
    }
    pub fn stats(&self) -> CollisionStats {
        let w = self.reader.window();
        CollisionStats {
            reads: w.stats(),
            complete: w.ready(),
            resident_bytes: w.resident_bytes(),
        }
    }
    pub fn retry(&mut self, id: TileId) -> bool {
        self.reader.retry(id)
    }
}

impl TerrainRuntime {
    pub(in crate::landscape) fn local(&self) -> Option<&Local> {
        self.atlas.as_ref()?.collision.as_ref()
    }
    /// Prepare a 3 by 3 collision window at a loading boundary. The
    /// overview stays available for the rest of the map. A second call
    /// installs an independent window and invalidates the prior reader.
    pub fn open_collision(&mut self, point: [f32; 2]) -> Result<CollisionStream> {
        let atlas = self
            .atlas
            .as_mut()
            .ok_or("collision streaming needs a terrain atlas")?;
        let layout = atlas.source().index().layout();
        let field = self.rocks.clone();
        let mut reader =
            AtlasStream::with_preparation(atlas.source().clone(), point, WIDTH, 2, move |page| {
                prepare(layout, field.as_deref(), page)
                    .map(Arc::new)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
            })?;
        let key = Arc::new(());
        // Both query worlds share the prepared terrain and rock BVHs.
        // The static trunk mesh blocks walking, not rain or surface picks.
        let prepare = |n| -> Result<PhysicsWorld> {
            let structures = &self.physics.structures;
            let mut world = PhysicsWorld::prepare(PhysicsConfig {
                gravity: Vec3::ZERO,
                timestep: 1. / 60.,
                capacity: PhysicsCapacity::queries(n + usize::from(structures.is_some())),
                ..Default::default()
            })?;
            if let Some(s) = structures {
                s.mesh.install(&mut world)?;
                world.synchronize();
            }
            Ok(world)
        };
        let walking = if let Some(trunks) = &self.physics.trunks {
            let mut world = prepare(2 * COUNT + 1)?;
            trunks.install(&mut world)?;
            world.synchronize();
            Some(world)
        } else {
            None
        };
        let mut state = Local {
            key: key.clone(),
            layout,
            active: std::array::from_fn(|_| None),
            top: f32::NEG_INFINITY,
            world: prepare(2 * COUNT)?,
            walking,
        };
        state.update(&mut reader, point)?;
        while reader.pending() > 0 {
            state.update(&mut reader, point)?;
            std::thread::yield_now();
        }
        atlas.collision = Some(state);
        Ok(CollisionStream { key, reader })
    }

    /// A moving actor must have support throughout the requested radius.
    /// A failed or loading sector can be rendered from the overview but
    /// is never a licence to walk through a missing wall.
    pub fn collision_ready(&self, point: Vec3, radius: f32) -> bool {
        if !radius.is_finite()
            || radius < 0.
            || self.detail.height([point.x(), point.z()]).is_none()
        {
            return false;
        }
        self.atlas.is_none() || self.local().is_some_and(|p| p.covers(point, point, radius))
    }

    /// Prefer loaded 50 cm samples for gameplay. Does not include top
    /// surfaces of rocks: use feet_below or ray for multilevel contact.
    pub fn bed_height(&self, p: [f32; 2]) -> Option<f32> {
        self.local()
            .and_then(|l| l.bed(p))
            .map_or_else(|| self.detail.height(p), |b| b.height(p))
    }
}
