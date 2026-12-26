//! World-space metres. The dry river cuts across the eastern shrine.
use crate::streaming::{CELLS, Lease, Stage, Streams};
use sashiko::{
    math::{Pose3, Vec3},
    physics::{
        BodyId, BodyKind, ColliderId, PhysicsCapacity, PhysicsConfig, PhysicsError, PhysicsWorld,
        PreparedStaticMesh,
    },
    streaming::capacity::{Capacity, ChangeError},
    streaming::{PublishError, RegionId, RegionLoader, Regions},
    terrain::HeightGrid,
};
use std::sync::Arc;

pub type Site = [f32; 2];
pub const CAMP: Site = [0., 194.];
pub const BLOOMS: [Site; 3] = [[-133., 70.], [-201., 39.], [-150., -27.]];
pub const BELLS: [Site; 3] = [[150., 34.], [160., 40.], [170., 34.]];
pub const MELODY: [usize; 5] = [1, 0, 2, 0, 1];
pub const ALTAR: Site = [160., -14.];
pub const ARENA: Site = [0., -173.];
pub const RELIC: Site = [0., -192.];
pub const PASS: Site = [40., -126.];
pub const RETURN: Site = [40., -70.];

pub fn dist(p: Vec3, [x, z]: Site) -> f32 {
    (p.x() - x).hypot(p.z() - z)
}
pub fn ground(x: f32, z: f32) -> f32 {
    let north = ((-z - 20.) * 0.16).clamp(0., 20.);
    let hills = (x * 0.041).sin() * (z * 0.035).cos() * 3.6 + (x * 0.09 + z * 0.04).cos() * 0.75;
    let edge = ((x.abs().max(z.abs()) - 212.) / 38.).clamp(0., 1.);
    let mass = north + hills + edge * edge * (20. + 6. * (x * 0.12 + z * 0.16).cos());
    let arena = ((x.hypot(z + 173.) - 30.) / 30.).clamp(0., 1.);
    let canyon = (((x - 160.).abs().max((z - 10.).abs()) - 36.) / 26.).clamp(0., 1.);
    let trench =
        ((20. - (x - 160.).abs()) / 4.).clamp(0., 1.) * ((8. - (z - 10.).abs()) / 2.).clamp(0., 1.);
    ((20. - mass) * (1. - arena) + mass) * canyon - trench * 7.
}
pub fn at([x, z]: Site) -> Vec3 {
    Vec3::new(x, ground(x, z), z)
}
pub fn id(p: Vec3) -> RegionId {
    let index = |v: f32| ((v + 250.) / 100.).floor() as i32;
    RegionId {
        x: index(p.x()),
        z: index(p.z()),
    }
}

pub(crate) fn grid(r: RegionId, layout: &Layout) -> HeightGrid {
    HeightGrid::sample(
        Vec3::new((r.x * 100 - 250) as f32, 0., (r.z * 100 - 250) as f32),
        50,
        2.,
        |x, z| layout.height(x, z),
    )
    .unwrap()
}
pub fn platform(t: u64) -> Vec3 {
    let phase = (t % 720) as f32;
    Vec3::new(
        160.,
        -0.21,
        18. - 16. * ((phase.min(720. - phase) - 90.) / 180.).clamp(0., 1.),
    )
}

