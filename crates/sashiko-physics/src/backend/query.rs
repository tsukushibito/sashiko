use super::{
    Aabb3, Bodies, Body, BodyId, Hit, Limit, Mesh, PhysicsError, PhysicsWorld, Pose3, Shape, Vec3,
    contacts,
    distance::{self, Round},
    geometry::{Bounds, Cuboid, Frame, Primitive, finite},
    sat,
};

#[inline]
pub(super) fn visit_shape(
    body: &Body,
    mesh: Option<&Mesh>,
    bounds: Bounds,
    mut visit: impl FnMut(usize, Primitive) -> bool,
) -> bool {
    match body.shape {
        Shape::Box(_) => visit(0, Primitive::Box(body.cuboid())),
        Shape::Mesh(_) => visit_mesh(body.pose, mesh.expect("registered mesh"), bounds, visit),
    }
}

// Keep the local-space BVH traversal separate so callers handling a
// box can test it directly, including during repeated segment casts.
fn visit_mesh(
    pose: Pose3,
    mesh: &Mesh,
    bounds: Bounds,
    mut visit: impl FnMut(usize, Primitive) -> bool,
) -> bool {
    let frame = Frame::new(pose);
    let local = frame.local_bounds(bounds);
    // Account for rounding in the forward and inverse transforms.
    let pad = 8.
        * f32::EPSILON
        * (1.
            + local
                .lo
                .to_array()
                .into_iter()
                .chain(local.hi.to_array())
                .map(f32::abs)
                .fold(0., f32::max));
    mesh.tree.query(local.expanded(pad)).all(|index| {
        visit(
            index,
            Primitive::Triangle(mesh.triangles[index].transformed(frame)),
        )
    })
}

#[derive(Clone, Copy, Debug)]
pub struct RayQuery {
    pub origin: Vec3,
    pub delta: Vec3,
    pub bodies: Bodies,
}

impl PhysicsWorld {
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
        test: impl Fn(Primitive) -> Option<(f32, Vec3, Vec3)>,
    ) -> Option<Hit> {
        let mut best = None;
        let mut best_key = None;
        self.visit_bodies(bounds, bodies, |body| {
            visit_shape(
                body,
                self.meshes[body.key.slot].as_deref(),
                bounds,
                |index, shape| {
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
                },
            )
        });
        best
    }

    /// A solid segment cast. The normal is zero for an interior origin.
    pub fn ray(&self, origin: Vec3, delta: Vec3, bodies: Bodies) -> Option<Hit> {
        if !finite(origin) || !finite(delta) || !finite(origin + delta) {
            return None;
        }
        let bounds = Bounds::around(origin, Vec3::ZERO).swept(delta);
        self.first(bounds, bodies, |shape| {
            let (t, n) = distance::ray(origin, delta, shape)?;
            Some((t, origin + delta * t, n))
        })
    }

    /// Writes results by input index, independent of scheduling.
    pub fn rays(&self, input: &[RayQuery], output: &mut [Option<Hit>]) -> Result<(), PhysicsError> {
        let out = output
            .get_mut(..input.len())
            .ok_or(PhysicsError::Capacity(Limit::Results))?;
        let cast = |q: &RayQuery| self.ray(q.origin, q.delta, q.bodies);
        if let Some(team) = &self.workers {
            team.with(|jobs| {
                jobs.scope(|s| {
                    s.for_each_chunk_mut(out, 16.try_into().unwrap(), |start, chunk| {
                        for (item, q) in chunk.iter_mut().zip(&input[start..]) {
                            *item = cast(q);
                        }
                    });
                })
            });
        } else {
            for (item, q) in out.iter_mut().zip(input) {
                *item = cast(q);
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

    pub(super) fn sweep_round(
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
            |shape| {
                let (t, c) = round.cast(delta, shape, stop_inside)?;
                Some((t, c.point, c.normal))
            },
        )
    }

    pub(super) fn penetration(&self, round: Round, bodies: Bodies) -> Option<(f32, Vec3)> {
        let hit = self.first(round.bounds(), bodies, |shape| {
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
        self.first(a.bounds().swept(delta), bodies, |shape| {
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
            visit_shape(
                b,
                self.meshes[b.key.slot].as_deref(),
                query.bounds(),
                |_, shape| sat::cast(query, Vec3::ZERO, shape, 0.).is_none(),
            )
        })
    }
}
