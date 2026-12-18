use super::geometry::{Face, Island};
use glam::{Vec2, Vec3};

const MIN_FACES: usize = 16;
const LEAF_SIZE: usize = 6;

#[derive(Clone, Copy)]
struct Bounds {
    lo: Vec2,
    hi: Vec2,
}

impl Bounds {
    fn face(face: &Face) -> Self {
        let [a, b, c] = face.uv;
        let ab = b - a;
        let ac = c - a;
        let det = ab.perp_dot(ac).abs();
        let span = ab.abs().max_element() + ac.abs().max_element();
        // Both the query and vertices are in the unit square. Cross-product
        // roundoff in a barycentric weight scales as eps * span / |det|;
        // converting that error back to UV costs a second factor of span.
        // Keep uncertain candidates, including the whole domain for singular faces.
        let pad = if det.is_normal() {
            (64. * f32::EPSILON * (span * span / det).max(1.)).min(1.)
        } else {
            1.
        };
        Self {
            lo: a.min(b).min(c) - pad,
            hi: a.max(b).max(c) + pad,
        }
    }

    fn distance_squared(self, uv: Vec2, extent: Vec2) -> f32 {
        let offset = (self.lo - uv).max(uv - self.hi).max(Vec2::ZERO);
        (offset * extent).length_squared()
    }
}

enum Children {
    Leaf { begin: usize, end: usize },
    Branch { left: usize, right: usize },
}

struct Node {
    bounds: Bounds,
    children: Children,
}

pub(super) struct UvIndex {
    nodes: Vec<Node>,
    faces: Vec<usize>,
}

impl UvIndex {
    pub fn new(chart: &Island) -> Option<Self> {
        if chart.faces.len() < MIN_FACES {
            return None;
        }
        let bounds: Vec<_> = chart.faces.iter().map(Bounds::face).collect();
        let mut faces: Vec<_> = (0..bounds.len()).collect();
        let mut nodes = Vec::new();
        Self::build(&mut nodes, &mut faces, &bounds, 0);
        Some(Self { nodes, faces })
    }

    fn build(nodes: &mut Vec<Node>, faces: &mut [usize], boxes: &[Bounds], begin: usize) -> usize {
        let mut bounds = boxes[faces[0]];
        for &id in &faces[1..] {
            bounds.lo = bounds.lo.min(boxes[id].lo);
            bounds.hi = bounds.hi.max(boxes[id].hi);
        }
        let index = nodes.len();
        nodes.push(Node {
            bounds,
            children: Children::Leaf {
                begin,
                end: begin + faces.len(),
            },
        });
        if faces.len() > LEAF_SIZE {
            let span = bounds.hi - bounds.lo;
            let axis = usize::from(span.y > span.x);
            let middle = faces.len() / 2;
            let center = |id: usize| boxes[id].lo[axis] + boxes[id].hi[axis];
            faces.select_nth_unstable_by(middle, |&a, &b| {
                center(a).total_cmp(&center(b)).then(a.cmp(&b))
            });
            let (low, high) = faces.split_at_mut(middle);
            let left = Self::build(nodes, low, boxes, begin);
            let right = Self::build(nodes, high, boxes, begin + middle);
            nodes[index].children = Children::Branch { left, right };
        }
        index
    }

    pub fn heap_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>() + self.faces.capacity() * size_of::<usize>()
    }

    pub fn receiver<'a>(&self, chart: &'a Island, uv: Vec2) -> (&'a Face, Vec3) {
        let mut hit = (usize::MAX, Vec3::X);
        self.containing(0, chart, uv, &mut hit);
        if hit.0 == usize::MAX {
            hit.0 = 0;
            let mut best = f32::INFINITY;
            self.nearest(0, chart, uv, &mut best, &mut hit);
        }
        (&chart.faces[hit.0], hit.1)
    }

    fn containing(&self, index: usize, chart: &Island, uv: Vec2, hit: &mut (usize, Vec3)) {
        let node = &self.nodes[index];
        if uv.cmplt(node.bounds.lo).any() || uv.cmpgt(node.bounds.hi).any() {
            return;
        }
        match node.children {
            Children::Leaf { begin, end } => {
                for &id in &self.faces[begin..end] {
                    if id < hit.0
                        && let Some(bary) = chart.faces[id].containing_barycentric(uv)
                    {
                        *hit = (id, bary);
                    }
                }
            }
            Children::Branch { left, right } => {
                self.containing(left, chart, uv, hit);
                self.containing(right, chart, uv, hit);
            }
        }
    }

    fn nearest(
        &self,
        index: usize,
        chart: &Island,
        uv: Vec2,
        best: &mut f32,
        hit: &mut (usize, Vec3),
    ) {
        match self.nodes[index].children {
            Children::Leaf { begin, end } => {
                for &id in &self.faces[begin..end] {
                    let (dist, bary) = chart.faces[id].nearest_edge(uv, chart.extent);
                    if dist < *best || (dist == *best && id < hit.0) {
                        *best = dist;
                        *hit = (id, bary);
                    }
                }
            }
            Children::Branch { left, right } => {
                let mut children = [left, right]
                    .map(|i| (i, self.nodes[i].bounds.distance_squared(uv, chart.extent)));
                if children[1].1 < children[0].1 {
                    children.swap(0, 1);
                }
                for (child, lower_bound) in children {
                    if lower_bound <= *best {
                        self.nearest(child, chart, uv, best, hit);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(chart: &Island, index: &UvIndex, uv: Vec2) {
        let (face, bary) = index.receiver(chart, uv);
        let (reference, weights) = chart.receiver_face(uv);
        assert!(std::ptr::eq(face, reference), "different face at {uv}");
        assert_eq!(
            bary.to_array().map(f32::to_bits),
            weights.to_array().map(f32::to_bits),
            "{uv}"
        );
    }

    #[test]
    fn indexed_queries_match_linear_face_order_and_weights() {
        let mut faces = Vec::new();
        let mut add = |uv: [Vec2; 3]| {
            faces.push(Face {
                mesh: 0,
                source: faces.len(),
                world: uv.map(|p| p.extend(0.)),
                bary: [Vec3::X, Vec3::Y, Vec3::Z],
                uv,
                normal: Vec3::Z,
                source_normals: [Vec3::Z; 3],
                area: 1.,
            });
        };
        for y in 0..8 {
            for x in 0..8 {
                if (2..6).contains(&x) && (2..6).contains(&y) {
                    continue;
                }
                let a = Vec2::new(x as f32, y as f32) / 8.;
                let b = a + Vec2::X / 8.;
                let c = a + Vec2::Y / 8.;
                add([a, b, c]);
                add([c, b, b + Vec2::Y / 8.]);
            }
        }
        let skinny = [
            Vec2::splat(0.3),
            Vec2::splat(0.55),
            Vec2::new(0.55, 0.5500001),
        ];
        add(skinny);
        // Scramble storage order so traversal cannot rely on spatial tie order.
        faces.rotate_left(37);
        faces.reverse();
        let mut chart = Island {
            faces,
            extent: Vec2::ONE,
            area: 1.,
            projected_area: 1.,
        };
        for extent in [Vec2::ONE, Vec2::new(0.03125, 128.)] {
            chart.extent = extent;
            let index = UvIndex::new(&chart).unwrap();
            for y in 0..=64 {
                for x in 0..=64 {
                    check(&chart, &index, Vec2::new(x as f32, y as f32) / 64.);
                }
            }
            for p in skinny {
                check(&chart, &index, p);
                check(&chart, &index, Vec2::new(p.x.next_up(), p.y.next_down()));
            }
        }
    }
}