/// Leave the old roads, the canyon and the sanctuary floor clear.
fn on_road(p: Vec3, margin: f32) -> bool {
    let (x, z) = (p.x(), p.z());
    x.abs() < 6. + margin
        || (x - 40.).abs() < 9. + margin && z < 0.
        || dist(p, ARENA) < 36. + margin
        || dist(p, [160., 12.]) < 35. + margin
        || (x.abs() + z - 194.).abs() < 10. + margin
        || (z - 0.22 * x - 5.).abs() < 9. + margin
        || (z - 32. + x * 0.29).abs() < 9. + margin
        || (z + 132. + 0.7 * x).abs() < 9. + margin && x < 0.
        || (z + 38. - x * 0.15).abs() < 9. + margin && x > 0.
        || (x - 0.15 * (194. - z)).abs() < 6. + margin
        || x < -115. && z < 84. && z > -42.
}
#[cfg(any(feature = "review-cli", all(windows, feature = "capture")))]
pub mod forest_trial;
mod layout;
pub(crate) mod trees;
pub mod world;
#[cfg(any(test, feature = "editor"))]
pub use layout::Brush;
pub use layout::{Layout, MAX_PLACEMENTS, Placed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Prop {
    Tree,
    Fir,
    Boulder,
    Bush,
    Fern,
}
impl Prop {
    pub(crate) fn collides(self) -> bool {
        !matches!(self, Self::Bush | Self::Fern)
    }

    pub fn from_asset(name: &str) -> Option<Self> {
        match name {
            "tree" => Some(Self::Tree),
            "fir" | "sugi" | "sapling" => Some(Self::Fir),
            "boulder" => Some(Self::Boulder),
            "bush" => Some(Self::Bush),
            "fern" => Some(Self::Fern),
            _ => None,
        }
    }
}

// Landmarks use the same boxes for their graphics, camera and collision.
pub fn monuments(mut add: impl FnMut(Vec3, Vec3)) {
    add(Vec3::new(0., 28., -210.), Vec3::new(39., 10., 10.));
    for x in [-16.0_f32, 16., -9., 9.] {
        for z in [-199., -183., -159.] {
            let h = if x.abs() > 12. { 14. } else { 10. };
            add(
                Vec3::new(x, 20. + h * 0.5, z),
                Vec3::new(1.35, h * 0.5, 1.35),
            );
            add(Vec3::new(x, 20. + h, z), Vec3::new(1.95, 0.65, 1.95));
        }
    }
    for z in [-199., -159.] {
        add(Vec3::new(0., 31., z), Vec3::new(12., 0.95, 1.7));
        add(Vec3::new(0., 32.2, z), Vec3::new(10., 0.38, 1.5));
    }
    for z in (-128..=-68).step_by(4) {
        let z = z as f32;
        for x in [34., 46.] {
            add(at([x, z]) + Vec3::Y, Vec3::new(1.5, 6., 2.));
        }
        add(at([40., z]) + Vec3::Y * 7., Vec3::new(8., 2., 2.2));
    }
    for [x, z] in [BLOOMS[0], BLOOMS[1], BLOOMS[2], ALTAR, [160., 40.]] {
        for s in [-1., 1.] {
            let base = at([x + s * 6., z - 4.]);
            add(base + Vec3::Y * 2., Vec3::new(0.9, 3., 0.9));
            add(base + Vec3::Y * 5., Vec3::new(1.25, 0.3, 1.25));
        }
    }
}
pub(crate) const DEFAULT_TRUNK_RADIUS: f32 = 0.11;

fn prop_bounds(
    kind: Prop,
    p: Vec3,
    s: Vec3,
    yaw: f32,
    tree_radius: Option<f32>,
) -> Option<(Vec3, Vec3)> {
    match kind {
        Prop::Tree | Prop::Fir => Some((
            p + Vec3::Y * s.y(),
            Vec3::new(
                tree_radius.unwrap_or(DEFAULT_TRUNK_RADIUS) * s.x(),
                s.y(),
                tree_radius.unwrap_or(DEFAULT_TRUNK_RADIUS) * s.z(),
            ),
        )),
        Prop::Boulder => {
            let (a, b) = yaw.sin_cos();
            let radius = |x: f32, z: f32| (x * s.x() * 0.71).hypot(z * s.z() * 0.4);
            Some((
                p + Vec3::Y * (0.27 * s.y()),
                Vec3::new(radius(b, a), 0.32 * s.y(), radius(a, b)),
            ))
        }
        Prop::Bush | Prop::Fern => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scenery {
    pub id: u64,
    pub kind: Prop,
    pub(crate) tree: Option<trees::Tree>,
    pub position: Vec3,
    pub size: Vec3,
    pub yaw: f32,
}
impl Layout {
    // Share terrain anchoring and the stand-specific orientation with DDGI.
    pub(crate) fn scenery(&self, r: RegionId) -> impl Iterator<Item = Scenery> + '_ {
        self.generated(r).filter_map(|(item, rule)| {
            if rule.ground_cover {
                return None;
            }
            let kind = Prop::from_asset(&rule.asset)?;
            let [x, z] = item.xz;
            let tree = self.landscape.as_ref()?.trees.tree(item.id);
            Some(Scenery {
                tree,
                id: item.id,
                kind,
                position: Vec3::new(x, self.height(x, z), z),
                size: Vec3::ONE * item.scale,
                yaw: tree.map_or(item.yaw, |t| t.yaw),
            })
        })
    }
}

pub struct Surface {
    pub grid: HeightGrid,
    pub layout: Arc<Layout>,
    pub props: Vec<Scenery>,
    lease: Lease,
}
impl Surface {
    fn build(r: RegionId, layout: Arc<Layout>, lease: Lease) -> Self {
        let mut props = Vec::with_capacity(layout.population(r).props);
        props.extend(layout.scenery(r));
        Self {
            lease,
            grid: grid(r, &layout),
            layout,
            props,
        }
    }
}

struct Terrain {
    collision: Result<PreparedStaticMesh, PhysicsError>,
    paths: Option<sashiko::space::NavMesh>,
    surface: Surface,
}
impl Terrain {
    fn load(r: RegionId, (layout, lease): (Arc<Layout>, Lease)) -> Self {
        let surface = Surface::build(r, layout, lease);
        Self {
            collision: PreparedStaticMesh::from_grid(&surface.grid),
            surface,
            paths: (r == id(at(ARENA))).then(crate::sentinel::arena_paths),
        }
    }

    // An edit may have overtaken a queued load. Replace both the visible
    // surface and its collision shape before publishing either one.
    fn current(self, r: RegionId, layout: &Arc<Layout>) -> Self {
        let previous = &self.surface.layout;
        if !Arc::ptr_eq(previous, layout) && previous.changed(layout, r) {
            let lease = self.surface.lease;
            drop((
                self.surface.grid,
                self.surface.props,
                self.surface.layout,
                self.paths,
                self.collision,
            ));
            Self::load(r, (layout.clone(), lease))
        } else {
            self
        }
    }
}

fn landmarks(mut add: impl FnMut(Vec3, Vec3)) {
    monuments(&mut add);
    add(at([-12., 194.]) + Vec3::Y, Vec3::new(1.85, 1.1, 2.7));
}

fn landmark_count() -> usize {
    static COUNT: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| {
        let mut count = 0;
        landmarks(|_, _| count += 1);
        count
    });
    *COUNT
}

// One lift and one gate. A replacement can coexist with the old terrain,
// including its entire share of landmarks, authored props and generated boxes.
// Twice the larger layout covers every mix during a multi-region switch.
fn collision_capacity(generated: usize) -> PhysicsCapacity {
    PhysicsCapacity::queries(2 + 2 * (CELLS + landmark_count() + MAX_PLACEMENTS + generated))
}

// Census charges at least one prop and handle for each generated collider.
// PhysicsWorld::reserve keeps the entire old query world alive during the copy.
fn collision_budget() -> Capacity {
    let per_cell = crate::streaming::SCENERY_BYTES / (size_of::<Scenery>() + size_of::<BodyId>());
    let limit = collision_capacity(CELLS * per_cell).bodies;
    Capacity {
        initial: collision_capacity(0).bodies,
        limit,
        peak_limit: 2 * limit,
    }
}

#[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
const CHANGE_TARGET: std::time::Duration = std::time::Duration::from_micros(1200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    Busy,
    Physics(ChangeError<PhysicsError>),
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => sashiko::streaming::StreamReserveError::Busy.fmt(f),
            Self::Physics(e) => write!(f, "failed to reserve valley collision storage: {e}"),
        }
    }
}

