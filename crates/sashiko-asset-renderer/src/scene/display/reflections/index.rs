use crate::scene::ReflectionCapture;
use glam::DVec3;
use sashiko_renderer_pbr::pbr::{Bounds, Frustum, ViewInput};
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
        let clip = glam::Mat4::from_cols_array_2d(&view.clip_from_world()).as_dmat4();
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
                // A broad box may intersect the eye while its capture only sees a different room.
                // Score the fitted surfaces visible in this frustum; keep the box metric for authored catalogs.
                let mut receiver_distance = f64::INFINITY;
                for receiver in &captures[i].receivers {
                    let p = DVec3::from(receiver.map(f64::from));
                    let q = clip * p.extend(1.);
                    if q.w > 0.
                        && q.x.abs() <= q.w
                        && q.y.abs() <= q.w
                        && (0. ..=q.w).contains(&q.z)
                    {
                        receiver_distance = receiver_distance.min(eye.distance_squared(p));
                    }
                }
                let local = if captures[i].receivers.is_empty() {
                    0.125 * delta.length_squared()
                } else if receiver_distance.is_finite() {
                    0.0625 * receiver_distance + 0.015625 * delta.length_squared()
                } else {
                    delta.length_squared()
                };
                let key = (hidden, distance + local + 4. * behind * behind, i);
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
    use crate::{
        BlobRef,
        scene::{PerspectiveView, RenderCamera},
    };

    #[test]
    fn visible_receivers_distinguish_overlapping_influence_boxes() {
        let capture = |z, receiver| ReflectionCapture {
            position: [0., 0., z],
            min: [-10.; 3],
            max: [10.; 3],
            blend_distance: 1.,
            radiance_depth: BlobRef::of(&[]),
            receivers: vec![receiver],
        };
        let captures = [capture(-2., [0., 0., -5.]), capture(3., [0., 0., 5.])];
        let mut index = Index::new(&captures, 1);
        let mut wanted = Vec::with_capacity(1);
        for (z, expected) in [(1., 1), (-1., 0)] {
            let pose = PerspectiveView {
                position: [0.; 3],
                forward: [0., 0., z],
                up: [0., 1., 0.],
                vertical_fov_degrees: 50.,
                mirror_x: false,
            };
            index.select(
                pose.camera([640, 360], [0.1, 100.]).unwrap().camera,
                &captures,
                1,
                &mut wanted,
            );
            assert_eq!(wanted, [expected]);
        }
    }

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
                    receivers: Vec::new(),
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
