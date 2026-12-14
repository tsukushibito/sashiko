//! An impact can redirect a body into a fixed surface outside its original
//! sweep. Limit the resulting penetration after the last integration. The
//! next contact search handles velocity, friction and event transitions.
use super::super::{SKIN, Tree, finite, query, sat};
use super::{Arc, Body, Mesh, Vec3};
use crate::backend::Bounds;

pub(super) struct Supports<'a> {
    initial: &'a [Option<Body>],
    meshes: &'a [Option<Arc<Mesh>>],
    tree: &'a Tree,
    // Avoid traversing a tree full of dynamic boxes for a lone floor.
    small: [Option<(&'a Body, Bounds)>; 8],
    indexed: bool,
}

impl<'a> Supports<'a> {
    pub(super) fn new(
        initial: &'a [Option<Body>],
        meshes: &'a [Option<Arc<Mesh>>],
        tree: &'a Tree,
    ) -> Self {
        let mut fixed = initial.iter().flatten().filter(|b| !b.dynamic());
        let small = std::array::from_fn(|_| fixed.next().map(|b| (b, b.bounds())));
        Self {
            initial,
            meshes,
            tree,
            small,
            indexed: fixed.next().is_some(),
        }
    }

    pub(super) fn correct(&self, body: &mut Body) -> bool {
        if self.small[0].is_none() {
            return true;
        }
        let current = body.cuboid();
        let half = current.half;
        let tolerance = SKIN.min(half.x().min(half.y()).min(half.z()) * 0.25);
        let bounds = current.bounds().expanded(-tolerance);
        let mut shift = 0.;
        let mut direction = Vec3::ZERO;
        let mut best = None;
        let mut visit = |fixed: &Body| {
            let mesh = self.meshes[fixed.key.slot].as_deref();
            query::visit_shape(fixed, mesh, bounds, |index, other| {
                let Some(hit) = sat::cast(current, Vec3::ZERO, other, 0.) else {
                    return true;
                };
                if hit.axis.gap >= -tolerance {
                    return true;
                }
                // Only undo inward travel of the support point along this
                // axis. Leave pre-existing overlap to the contact solver.
                let n = hit.axis.normal;
                let old = self.initial[body.key.slot].as_ref().unwrap().cuboid();
                let travel = (old.frame.center - current.frame.center).dot(n)
                    + (current.radius(n) - old.radius(n));
                let amount = (-tolerance - hit.axis.gap).min(travel);
                // A single projection avoids summing the same correction
                // at mesh seams. Break ties independently of BVH order.
                let key = (fixed.key, index);
                if amount > shift || amount == shift && best.is_some_and(|k| key < k) {
                    shift = amount;
                    direction = n;
                    best = Some(key);
                }
                true
            });
        };
        if self.indexed {
            // Fixed bodies have no prescribed motion on the temporal path.
            // Their original broad-phase envelopes still enclose them.
            for slot in self.tree.query(bounds) {
                let fixed = self.initial[slot].as_ref().unwrap();
                if !fixed.dynamic() && fixed.bounds().overlaps(bounds) {
                    visit(fixed);
                }
            }
        } else {
            for &(fixed, region) in self.small.iter().map_while(Option::as_ref) {
                if region.overlaps(bounds) {
                    visit(fixed);
                }
            }
        }
        if shift > 0. {
            body.pose.translation += direction * shift;
            return finite(body.pose.translation);
        }
        true
    }
}