impl std::error::Error for LayoutError {}

struct Tile {
    paths: Option<sashiko::space::NavMesh>,
    bodies: Vec<BodyId>,
    authored: Vec<BodyId>,
    surface: Arc<Surface>,
}

// Surface snapshots can outlive their physics tile in the drawing queue.
#[cfg(feature = "capture")]
impl Drop for Tile {
    fn drop(&mut self) {
        self.surface.lease.stage(Stage::Retiring);
    }
}

impl Tile {
    fn install(
        physics: &mut PhysicsWorld,
        r: RegionId,
        terrain: Terrain,
        layout: &Arc<Layout>,
    ) -> Result<Self, PhysicsError> {
        let Terrain {
            surface,
            collision,
            paths,
        } = terrain.current(r, layout);
        let mut bodies = Vec::with_capacity(1 + landmark_count() + layout.population(r).colliders);
        bodies.push(collision?.install(physics)?.0);
        let mut collider = |center: Vec3, half: Vec3| {
            if id(center) == r {
                bodies.push(
                    physics
                        .add_box(Pose3::from_translation(center), half, BodyKind::Fixed)
                        .expect("bounded valley props")
                        .0,
                );
            }
        };
        landmarks(&mut collider);
        for &Scenery {
            kind,
            tree,
            position: p,
            size: s,
            yaw,
            ..
        } in &surface.props
        {
            if let Some((center, half)) = prop_bounds(kind, p, s, yaw, tree.map(|t| t.radius)) {
                collider(center, half)
            }
        }
        let mut authored = Vec::new();
        layout.install(physics, r, &mut authored);
        surface.lease.stage(Stage::Resident);
        Ok(Self {
            surface: Arc::new(surface),
            paths,
            bodies,
            authored,
        })
    }
    fn remove(mut self, physics: &mut PhysicsWorld) {
        for body in self.bodies.drain(..).chain(self.authored.drain(..)) {
            physics.remove_body(body).unwrap();
        }
    }
}

