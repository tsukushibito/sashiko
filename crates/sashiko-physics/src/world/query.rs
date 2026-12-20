//! Queries observe the last published pose, including edits not indexed yet.
mod character;

use super::{Body, BodyId, ColliderId, PhysicsWorld};
use crate::{
    Limit, PhysicsError,
    collision::{
        Bounds, Cuboid, Primitive, contacts,
        distance::{self, Round},
        finite, sat,
    },
};
pub use character::{CapsuleMotor, CharacterMove};
use sashiko_math::{Aabb3, Pose3, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bodies {
    All,
    Fixed,
    Dynamic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub collider: ColliderId,
    /// Fraction of the input displacement, in [0, 1].
    pub fraction: f32,
    pub normal: Vec3,
    pub point: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct RayQuery {
    pub origin: Vec3,
    pub delta: Vec3,
    pub bodies: Bodies,
}

impl RayQuery {
    pub(crate) fn valid(self) -> bool {
        finite(self.origin) && finite(self.delta) && finite(self.origin + self.delta)
    }

    // A long oblique pick can span most of the map. Clip the search box
    // to the portion of the segment inside each static mesh's slabs. The
    // actual intersection still uses the original ray and tie-break order.
    fn mesh_bounds(self, mesh: Bounds, full: Bounds) -> Option<Bounds> {
        let scale = full
            .lo
            .to_array()
            .into_iter()
            .chain(full.hi.to_array())
            .map(f32::abs)
            .fold(1., f32::max);
        let pad = 16. * f32::EPSILON * scale;
        let mesh = mesh.expanded(pad);
        let mut near = 0.0_f32;
        let mut far = 1.0_f32;
        for i in 0..3 {
            let d = self.delta[i];
            if d != 0. {
                let a = (mesh.lo[i] - self.origin[i]) / d;
                let b = (mesh.hi[i] - self.origin[i]) / d;
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }
        if near > far {
            return None;
        }
        let at = |t| Bounds::around(self.origin + self.delta * t, Vec3::ZERO);
        Some(at(near).union(at(far)).expanded(pad))
    }
}

impl PhysicsWorld {
    // Resolve slots here so a batch only needs stable keys, collision primitives
    // and the dynamic flag. Sort in the same tie-break order as first().
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    pub(crate) fn ordered_ray_primitives(
        &self,
        order: &mut Vec<(super::BodyKey, usize)>,
        limit: usize,
    ) -> Result<impl ExactSizeIterator<Item = (Primitive, bool)>, PhysicsError> {
        order.clear();
        let limit = limit.min(order.capacity());
        for body in self.state.slots.iter().flatten() {
            let count = body.primitive_count(&self.meshes);
            if count > limit - order.len() {
                return Err(PhysicsError::Capacity(Limit::Primitives));
            }
            order.extend((0..count).map(|index| (body.key, index)));
        }
        order.sort_unstable();
        Ok(order.iter().map(|&(key, index)| {
            let body = self.state.slots[key.slot].as_ref().unwrap();
            (body.primitive(&self.meshes, index), body.dynamic())
        }))
    }

    fn visit_bodies(
        &self,
        bounds: Bounds,
        bodies: Bodies,
        mut visit: impl FnMut(&Body) -> bool,
    ) -> bool {
        if self.dirty {
            self.state
                .slots
                .iter()
                .flatten()
                .all(|b| !b.matches(bodies) || !b.bounds().overlaps(bounds) || visit(b))
        } else {
            self.tree.query(bounds).all(|i| {
                let b = self.state.slots[i].as_ref().unwrap();
                !b.matches(bodies) || visit(b)
            })
        }
    }

    fn first(
        &self,
        bounds: Bounds,
        bodies: Bodies,
        ray: Option<RayQuery>,
        test: impl Fn(Primitive) -> Option<(f32, Vec3, Vec3)>,
    ) -> Option<Hit> {
        let mut best = None;
        let mut best_key = None;
        self.visit_bodies(bounds, bodies, |body| {
            let bounds = match (ray, body.shape) {
                (Some(ray), super::Shape::Mesh(mesh)) if body.pose == Pose3::IDENTITY => {
                    let Some(clipped) = ray.mesh_bounds(mesh, bounds) else {
                        return true;
                    };
                    clipped
                }
                _ => bounds,
            };
            body.visit_shape(&self.meshes, bounds, |index, shape| {
                if let Some((fraction, point, normal)) = test(shape) {
                    let key = (fraction, body.key, index);
                    if best_key.is_none_or(|previous| key < previous) {
                        best_key = Some(key);
                        best = Some(Hit {
                            collider: BodyId {
                                world: self.id,
                                key: body.key,
                            }
                            .collider(),
                            fraction,
                            point,
                            normal,
                        });
                    }
                }
                true
            })
        });
        best
    }

    /// A solid segment cast. The normal is zero for an interior origin.
    pub fn ray(&self, origin: Vec3, delta: Vec3, bodies: Bodies) -> Option<Hit> {
        self.cast_ray(RayQuery {
            origin,
            delta,
            bodies,
        })
    }

    fn cast_ray(&self, query: RayQuery) -> Option<Hit> {
        if !query.valid() {
            return None;
        }
        let RayQuery {
            origin,
            delta,
            bodies,
        } = query;
        let bounds = Bounds::around(origin, Vec3::ZERO).swept(delta);
        self.first(bounds, bodies, Some(query), |shape| {
            let (t, n) = distance::ray(origin, delta, shape)?;
            Some((t, origin + delta * t, n))
        })
    }

    /// Writes results by input index, independent of scheduling.
    pub fn rays(&self, input: &[RayQuery], output: &mut [Option<Hit>]) -> Result<(), PhysicsError> {
        let out = output
            .get_mut(..input.len())
            .ok_or(PhysicsError::Capacity(Limit::Results))?;
        if let Some(team) = &self.workers {
            team.with(|jobs| {
                jobs.scope(|s| {
                    s.for_each_chunk_mut(out, 16.try_into().unwrap(), |start, chunk| {
                        for (item, q) in chunk.iter_mut().zip(&input[start..]) {
                            *item = self.cast_ray(*q);
                        }
                    });
                })
            });
        } else {
            for (item, q) in out.iter_mut().zip(input) {
                *item = self.cast_ray(*q);
            }
        }
        Ok(())
    }

    /// A sphere cast started inside an obstacle stops immediately, even when moving out.
    pub fn sweep_ball(
        &self,
        origin: Vec3,
        radius: f32,
        delta: Vec3,
        bodies: Bodies,
    ) -> Option<Hit> {
        if !radius.is_finite() || radius <= 0. {
            return None;
        }
        self.sweep_round(
            Round {
                center: origin,
                spine: 0.,
                radius,
            },
            delta,
            bodies,
            true,
        )
    }

    fn sweep_round(
        &self,
        round: Round,
        delta: Vec3,
        bodies: Bodies,
        stop_inside: bool,
    ) -> Option<Hit> {
        if !finite(round.center) || !finite(delta) || !finite(round.center + delta) {
            return None;
        }
        self.first(
            round.bounds().swept(delta).expanded(2.0e-6),
            bodies,
            None,
            |shape| {
                let (t, c) = round.cast(delta, shape, stop_inside)?;
                Some((t, c.point, c.normal))
            },
        )
    }

    fn penetration(&self, round: Round, bodies: Bodies) -> Option<(f32, Vec3)> {
        let hit = self.first(round.bounds(), bodies, None, |shape| {
            let c = round.distance(shape);
            (c.distance < -1.0e-5).then_some((c.distance, c.point, c.normal))
        })?;
        Some((-hit.fraction, hit.normal))
    }

    pub fn sweep_box(&self, bounds: Aabb3, delta: Vec3, bodies: Bodies) -> Option<Hit> {
        if !finite(delta) || !finite(bounds.center() + delta) {
            return None;
        }
        let a = Cuboid::new(
            Pose3::from_translation(bounds.center()),
            bounds.half_extents(),
        );
        self.first(a.bounds().swept(delta), bodies, None, |shape| {
            let hit = sat::cast(a, delta, shape, 0.)?;
            if hit.time == 0. && delta.dot(hit.axis.normal) >= 0. {
                return None;
            }
            let mut moved = a;
            let normal = hit.axis.normal;
            let travel = delta * hit.time;
            moved.frame.center += travel;
            let patch = contacts::patch(
                moved,
                shape,
                normal,
                hit.axis.feature,
                0.,
                hit.axis.gap + travel.dot(normal),
            );
            let witness = patch.points[..patch.count]
                .iter()
                .min_by(|a, b| a.gap.total_cmp(&b.gap))?;
            Some((
                hit.time,
                witness.point - normal * (0.5 * witness.gap),
                normal,
            ))
        })
    }

    /// Conservative broad phase over the entire translation, including endpoints.
    pub fn box_path_may_hit(&self, bounds: Aabb3, delta: Vec3, bodies: Bodies) -> bool {
        let swept = Bounds::around(bounds.center(), bounds.half_extents()).swept(delta);
        !self.visit_bodies(swept, bodies, |_| false)
    }

    pub fn overlaps_box(&self, bounds: Aabb3, bodies: Bodies) -> bool {
        let query = Cuboid::new(
            Pose3::from_translation(bounds.center()),
            bounds.half_extents(),
        );
        !self.visit_bodies(query.bounds(), bodies, |b| {
            b.visit_shape(&self.meshes, query.bounds(), |_, shape| {
                sat::cast(query, Vec3::ZERO, shape, 0.).is_none()
            })
        })
    }
}
