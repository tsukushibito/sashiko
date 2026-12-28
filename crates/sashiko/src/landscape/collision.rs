//! Independent, closed collision shells. Keep the detail tile array in its
//! original order so bed-only updates never address the wrong acceleration tree.
use super::*;
use crate::terrain::{RockInstance, RockKind, TileId};
use std::collections::BTreeMap;
pub(super) mod columns;
pub(super) mod stream;

/// One bounded BVH, shared by both query worlds across sector changes.
/// A span must not disappear when its midpoint leaves the local window.
pub(super) struct Structures {
    pub(super) mesh: PreparedStaticMesh,
    pub(super) top: f32,
    columns: columns::Columns,
    collider: crate::physics::ColliderId,
}

impl Structures {
    pub(super) fn prepare(
        blocks: &[crate::terrain::TerrainBlock],
        grid: crate::terrain::TerrainGrid,
        world: &mut PhysicsWorld,
    ) -> Result<Option<Self>> {
        if blocks.is_empty() {
            return Ok(None);
        }
        let mut vertices = Vec::with_capacity(blocks.len() * 8);
        let mut triangles = Vec::with_capacity(blocks.len() * 12);
        let mut top = f32::NEG_INFINITY;
        let mut columns = columns::Columns::empty(grid);
        for block in blocks {
            let offset = vertices.len() as u32;
            let corners = block.corners();
            columns.include(corners);
            for v in corners {
                top = top.max(v.y());
                vertices.push(v);
            }
            for face in crate::terrain::TerrainBlock::FACES {
                let [a, b, c, d] = face.map(|i| offset + i as u32);
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
        let mesh = PreparedStaticMesh::new(Pose3::IDENTITY, &vertices, &triangles)?;
        let collider = mesh.install(world)?.1;
        Ok(Some(Self {
            mesh,
            top,
            columns,
            collider,
        }))
    }
}

/// Sweep the authored horizontal sections in the same frame as the
/// render instance. Sink the first row to avoid a gap on a slope.
pub(super) fn stem(
    tree: &crate::terrain::Plant,
    ground: f32,
    rings: &[[f32; 4]],
    vertices: &mut Vec<Vec3>,
    triangles: &mut Vec<[u32; 3]>,
) {
    const SIDES: u32 = 12;
    let [x, z] = tree.xz;
    let (s, c) = tree.yaw.sin_cos();
    let k = tree.scale;
    let start = vertices.len() as u32;
    for &[u, h, v, r] in rings {
        let y = if h == 0. {
            ground - 0.32
        } else {
            ground + h * k
        };
        let center = Vec3::new(x + k * (c * u - s * v), y, z + k * (s * u + c * v));
        let base = vertices.len() as u32;
        for i in 0..SIDES {
            let (dz, dx) = (i as f32 * std::f32::consts::TAU / SIDES as f32).sin_cos();
            vertices.push(center + Vec3::new(dx, 0., dz) * (r * k));
            if base != start {
                let a = base + i;
                let b = base + (i + 1) % SIDES;
                triangles.extend([[a - SIDES, a, b - SIDES], [b - SIDES, a, b]]);
            }
        }
    }
}

pub(super) struct SolidPatch {
    tile: TileId,
    mesh: PreparedStaticMesh,
    pub(super) top: f32,
}

type Groups<'a> = BTreeMap<TileId, Vec<&'a RockInstance>>;

fn groups(field: Option<&RockField>) -> Groups<'_> {
    let mut owners = Groups::new();
    if let Some(field) = field {
        for rock in &field.instances {
            if rock.kind != RockKind::Scree {
                owners.entry(rock.owner).or_default().push(rock);
            }
        }
    }
    owners
}

pub(super) fn prepare(
    field: Option<&RockField>,
    previous: Option<&TerrainPhysics>,
) -> Result<Vec<SolidPatch>> {
    let Some(field) = field else {
        return Ok(Vec::new());
    };
    let old = previous.filter(|p| {
        p.field
            .as_ref()
            .is_some_and(|f| Arc::ptr_eq(&field.library, &f.library))
    });
    let former = groups(old.and_then(|p| p.field.as_deref()));
    let mut patches = Vec::new();
    for (tile, actors) in groups(Some(field)) {
        let matching = former.get(&tile).is_some_and(|prev| {
            prev.len() == actors.len()
                && prev
                    .iter()
                    .zip(&actors)
                    .all(|(a, b)| a.prototype == b.prototype && a.pose == b.pose)
        });
        if matching
            && let Some(p) = old
            && let Ok(i) = p.outcrops.binary_search_by_key(&tile, |s| s.tile)
        {
            patches.push(SolidPatch {
                tile,
                mesh: p.outcrops[i].mesh.clone(),
                top: p.outcrops[i].top,
            });
            continue;
        }
        patches.push(solids(field, tile, actors.into_iter())?);
    }
    Ok(patches)
}

fn solids<'a>(
    field: &RockField,
    tile: TileId,
    actors: impl Iterator<Item = &'a RockInstance>,
) -> Result<SolidPatch> {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for actor in actors {
        let shape = &field.library.prototypes[actor.prototype as usize].collision;
        let base = u32::try_from(vertices.len())?;
        base.checked_add(u32::try_from(shape.positions.len())?)
            .ok_or("rock collision index overflow")?;
        vertices.extend(shape.positions.iter().map(|&p| actor.pose.point(p)));
        triangles.extend(shape.triangles.iter().map(|t| t.map(|i| i + base)));
    }
    let mesh = PreparedStaticMesh::new(Pose3::IDENTITY, &vertices, &triangles)?;
    let top = vertices
        .iter()
        .map(|p| p.y())
        .fold(f32::NEG_INFINITY, f32::max);
    Ok(SolidPatch { tile, mesh, top })
}