/// All installs happen between simulation ticks. Stale replies cannot place bodies.
pub struct Valley {
    pub physics: PhysicsWorld,
    #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
    layout_changes: sashiko::streaming::capacity::ChangeMonitor,
    #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
    publications: sashiko::streaming::capacity::ChangeMonitor,
    regions: Regions<Tile>,
    layout: Arc<Layout>,
    streams: Streams,
    loader: RegionLoader<Terrain, (Arc<Layout>, Lease)>,
    pub lift: (BodyId, ColliderId),
    gate: Option<BodyId>,
    pub published: u64,
    center: Option<RegionId>,
    last_player: Option<Vec3>,
    velocity: Vec3,
    forward: Vec3,
}
pub fn in_bounds(r: RegionId) -> bool {
    (0..5).contains(&r.x) && (0..5).contains(&r.z)
}
pub fn cell(i: usize) -> RegionId {
    RegionId {
        x: (i % 5) as i32,
        z: (i / 5) as i32,
    }
}
impl Default for Valley {
    fn default() -> Self {
        Self::new()
    }
}
impl Valley {
    pub fn new() -> Self {
        Self::with_streams(Streams::new())
    }
    pub fn streams(&self) -> &Streams {
        &self.streams
    }
    pub(crate) fn with_streams(streams: Streams) -> Self {
        let loader = RegionLoader::with_payload(CELLS.try_into().unwrap(), Terrain::load)
            .expect("terrain worker");
        // Only scene queries. Budget for all generated props and monuments,
        // authored placements, and overlapping old/new tiles during edits.
        let mut physics = PhysicsWorld::prepare(PhysicsConfig {
            gravity: Vec3::ZERO,
            capacity: PhysicsCapacity::queries(collision_budget().initial),
            ..Default::default()
        })
        .expect("valley collision storage");
        let lift = physics
            .add_box(
                Pose3::from_translation(platform(0) - Vec3::Y * 25.),
                Vec3::new(3., 0.25, 2.5),
                BodyKind::Fixed,
            )
            .expect("initial lift");
        let gate = physics
            .add_box(
                Pose3::from_translation(at(PASS) + Vec3::Y * 2.),
                Vec3::new(4.5, 3., 0.6),
                BodyKind::Fixed,
            )
            .expect("initial gate")
            .0;
        physics.synchronize();
        Self {
            physics,
            #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
            layout_changes: Default::default(),
            #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
            publications: Default::default(),
            streams,
            regions: Regions::new(CELLS),
            layout: Arc::default(),
            loader,
            lift,
            gate: Some(gate),
            published: 0,
            center: None,
            last_player: None,
            velocity: Vec3::ZERO,
            forward: Vec3::ZERO,
        }
    }
    pub fn active(&self, r: RegionId) -> bool {
        self.regions.active(r).is_some()
    }
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn layout_owner(&self) -> &Arc<Layout> {
        &self.layout
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }
    pub fn surface(&self, r: RegionId) -> Option<&Arc<Surface>> {
        self.regions.active(r).map(|(tile, _)| &tile.surface)
    }
    /// Reserve every replacement before touching the live world. A busy pool
    /// leaves both the old floor and the editable layout intact.
    pub fn set_layout(&mut self, layout: Layout) -> Result<(), LayoutError> {
        self.apply_layout(layout, collision_budget())
    }

