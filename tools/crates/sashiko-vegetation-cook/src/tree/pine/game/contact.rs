//! Short range visibility for the surfaces that replace the baked stem.
//! Trace the final game geometry, so the reduced bed, lifted lips, torn
//! edges and open undersides all agree in the same coordinate system.
use super::*;

const REACH: f32 = 0.022;
const OFFSET: f32 = 0.00012;

struct Face {
    a: Vec3,
    ab: Vec3,
    ac: Vec3,
}

impl Face {
    fn blocks(&self, origin: Vec3, d: Vec3) -> bool {
        let h = d.cross(self.ac);
        let det = self.ab.dot(h);
        if det.abs() < 1e-11 {
            return false;
        }
        let s = origin - self.a;
        let u = s.dot(h) / det;
        if !(0.0..=1.).contains(&u) {
            return false;
        }
        let q = s.cross(self.ab);
        let v = d.dot(q) / det;
        v >= 0. && u + v <= 1. && (0.00002..REACH).contains(&(self.ac.dot(q) / det))
    }
}

// Linear preorder. A miss skips the complete subtree without a ray stack.
struct Node {
    lo: Vec3,
    hi: Vec3,
    faces: Range<usize>,
    after: usize,
}

struct Occluders {
    nodes: Vec<Node>,
    faces: Vec<Face>,
}

impl Occluders {
    fn new(meshes: &[&Mesh]) -> Self {
        let mut faces = Vec::new();
        for mesh in meshes {
            for tri in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| mesh.vertices[i as usize].position);
                faces.push(Face {
                    a,
                    ab: b - a,
                    ac: c - a,
                });
            }
        }
        let mut tree = Self {
            nodes: Vec::new(),
            faces,
        };
        tree.partition(0..tree.faces.len());
        tree
    }

    fn partition(&mut self, range: Range<usize>) {
        let mut lo = Vec3::from([f32::INFINITY; 3]);
        let mut hi = -lo;
        for f in &self.faces[range.clone()] {
            for v in [f.a, f.a + f.ab, f.a + f.ac] {
                for j in 0..3 {
                    lo[j] = lo[j].min(v[j]);
                    hi[j] = hi[j].max(v[j]);
                }
            }
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            faces: 0..0,
            after: 0,
        });
        if range.len() <= 6 {
            self.nodes[index].faces = range;
        } else {
            let size = hi - lo;
            let j = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b])).unwrap();
            let key = |f: &Face| 3. * f.a[j] + f.ab[j] + f.ac[j];
            let mid = range.len() / 2;
            self.faces[range.clone()].select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
            let cut = range.start + mid;
            self.partition(range.start..cut);
            self.partition(cut..range.end);
        }
        self.nodes[index].after = self.nodes.len();
    }

    fn blocked(&self, origin: Vec3, d: Vec3) -> bool {
        let inv = d.to_array().map(|x| 1. / x.abs().max(1e-12).copysign(x));
        let mut i = 0;
        while let Some(node) = self.nodes.get(i) {
            let mut near = 0.0f32;
            let mut far = REACH;
            for j in 0..3 {
                let a = (node.lo[j] - origin[j]) * inv[j];
                let b = (node.hi[j] - origin[j]) * inv[j];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
            if near > far {
                i = node.after;
            } else {
                if self.faces[node.faces.clone()]
                    .iter()
                    .any(|f| f.blocks(origin, d))
                {
                    return true;
                }
                i += 1;
            }
        }
        false
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    p: Vec3,
    n: Vec3,
    t: Vec3,
}

impl From<&Vertex> for Sample {
    fn from(v: &Vertex) -> Self {
        let [x, y, z, _] = v.tangent;
        Self {
            p: v.position,
            n: v.normal,
            t: Vec3::new(x, y, z),
        }
    }
}

// Integrate over four quadrants of a cosine-weighted hemisphere. Keep
// the same stratification across seams and duplicated meshlet vertices.
const RAYS: usize = 8;
fn rays() -> [[Vec3; RAYS]; 4] {
    std::array::from_fn(|q| {
        std::array::from_fn(|i| {
            let r2 = (i as f32 + 0.5) / RAYS as f32;
            let phi = (((i * 5) % RAYS) as f32 + 0.5) / RAYS as f32 - 0.5;
            let (y, x) = (phi * TAU * 0.25).sin_cos();
            let (x, y) = [(x, y), (-x, -y), (-y, x), (y, -x)][q];
            Vec3::new(x * r2.sqrt(), y * r2.sqrt(), (1. - r2).sqrt())
        })
    })
}

fn integrate(s: Sample, tree: &Occluders, rays: &[[Vec3; RAYS]; 4]) -> [u8; 4] {
    if s.n == Vec3::ZERO {
        return [255; 4];
    }
    let n = s.n.normalize_or_zero();
    let b = n.cross(s.t).normalize_or_zero();
    let t = b.cross(n);
    let o = s.p + n * OFFSET;
    std::array::from_fn(|i| {
        let mut open = 0;
        for v in rays[i] {
            let d = t * v.x() + b * v.y() + n * v.z();
            open += usize::from(!tree.blocked(o, d));
        }
        ((255 * open + RAYS / 2) / RAYS) as u8
    })
}

// Preserve both seam copies. Evaluate the surface at the texel centre,
// on the same reduced triangles used for the close-up draw.
fn unwrap(stem: &Mesh) -> Vec<Sample> {
    const W: usize = Chart::WIDTH;
    const H: usize = Chart::HEIGHT;
    let mut bed = vec![Sample::default(); W * H];
    for tri in stem.indices.as_chunks::<3>().0 {
        let verts = tri.map(|i| &stem.vertices[i as usize]);
        let [a, b, c] = verts.map(|v| Vec3::new(v.uv[0] * W as f32, v.uv[1] * H as f32, 0.));
        let det = (b - a).cross(c - a).z();
        if det.abs() < 1e-7 {
            continue;
        }
        let [u, v, w] = verts.map(Sample::from);
        for y in a.y().min(b.y()).min(c.y()) as usize
            ..(a.y().max(b.y()).max(c.y()).ceil() as usize).min(H)
        {
            for x in a.x().min(b.x()).min(c.x()) as usize
                ..(a.x().max(b.x()).max(c.x()).ceil() as usize).min(W)
            {
                let delta = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.) - a;
                let s = delta.cross(c - a).z() / det;
                let t = (b - a).cross(delta).z() / det;
                if s >= -1e-5 && t >= -1e-5 && s + t <= 1.00001 {
                    let blend = |a: Vec3, b: Vec3, c: Vec3| a * (1. - s - t) + b * s + c * t;
                    bed[y * W + x] = Sample {
                        p: blend(u.p, v.p, w.p),
                        n: blend(u.n, v.n, w.n),
                        t: blend(u.t, v.t, w.t),
                    };
                }
            }
        }
    }
    bed
}

