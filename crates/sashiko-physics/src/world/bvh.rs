//! A flat binary tree in preorder. A missed node skips its whole subtree.
//! Traversal needs no temporary storage, even for queries nested inside a job.
use super::{Body, Shape, digest};
use crate::{
    PhysicsError,
    collision::{Bounds, Frame, Primitive, Triangle, finite, unit},
    config::reserved,
};
use sashiko_math::{Pose3, Vec3};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Node {
    bounds: Bounds,
    end: usize,
    leaf: Option<usize>,
}

#[derive(Default)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    leaves: Vec<(usize, Bounds)>,
}

impl Tree {
    pub fn prepare(capacity: usize) -> Result<Self, PhysicsError> {
        Ok(Self {
            nodes: reserved(capacity.checked_mul(2).ok_or(PhysicsError::Allocation)?)?,
            leaves: reserved(capacity)?,
        })
    }

    pub fn rebuild(&mut self, items: impl Iterator<Item = (usize, Bounds)>) {
        self.leaves.clear();
        self.nodes.clear();
        self.leaves.extend(items);
        if !self.leaves.is_empty() {
            Self::partition(&mut self.nodes, &mut self.leaves);
        }
    }

    fn partition(nodes: &mut Vec<Node>, leaves: &mut [(usize, Bounds)]) {
        let at = nodes.len();
        let (_, first) = leaves[0];
        if leaves.len() == 1 {
            nodes.push(Node {
                bounds: first,
                end: at + 1,
                leaf: Some(leaves[0].0),
            });
            return;
        }
        let bounds = leaves.iter().skip(1).fold(first, |b, &(_, x)| b.union(x));
        let size = bounds.hi - bounds.lo;
        let axis = (1..3).fold(0, |i, j| if size[j] > size[i] { j } else { i });
        // Isolate scene-sized colliders only at the root. Otherwise a
        // floor makes every ancestor along its path a candidate for
        // every query that reaches the floor. Both subtrees stay balanced.
        let mut mid = 0;
        if at == 0 {
            let limit = size[axis] * 0.5;
            for i in 0..leaves.len() {
                let b = leaves[i].1;
                let span = b.hi - b.lo;
                if span.x().max(span.y()).max(span.z()) >= limit {
                    leaves.swap(mid, i);
                    mid += 1;
                }
            }
        }
        if mid == 0 || mid == leaves.len() {
            mid = leaves.len() / 2;
            leaves.select_nth_unstable_by(mid, |(i, a), (j, b)| {
                a.center()[axis].total_cmp(&b.center()[axis]).then(i.cmp(j))
            });
        }
        nodes.push(Node {
            bounds,
            end: 0,
            leaf: None,
        });
        let (left, right) = leaves.split_at_mut(mid);
        Self::partition(nodes, left);
        Self::partition(nodes, right);
        nodes[at].end = nodes.len();
    }

    // The solver owns a separate set of swept bounds so failures cannot
    // change the query tree. Only topology changes need to copy the nodes.
    pub fn copy_topology(&mut self, source: &Tree) {
        self.nodes.clone_from(&source.nodes);
    }

    // For moving leaves with unchanged topology. Interior bounds are computed
    // after their children, so a moving body never leaves a stale ancestor.
    pub fn refit(&mut self, bounds: impl Fn(usize) -> Option<Bounds>) {
        // In reverse preorder the closest updated descendant is inside
        // this subtree iff its index precedes the end of the subtree.
        let mut changed = self.nodes.len();
        for i in (0..self.nodes.len()).rev() {
            self.nodes[i].bounds = if let Some(index) = self.nodes[i].leaf {
                let Some(bounds) = bounds(index) else {
                    continue;
                };
                bounds
            } else if changed >= self.nodes[i].end {
                continue;
            } else {
                let left = self.nodes[i + 1];
                left.bounds.union(self.nodes[left.end].bounds)
            };
            changed = i;
        }
    }

    pub fn query(&self, bounds: Bounds) -> impl Iterator<Item = usize> + '_ {
        // One inclusive overlap test for all axes. The unused lane
        // compares equal so touching faces and point bounds still count.
        let v = |p: Vec3| glam::Vec4::new(p.x(), p.y(), p.z(), 0.);
        let lo = v(bounds.lo);
        let hi = v(bounds.hi);
        let mut next = 0;
        std::iter::from_fn(move || {
            while let Some(node) = self.nodes.get(next) {
                if !(v(node.bounds.lo).cmple(hi) & v(node.bounds.hi).cmpge(lo)).all() {
                    next = node.end;
                    continue;
                }
                next += 1;
                if let Some(index) = node.leaf {
                    return Some(index);
                }
            }
            None
        })
    }
}

