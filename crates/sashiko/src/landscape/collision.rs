//! Independent, closed collision shells. Keep the detail tile array in its
//! original order so bed-only updates never address the wrong acceleration tree.
use super::*;
use crate::terrain::{RockInstance, RockKind, TileId};
use std::collections::BTreeMap;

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
        patches.push(SolidPatch { tile, mesh, top });
    }
    Ok(patches)
}

impl TerrainPhysics {
    pub fn rock_parts(&self) -> impl ExactSizeIterator<Item = (TileId, &PreparedStaticMesh)> {
        self.outcrops.iter().map(|p| (p.tile, &p.mesh))
    }

    pub(super) fn install_rocks(patches: &[SolidPatch], world: &mut PhysicsWorld) -> Result<()> {
        for part in patches {
            part.mesh.install(world)?;
        }
        Ok(())
    }
}

impl TerrainRuntime {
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
        let scene = self.physics.walking.as_ref().unwrap_or(&self.physics.world);
        match scene.sweep_ball(origin, radius, delta, Bodies::Fixed) {
            None => target,
            Some(hit) => origin + delta * (hit.fraction - 0.002 / length).clamp(0., 1.),
        }
    }
}