    fn apply_layout(&mut self, layout: Layout, budget: Capacity) -> Result<(), LayoutError> {
        #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
        let start = std::time::Instant::now();
        let mut replacements: [Option<Lease>; CELLS] = std::array::from_fn(|_| None);
        for ((r, _), slot) in self.regions.resident().zip(&mut replacements) {
            if self.layout.changed(&layout, r.region()) {
                *slot = Some(self.streams.terrain().ok_or(LayoutError::Busy)?);
            }
        }
        // No live floor or body has been changed. A failed grow releases the
        // tentative leases, and reserve preserves all previous physics handles.
        let old = self.physics.config().capacity.bodies;
        let generated = layout
            .landscape
            .as_ref()
            .map_or(0, |scene| scene.census.colliders);
        let required = collision_capacity(generated).bodies;
        budget
            .prepare(old, required, |n| {
                self.physics.reserve(PhysicsCapacity::queries(n))
            })
            .map_err(LayoutError::Physics)?;
        let layout = Arc::new(layout);
        for ((r, tile), replacement) in self.regions.resident_mut().zip(replacements) {
            if let Some(lease) = replacement {
                let surface = Terrain::load(r.region(), (layout.clone(), lease));
                let replacement = Tile::install(&mut self.physics, r.region(), surface, &layout)
                    .expect("validated terrain");
                std::mem::replace(tile, replacement).remove(&mut self.physics);
                continue;
            }
            for body in tile.authored.drain(..) {
                self.physics.remove_body(body).unwrap();
            }
            layout.install(&mut self.physics, r.region(), &mut tile.authored);
        }
        self.physics.synchronize();
        self.layout = layout;
        #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
        if self.published != 0 {
            let new = self.physics.config().capacity.bodies;
            self.layout_changes.observe(
                "valley.layout.bodies",
                Some((old, required, new)),
                start.elapsed(),
                CHANGE_TARGET,
            );
        }
        Ok(())
    }
    pub(crate) fn waypoint(&mut self, start: Vec3, end: Vec3) -> Option<Vec3> {
        let mut loaded = [false; 25];
        for (r, _) in self.regions.resident() {
            let id = r.region();
            loaded[(id.x + id.z * 5) as usize] = true;
        }
        let paths = self
            .regions
            .resident_mut()
            .find_map(|(_, tile)| tile.paths.as_mut())?;
        paths
            .route(start, end, 2., |r| loaded[(r.x + 5 * r.z) as usize])
            .ok()?
            .iter()
            .copied()
            .find(|p| (*p - start).length() > 0.6)
    }
    pub fn open_pass(&mut self) {
        if let Some(gate) = self.gate.take() {
            self.physics.remove_body(gate).unwrap();
            self.physics.synchronize();
        }
    }
    pub(crate) fn observe(&mut self, p: Vec3, forward: Vec3) {
        self.forward = forward;
        if let Some(last) = self.last_player.replace(p) {
            let delta = p - last;
            self.velocity = if delta.length() > 2. {
                Vec3::ZERO
            } else {
                self.velocity * 0.75 + delta * 15.
            };
        }
    }
    /// Predicted position four seconds ahead, in units of one 100 m cell.
    /// The cone only affects ordering. Never drop an off-camera floor.
    pub fn priority(&self, p: Vec3) -> sashiko::streaming::Prefetch {
        let r = id(p);
        let center = Vec3::new((r.x - 2) as f32 * 100., 0., (r.z - 2) as f32 * 100.);
        sashiko::streaming::Prefetch {
            offset: (p - center) * 0.01,
            lookahead: self.velocity * 0.04,
            forward: self.forward,
            half_fov_cos: 0.71,
        }
    }
    pub(crate) fn prefetch(&mut self, p: Vec3) {
        let here = id(p);
        let mut dirty = false;
        if self.center != Some(here) {
            self.center = Some(here);
            loop {
                let old = self
                    .regions
                    .requests()
                    .find(|r| !here.neighbors_or_same(r.region()));
                let Some(old) = old else { break };
                if !self.regions.cancel(old) {
                    let tile = self.regions.retire(old).unwrap();
                    tile.remove(&mut self.physics);
                    dirty = true;
                }
            }
            // At a corner the other three support cells beat lookahead in
            // every direction. Existing requests also deduplicate the corners.
            let ordered = std::iter::once(here)
                .chain(footprint(p))
                .chain(self.priority(p).ordered(here));
            for r in ordered.filter(|&r| in_bounds(r)) {
                if self.regions.requests().any(|ticket| ticket.region() == r) {
                    continue;
                }
                if self.loader.available() == 0 {
                    self.center = None;
                    break;
                }
                let Some(lease) = self.streams.terrain() else {
                    self.center = None;
                    break;
                };
                let ticket = self.regions.request(r).unwrap();
                if !self
                    .loader
                    .try_start_with(ticket, (self.layout.clone(), lease))
                    .expect("terrain worker")
                {
                    self.regions.cancel(ticket);
                    self.center = None;
                    break;
                }
            }
        }
        if dirty {
            self.physics.synchronize();
        }
    }

