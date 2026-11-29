use crate::scene::ReflectionCapture;
use glam::DVec3;
use sashiko_renderer::pbr::{Bounds, Frustum, ViewInput};
use std::ops::Range;

struct Node {
    bounds: Bounds,
    entries: Range<usize>,
    children: Option<[usize; 2]>,
}

/// Median-split BVH of influence boxes. A node's closest point gives a
/// lower bound on all descendant scores, including large off-centre volumes.
pub(super) struct Index {
    nodes: Vec<Node>,
    order: Vec<usize>,
    boxes: Vec<Bounds>,
    ranked: Vec<(bool, f64, usize)>,
}

impl Index {
    pub(super) fn new(captures: &[ReflectionCapture], limit: usize) -> Self {
        let mut index = Self {
            nodes: Vec::new(),
            order: (0..captures.len()).collect(),
            boxes: captures
                .iter()
                .map(|c| Bounds::new(c.min, c.max).expect("validated capture bounds"))
                .collect(),
            ranked: Vec::with_capacity(limit + 1),
        };
        index.build(0..captures.len());
        index
    }

    fn build(&mut self, entries: Range<usize>) -> usize {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for &id in &self.order[entries.clone()] {
            let b = self.boxes[id];
            for k in 0..3 {
                lo[k] = lo[k].min(b.min()[k]);
                hi[k] = hi[k].max(b.max()[k]);
            }
        }
        let id = self.nodes.len();
        self.nodes.push(Node {
            bounds: Bounds::new(lo, hi).unwrap(),
            entries: entries.clone(),
            children: None,
        });
        if entries.len() > 8 {
            let axis = (0..3)
                .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
                .unwrap();
            let mid = entries.len() / 2;
            self.order[entries.clone()].select_nth_unstable_by(mid, |&a, &b| {
                self.boxes[a].center()[axis]
                    .total_cmp(&self.boxes[b].center()[axis])
                    .then(a.cmp(&b))
            });
            let split = entries.start + mid;
            let left = self.build(entries.start..split);
            let right = self.build(split..entries.end);
            self.nodes[id].children = Some([left, right]);
        }
        id
    }

    pub(super) fn select(
        &mut self,
        view: ViewInput,
        captures: &[ReflectionCapture],
        limit: usize,
        wanted: &mut Vec<usize>,
    ) {
        let frustum = Frustum::new(view.clip_from_world(), self.nodes[0].bounds);
        let eye = DVec3::from(view.eye().map(f64::from));
        let forward = DVec3::from(view.forward());
        let bound = |b: Bounds| {
            let lo = DVec3::from(b.min().map(f64::from));
            let hi = DVec3::from(b.max().map(f64::from));
            (
                !frustum.overlaps(b),
                eye.distance_squared(eye.clamp(lo, hi)),
            )
        };
        self.ranked.clear();
        // Depth is bounded by median splits of a usize-indexed array.
        let mut stack = [0usize; usize::BITS as usize + 1];
        let mut active = 1;
        while active != 0 {
            active -= 1;
            let node = &self.nodes[stack[active]];
            let minimum = bound(node.bounds);
            if self.ranked.len() == limit && (minimum.0, minimum.1, 0) > self.ranked[limit - 1] {
                continue;
            }
            if let Some([mut a, mut b]) = node.children {
                if bound(self.nodes[a].bounds) > bound(self.nodes[b].bounds) {
                    std::mem::swap(&mut a, &mut b);
                }
                stack[active] = b;
                stack[active + 1] = a;
                active += 2;
                continue;
            }
            for &i in &self.order[node.entries.clone()] {
                let b = self.boxes[i];
                let (hidden, distance) = bound(b);
                let delta = DVec3::from(captures[i].position.map(f64::from)) - eye;
                let half = (DVec3::from(b.max().map(f64::from))
                    - DVec3::from(b.min().map(f64::from)))
                    * 0.5;
                let behind = (-(DVec3::from(b.center().map(f64::from)) - eye).dot(forward)
                    - half.length())
                .max(0.);
                let key = (
                    hidden,
                    distance + 0.125 * delta.length_squared() + 4. * behind * behind,
                    i,
                );
                let at = self.ranked.partition_point(|other| *other < key);
                if at < limit {
                    self.ranked.insert(at, key);
                    self.ranked.truncate(limit);
                }
            }
        }
        wanted.clear();
        wanted.extend(self.ranked.iter().map(|&(_, _, i)| i));
        wanted.sort_unstable();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlobRef, scene::PerspectiveView};

    #[test]
    fn visible_distant_boxes_win_over_close_offscreen_boxes_across_residency_changes() {
        let captures: Vec<_> = (0..80)
            .map(|i| {
                let z = if i < 40 {
                    -2. - i as f32
                } else {
                    60. + (i - 40) as f32
                };
                ReflectionCapture {
                    position: [0., 0., z],
                    min: [-1., -1., z - 0.5],
                    max: [1., 1., z + 0.5],
                    blend_distance: 0.1,
                    radiance_depth: BlobRef::of(&[]),
                }
            })
            .collect();
        let mut index = Index::new(&captures, 3);
        let mut wanted = Vec::with_capacity(3);
        for (direction, expected) in [(1., [40, 41, 42]), (-1., [0, 1, 2])] {
            let pose = PerspectiveView {
                position: [0.; 3],
                forward: [0., 0., direction],
                up: [0., 1., 0.],
                vertical_fov_degrees: 50.,
                mirror_x: false,
            };
            let view = pose.camera([1600, 900], [0.1, 1000.]).unwrap().camera;
            index.select(view, &captures, 3, &mut wanted);
            assert_eq!(wanted, expected);
        }
    }
}