fn parallel<T: Default + Clone + Send>(n: usize, op: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(12);
    let chunk = n.div_ceil(workers).max(1);
    let mut data = vec![T::default(); n];
    std::thread::scope(|scope| {
        for (j, part) in data.chunks_mut(chunk).enumerate() {
            let op = &op;
            scope.spawn(move || {
                for (i, v) in part.iter_mut().enumerate() {
                    *v = op(j * chunk + i);
                }
            });
        }
    });
    data
}

/// Opening direction and accessibility in the tangent frame. The four
/// sectors are +T, -T, +B and -B. Keep the direction neutral in closed
/// cracks and on unoccluded wood. Stem tangents use positive handedness.
fn opening(sectors: [u8; 4]) -> [u8; 4] {
    let [r, l, u, d] = sectors.map(f32::from);
    let tilt = |delta: f32| (127.5 + delta * 0.32).round() as u8;
    [
        tilt(r - l),
        tilt(u - d),
        0,
        ((r + l + u + d) * 0.25).round() as u8,
    ]
}

pub struct Contact {
    pub stem: Vec<[u8; 4]>,
    pub plates: Vec<u8>,
    pub roots: Vec<u8>,
}

/// Use the same bed on both sides of a detail transition. Root islands
/// occupy the top of their own atlas. Ignore overlapping distal charts.
pub fn bake(stem: &Mesh, roots: &Mesh, bark: &Bark) -> Contact {
    let tree = Occluders::new(&[stem, roots, &bark.mesh]);
    let rays = rays();
    let trace = |s| opening(integrate(s, &tree, &rays));
    let samples = unwrap(stem);
    let stem = parallel(samples.len(), |i| trace(samples[i]));
    drop(samples);
    let samples = unwrap(roots);
    let roots = parallel(samples.len(), |i| {
        if i / Chart::WIDTH < 4 * (RootChart::HEIGHT + 2 * RootChart::BORDER) {
            trace(samples[i])[3]
        } else {
            255
        }
    });
    let plates = parallel(bark.mesh.vertices.len(), |i| {
        let open = trace(Sample::from(&bark.mesh.vertices[i]))[3];
        // A vertex at a torn rim sees the underside. Limit the extent
        // of its influence on the entire face after interpolation.
        (255. * (f32::from(open) / 255.).sqrt()).round() as u8
    });
    Contact {
        stem,
        roots,
        plates,
    }
}

#[cfg(test)]
mod tests;