pub(super) struct Mesh {
    pub digest: u64,
    triangles: Vec<Triangle>,
    tree: Tree,
    pub bounds: Bounds,
}

impl Mesh {
    pub fn prepare(vertices: &[Vec3], faces: &[[u32; 3]]) -> Result<Self, PhysicsError> {
        Self::prepare_after(vertices, faces, None)
    }

    pub(super) fn prepare_after(
        vertices: &[Vec3],
        faces: &[[u32; 3]],
        old: Option<&Self>,
    ) -> Result<Self, PhysicsError> {
        if faces.is_empty() || !vertices.iter().all(|&p| finite(p)) {
            return Err(PhysicsError::InvalidGeometry);
        }
        let vertex = |i: u32| {
            vertices
                .get(i as usize)
                .copied()
                .ok_or(PhysicsError::InvalidGeometry)
        };
        let mut triangles = reserved(faces.len())?;
        for &[a, b, c] in faces {
            let tri = Triangle([vertex(a)?, vertex(b)?, vertex(c)?]);
            if unit(tri.normal()).is_none() {
                return Err(PhysicsError::InvalidGeometry);
            }
            triangles.push(tri);
        }
        // Only an unchanged XZ footprint in exactly the same face order
        // can use the previous partition. Never mutate the live query tree.
        let tree = if let Some(prior) = old.filter(|m| {
            m.triangles.len() == triangles.len()
                && m.triangles.iter().zip(&triangles).all(|(a, b)| {
                    a.0.iter()
                        .zip(&b.0)
                        .all(|(p, q)| p.x() == q.x() && p.z() == q.z())
                })
        }) {
            let mut tree = Tree {
                nodes: reserved(prior.tree.nodes.len())?,
                leaves: Vec::new(),
            };
            tree.copy_topology(&prior.tree);
            tree.refit(|i| (prior.triangles[i].0 != triangles[i].0).then(|| triangles[i].bounds()));
            tree
        } else {
            let mut tree = Tree::prepare(faces.len())?;
            tree.rebuild(triangles.iter().enumerate().map(|(i, t)| (i, t.bounds())));
            tree.leaves = Vec::new();
            tree
        };
        Ok(Self {
            digest: digest::mesh(&triangles),
            triangles,
            bounds: tree.nodes[0].bounds,
            tree,
        })
    }
}

// Queries, contact generation and snapshot loading share the same primitive
// numbering: one box at index zero or triangles in the original mesh order.
impl Body {
    pub(super) fn primitive_count(&self, meshes: &[Option<Arc<Mesh>>]) -> usize {
        meshes[self.key.slot]
            .as_ref()
            .map_or(1, |mesh| mesh.triangles.len())
    }

    pub(super) fn primitive(&self, meshes: &[Option<Arc<Mesh>>], index: usize) -> Primitive {
        if let Some(mesh) = &meshes[self.key.slot] {
            Primitive::Triangle(mesh.triangles[index].transformed(Frame::new(self.pose)))
        } else {
            Primitive::Box(self.cuboid())
        }
    }

    #[inline]
    pub(super) fn visit_shape(
        &self,
        meshes: &[Option<Arc<Mesh>>],
        bounds: Bounds,
        mut visit: impl FnMut(usize, Primitive) -> bool,
    ) -> bool {
        match self.shape {
            Shape::Box(_) => visit(0, Primitive::Box(self.cuboid())),
            Shape::Mesh(_) => {
                let mesh = meshes[self.key.slot].as_ref().expect("registered mesh");
                visit_mesh(self.pose, mesh, bounds, visit)
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_bounds_and_moving_leaves_match_brute_force() {
        let mut tree = Tree::prepare(257).unwrap();
        let mut bodies: Vec<_> = (0..257)
            .map(|i| {
                Bounds::around(
                    Vec3::new((i % 11) as f32, (i % 17) as f32, (i % 7) as f32),
                    Vec3::ONE * (i % 4) as f32,
                )
            })
            .collect();
        tree.rebuild(bodies.iter().copied().enumerate());
        for n in 0..3 {
            if n > 0 {
                for b in bodies.iter_mut().step_by(3) {
                    *b = b.translated(Vec3::Y * -10.);
                }
                tree.refit(|i| i.is_multiple_of(3).then_some(bodies[i]));
            }
            for query in bodies.iter().step_by(5) {
                let mut found: Vec<_> = tree.query(*query).collect();
                found.sort_unstable();
                let expected: Vec<_> = bodies
                    .iter()
                    .enumerate()
                    .filter_map(|(i, b)| b.overlaps(*query).then_some(i))
                    .collect();
                assert_eq!(found, expected);
            }
        }
    }
}
