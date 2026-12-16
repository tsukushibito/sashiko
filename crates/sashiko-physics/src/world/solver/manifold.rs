//! Convert geometric contact patches into constraints, preserving matched impulses.
use super::{Body, Manifold, Mesh, PATCH_DEPTH, Pair, Point, SKIN, SLEEP, SUBSTEPS, relative};
use crate::{
    collision::{contacts, length, sat},
    world::Shape,
};
use sashiko_math::Vec3;
use std::sync::Arc;

pub(super) fn separation_target(gap: f32, dt: f32) -> f32 {
    if gap > 0. {
        -(gap - SKIN * 0.5).max(0.) / dt
    } else {
        ((-gap - SKIN * 0.5) * 0.15 / dt).clamp(0., 3.)
    }
}

// Speculate on motion of a corner against an immovable support. The arc
// length from the initial angular speed covers the corner displacement for
// modest rotations. Large rotations are outside the translation CCD model.
// A short arc already fits inside the contact patch's ordinary depth.
pub(super) fn angular_reach(b: &Body, dt: f32) -> f32 {
    let v = b.spin.dot(b.spin);
    if v == 0. {
        return 0.;
    }
    let Shape::Box(h) = b.shape else {
        return 0.;
    };
    let reach = length(h) * (v.sqrt() * dt).min(0.4);
    if reach > PATCH_DEPTH { reach } else { 0. }
}

pub(super) fn collide(
    pair: Pair,
    a: &Body,
    b: &Body,
    meshes: &[Option<Arc<Mesh>>],
    dt: f32,
    old: Option<&Manifold>,
) -> Option<Manifold> {
    create::<false>(pair, a, b, meshes, dt, old)
}
pub(super) fn create<const TEMP: bool>(
    pair: Pair,
    a: &Body,
    b: &Body,
    meshes: &[Option<Arc<Mesh>>],
    dt: f32,
    old: Option<&Manifold>,
) -> Option<Manifold> {
    let target = b.primitive(meshes, pair.index);
    let mut shape = a.cuboid();
    let delta = (a.velocity - b.velocity) * dt;
    let rotation = if b.dynamic() {
        0.
    } else {
        angular_reach(a, dt)
    };
    // Keep the linear sweep's feature whenever it hits. Otherwise a
    // rotating corner must actually be closing the gap to qualify.
    let (impact, angular) = match sat::cast(shape, delta, target, SKIN) {
        Some(hit) => (hit, false),
        None if rotation > 0. => (sat::cast(shape, delta, target, SKIN + rotation)?, true),
        None => return None,
    };
    let travel = delta * impact.time;
    shape.frame.center += travel;
    let n = impact.axis.normal;
    // The vertex nearest the face can change during rotation. Keep
    // incident vertices within reach of the plane at the end of the step.
    let mut patch = contacts::patch(
        shape,
        target,
        n,
        impact.axis.feature,
        if rotation > 0. {
            PATCH_DEPTH + rotation + (travel.dot(n) - delta.dot(n)).max(0.)
        } else {
            PATCH_DEPTH
        },
        impact.axis.gap + travel.dot(n),
    );
    if angular
        && !patch.points[..patch.count].iter().any(|w| {
            let arm = w.point - shape.frame.center;
            let speed = (a.velocity + a.spin.cross(arm) - b.velocity).dot(n);
            w.gap - travel.dot(n) + speed * dt <= SKIN
        })
    {
        return None;
    }
    let translation_only = a.inv_inertia == Vec3::ZERO && b.inv_inertia == Vec3::ZERO;
    // All coplanar witnesses constrain the same translational speed.
    // A speculative bounce may be attached to one particular anchor;
    // keep the full matching step in that case.
    if translation_only
        && patch.count > 1
        && patch.points[1..patch.count]
            .iter()
            .all(|w| w.gap == patch.points[0].gap)
        && old.is_none_or(|m| m.points[..m.len].iter().all(|p| p.rebound == 0.))
    {
        patch.points[0] = patch.points[patch.count - 1];
        patch.count = 1;
    }
    let restitution = a.material.restitution.max(b.material.restitution);
    let mut points = [Point::default(); 4];
    let mut matched = 0u8;
    for (p, witness) in points.iter_mut().zip(&patch.points[..patch.count]) {
        let arms = [
            witness.point - shape.frame.center,
            witness.point - b.pose.translation,
        ];
        let gap = witness.gap - travel.dot(n);
        let speed = relative(a, b, arms).dot(n);
        let substep = if TEMP { dt / f32::from(SUBSTEPS) } else { dt };
        let mut target = separation_target(gap, substep);
        if !TEMP && speed < -0.7 && restitution > 0. {
            if gap <= SKIN {
                target = target.max(-speed * restitution);
            } else if speed < target {
                // A speculative constraint brakes to the impact point first.
                // Preserve the incident speed for the following contact.
                p.rebound = -speed * restitution;
            }
        }
        p.arms = arms;
        p.gap = gap;
        p.target = target;
        if let Some(cache) = old.filter(|m| m.normal.dot(n) > 0.98) {
            // Match each old anchor at most once. The previous world-space
            // offsets are translation invariant, including origin rebasing.
            let mut nearest = 0.02f32.powi(2);
            let mut index = None;
            for (i, last) in cache.points[..cache.len].iter().enumerate() {
                if matched & (1 << i) != 0 {
                    continue;
                }
                let d =
                    arms[0].distance_squared(last.arms[0]) + arms[1].distance_squared(last.arms[1]);
                if d < nearest {
                    nearest = d;
                    index = Some(i);
                }
            }
            if let Some(i) = index {
                matched |= 1 << i;
                if !TEMP && gap <= SKIN && speed <= 0. && cache.points[i].rebound > 0. {
                    p.target = p.target.max(cache.points[i].rebound);
                }
                p.normal_impulse = cache.points[i].normal_impulse;
                let f = cache.points[i].friction_impulse;
                // During sleep there is no new tangential motion. Repeated
                // projection onto the same plane can slowly round the cache
                // away even for completely immobile supports.
                p.friction_impulse = if a.quiet >= SLEEP
                    && (!b.dynamic() || b.quiet >= SLEEP)
                    && b.target.is_none()
                    && n == cache.normal
                {
                    f
                } else {
                    f - n * f.dot(n)
                };
            }
        }
    }
    // All points on a translation-only pair constrain the same degrees of
    // freedom. Keep just the tightest one, including on sloping triangles.
    let mut len = patch.count;
    if translation_only && len > 1 {
        let i = (0..len)
            .max_by(|&i, &j| points[i].target.total_cmp(&points[j].target))
            .unwrap();
        points.swap(0, i);
        len = 1;
    }
    Some(Manifold {
        pair: pair.ids,
        index: pair.index,
        normal: n,
        friction: (a.material.friction * b.material.friction).sqrt(),
        points,
        len,
        reusable: false,
    })
}