    /// A single FIFO worker gives a stable publication order. Submit on the
    /// crossing tick, install one cell per subsequent tick. An early completion
    /// cannot change collision ordering. On a late reply retry this same input
    /// without advancing simulation or blocking the event loop.
    pub fn update(&mut self, p: Vec3, tick: u64) -> bool {
        if self.center != Some(id(p)) {
            self.prefetch(p);
            if self.center.is_some() {
                return true;
            }
        }
        if self.loader.is_idle() {
            // Pressure on optional neighbours must not stall a ready floor.
            return self.center.is_some() || self.ready(p);
        }
        if let Some((ticket, terrain)) = self.loader.try_finish().expect("terrain worker") {
            #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
            let start = std::time::Instant::now();
            let result = self.regions.publish(ticket, tick, || {
                Tile::install(&mut self.physics, ticket.region(), terrain, &self.layout)
            });
            match result {
                Ok(()) => {
                    self.physics.synchronize();
                    #[cfg(all(feature = "capacity-diagnostics", not(target_arch = "wasm32")))]
                    self.publications.observe(
                        "valley.collision.publish",
                        None,
                        start.elapsed(),
                        CHANGE_TARGET,
                    );
                    self.published += 1;
                    return true;
                }
                Err(PublishError::Stale) => (),
                Err(PublishError::Prepare(e)) => panic!("invalid generated terrain {e}"),
            }
        }
        false
    }
    pub fn ready(&self, p: Vec3) -> bool {
        footprint(p).all(|r| self.active(r))
    }
}