impl TerrainPhysics {
    pub fn rock_parts(&self) -> impl ExactSizeIterator<Item = (TileId, &PreparedStaticMesh)> {
        self.outcrops.iter().map(|p| (p.tile, &p.mesh))
    }
}
impl SolidPatch {
    pub(super) fn install(&self, world: &mut PhysicsWorld) -> Result<crate::physics::ColliderId> {
        Ok(self.mesh.install(world)?.1)
    }
}

impl TerrainRuntime {
    /// The nearest solid must actually be a rock. The bed and water have
    /// separate impact responses and a tree trunk is not a wet cliff.
    pub fn rock_hit(&self, from: Vec3, delta: Vec3) -> Option<crate::physics::Hit> {
        if let Some(local) = self.local() {
            return local.hit(from, delta);
        }
        if !self.physics.columns.touches(from, from + delta) {
            return None;
        }
        self.physics
            .world
            .ray(from, delta, Bodies::Fixed)
            .filter(|h| self.physics.rock_colliders.contains(&h.collider))
    }
    /// Closed spans and roofs stay resident even at a sector crossing.
    pub fn structure_hit(&self, from: Vec3, delta: Vec3) -> Option<crate::physics::Hit> {
        let s = self.physics.structures.as_ref()?;
        if !s.columns.touches(from, from + delta) {
            return None;
        }
        self.physics
            .world
            .ray(from, delta, Bodies::Fixed)
            .filter(|h| h.collider == s.collider)
    }
    /// Local rain sampling starts a few metres above the camera. Do not
    /// seed artificial drops between an overhanging roof and the ground.
    pub fn sheltered(&self, point: Vec3) -> bool {
        if let Some(s) = &self.physics.structures
            && point.y() <= s.top
            && self
                .structure_hit(point, Vec3::Y * (s.top - point.y() + 0.1))
                .is_some()
        {
            return true;
        }
        let ceiling = self.local().map_or(self.physics.highest_rock, |l| l.top);
        point.y() <= ceiling
            && self
                .rock_hit(point, Vec3::Y * (ceiling - point.y() + 0.1))
                .is_some()
    }
    /// First contact reached from the supplied height, including the lower
    /// passage of an overhang. The caller supplies a point in free space.
    pub fn feet_below(&self, origin: Vec3, drop: f32) -> Option<Vec3> {
        if !(drop > 0. && drop.is_finite()) {
            return None;
        }
        self.ray(origin, -Vec3::Y * drop)
            .map(|p| p + Vec3::Y * 0.02)
    }

    /// Clip a camera arm or a free-flight step, leaving a small clearance
    /// from the first solid contact so the next sweep can move away again.
    pub fn camera_position(&self, origin: Vec3, target: Vec3, radius: f32) -> Vec3 {
        let delta = target - origin;
        let length = delta.length();
        if length <= 1e-6 || !length.is_finite() || !(radius > 0. && radius.is_finite()) {
            return origin;
        }
        let scene = if let Some(local) = self.local() {
            if !local.covers(origin, target, radius) {
                return origin;
            }
            local.walking()
        } else {
            self.physics.walking.as_ref().unwrap_or(&self.physics.world)
        };
        match scene.sweep_ball(origin, radius, delta, Bodies::Fixed) {
            None => target,
            Some(hit) => origin + delta * (hit.fraction - 0.002 / length).clamp(0., 1.),
        }
    }
}