fn footprint(p: Vec3) -> impl Iterator<Item = RegionId> {
    [-1., 1.].into_iter().flat_map(move |x| {
        [-1., 1.]
            .into_iter()
            .map(move |z| id(p + Vec3::new(x, 0., z)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(windows, feature = "desktop", feature = "memory-profiling"))]
    #[test]
    #[ignore = "run alone to isolate process-wide allocation counters"]
    fn profile_collision_loads() {
        use sashiko_renderer_pbr::core::measurement::Snapshot;
        #[cfg(feature = "review-cli")]
        let stage = sashiko_world_review_core::storage::Stage::new(&std::env::temp_dir()).unwrap();
        #[cfg(feature = "review-cli")]
        let layout = Arc::new(world::authoring::dense_forest(stage.path()).unwrap());
        #[cfg(not(feature = "review-cli"))]
        let layout = Arc::<Layout>::default();
        let mut largest = [0u64; 2];
        let streams = Streams::new();
        let start = Snapshot::now();
        for _ in 0..1024 {
            let lease = streams.terrain().unwrap();
            lease.stage(Stage::Resident);
            lease.stage(Stage::Retiring);
        }
        let events = Snapshot::now().since(start);
        assert!(!events.overflowed);
        assert!(events.rust.iter().all(|v| v.calls == 0));
        // Measure a world replacement separately from the per-cell payloads.
        let budget = collision_budget();
        let mut world = PhysicsWorld::prepare(PhysicsConfig {
            gravity: Vec3::ZERO,
            capacity: PhysicsCapacity::queries(budget.initial),
            ..Default::default()
        })
        .unwrap();
        let required = collision_capacity(
            layout
                .landscape
                .as_ref()
                .map_or(1, |v| v.census.colliders.max(1)),
        )
        .bodies;
        let start = Snapshot::now();
        let clock = std::time::Instant::now();
        let grown = budget
            .prepare(budget.initial, required, |n| {
                world.reserve(PhysicsCapacity::queries(n))
            })
            .unwrap();
        let elapsed = clock.elapsed();
        let growth = Snapshot::now().since(start);
        assert!(!growth.overflowed);
        let start = Snapshot::now();
        for n in [budget.initial, required, budget.initial] {
            budget
                .prepare(grown, n, |n| world.reserve(PhysicsCapacity::queries(n)))
                .unwrap();
        }
        let reuse = Snapshot::now().since(start);
        assert!(!reuse.overflowed && reuse.rust.iter().all(|v| v.calls == 0));
        eprintln!(
            "collision bodies {} -> {grown} in {elapsed:?}, growth {:?}",
            budget.initial, growth.rust
        );
        drop(world);
        for i in 0..25 {
            let r = cell(i);
            let mut physics = PhysicsWorld::prepare(PhysicsConfig {
                gravity: Vec3::ZERO,
                capacity: collision_capacity(layout.population(r).colliders),
                ..Default::default()
            })
            .unwrap();
            let start = Snapshot::now();
            let terrain = Terrain::load(r, (layout.clone(), streams.terrain().unwrap()));
            let prepared = Snapshot::now();
            let tile = Tile::install(&mut physics, r, terrain, &layout).unwrap();
            physics.synchronize();
            let installed = Snapshot::now();
            for (peak, sample) in largest
                .iter_mut()
                .zip([prepared.since(start), installed.since(prepared)])
            {
                assert!(!sample.overflowed);
                let [alloc, zero, realloc, _] = sample.rust;
                *peak = (*peak).max(alloc.bytes + zero.bytes + realloc.bytes);
            }
            tile.remove(&mut physics);
        }
        eprintln!("largest cumulative requests per cell, prepare and install: {largest:?}");
        assert!(largest.iter().sum::<u64>() <= crate::streaming::COLLISION.cpu_bytes);
    }

    #[test]
    fn arena_routes_are_unavailable_after_retiring_their_owner() {
        let mut world = Valley::new();
        let a = at(ARENA);
        let b = a + Vec3::Z * 8.;
        let far = at(CAMP);
        let wait = |world: &mut Valley, p| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !world.ready(p) {
                world.update(p, 0);
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now()
            }
        };
        assert!(world.waypoint(a, b).is_none());
        wait(&mut world, a);
        let step = world.waypoint(a, b).unwrap();
        wait(&mut world, far);
        assert!(world.waypoint(a, b).is_none());
        wait(&mut world, a);
        assert_eq!(world.waypoint(a, b), Some(step));
    }

    #[test]
    fn delayed_terrain_holds_the_same_tick_and_publishes_in_order() {
        let mut game = crate::Game::new(Default::default());
        assert_eq!(game.world.published, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut first = true;
        let mut world = Valley::new();
        world.loader = RegionLoader::with_payload(9.try_into().unwrap(), move |r, layout| {
            if first {
                rx.recv().unwrap();
                first = false;
            }
            Terrain::load(r, layout)
        })
        .unwrap();
        world.prefetch(game.player);
        game.world = world;
        let input = crate::Input {
            look: [0.125, 0.],
            ..Default::default()
        };
        for _ in 0..4 {
            assert!(!game.tick(input));
        }
        assert_eq!(game.clock, 0);
        assert_eq!(game.yaw, 0.);
        tx.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        for (i, r) in id(game.player)
            .neighborhood()
            .filter(|&r| in_bounds(r))
            .enumerate()
        {
            while !game.tick(input) {
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert_eq!(game.world.regions.active(r).unwrap().1, i as u64);
            assert_eq!(game.world.published, game.clock);
            assert!((game.yaw - game.clock as f32 * 0.125).abs() < 1e-5);
        }
    }
}
