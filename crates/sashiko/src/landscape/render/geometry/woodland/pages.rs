//! Split the first two levels by position once, on upload. Only the
//! index buffer is reordered. All materials, vertices, shoot membership
//! and winding are preserved. The model remains a single GPU mesh.
use super::*;
pub(super) mod needles;

pub(super) const LIMIT: usize = 24;
pub(super) const RUNS: usize = 12;
pub(super) const EXTRA: usize = 2 * (RUNS - 1);

#[derive(Default)]
pub(super) struct Pages(Vec<Page>);
#[derive(Clone, Copy)]
struct Page {
    center: Vec3,
    extent: Vec3,
    end: u32,
}

pub(super) struct Frustum([[f32; 4]; 5]);

impl Frustum {
    pub(super) fn new(lens: Lens, extent: [u32; 2], pose: Transform) -> Self {
        let [across, up, forward] = lens.axes();
        let [x, y, z, base] = pose.columns().map(|[x, y, z, _]| Vec3::new(x, y, z));
        let origin = base - lens.eye;
        let [dx, dy] = extent.map(|n| forward * ((n as f32 + 4.) / (extent[1] as f32 * FOCAL)));
        let planes = [forward, dx + across, dx - across, dy + up, dy - up]
            .map(|n| [x.dot(n), y.dot(n), z.dot(n), origin.dot(n) + 0.025]);
        Self(planes)
    }
    fn visible(&self, page: &Page) -> bool {
        let [x, y, z] = page.center.to_array();
        let [r, s, t] = page.extent.to_array();
        self.0.iter().all(|&[a, b, c, d]| {
            a * x + b * y + c * z + d + a.abs() * r + b.abs() * s + c.abs() * t >= 0.
        })
    }
}

/// Keep the largest invisible gaps. When the draw budget runs out
/// we can spend a few more triangles, but never drop a visible one.
#[derive(Default)]
pub(super) struct Ranges {
    entries: [[u32; 2]; RUNS],
    count: usize,
}
impl Ranges {
    fn add(&mut self, begin: u32, end: u32) {
        if self.count == 0 {
            self.entries[0] = [begin, end];
            self.count = 1;
            return;
        }
        let last = self.count - 1;
        let gap = begin - self.entries[last][1];
        if gap < 96 {
            self.entries[last][1] = end;
            return;
        }
        if self.count == RUNS {
            let (i, small) = (1..RUNS)
                .map(|i| (i, self.entries[i][0] - self.entries[i - 1][1]))
                .min_by_key(|&(_, s)| s)
                .unwrap();
            if gap <= small {
                self.entries[last][1] = end;
                return;
            }
            self.entries[i - 1][1] = self.entries[i][1];
            self.entries.copy_within(i + 1.., i);
            self.count -= 1;
        }
        self.entries[self.count] = [begin, end];
        self.count += 1;
    }
    pub(super) fn iter(&self) -> impl Iterator<Item = Range<u32>> + '_ {
        self.entries[..self.count].iter().map(|&[a, b]| a..b)
    }
}

// Interleave the cell coordinates so neighbouring runs tend to be
// visible together. Use a stable counting sort to retain vertex reuse.
fn cell(p: Vec3, c: &Canopy) -> usize {
    let [w, h] = c.size;
    let [x, y, z] = (p - Vec3::from(c.center.to_array())).to_array();
    let code = |v: f32| {
        let i = ((v + 0.5) * 16.).clamp(0., 15.) as usize;
        (i & 1) | ((i & 2) << 2) | ((i & 4) << 4) | ((i & 8) << 6)
    };
    code(x / w) | (code(y / h) << 1) | (code(z / w) << 2)
}
impl Pages {
    pub(super) fn build(mesh: &mut Mesh, c: &Canopy) -> Self {
        let tags: Vec<_> = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| cell(mesh.vertices[tri[0] as usize].position.to_array().into(), c))
            .collect();
        let mut ends = vec![0u32; 4096];
        for &i in &tags {
            ends[i] += 3;
        }
        let mut n = 0;
        for count in &mut ends {
            let next = n + *count;
            *count = n;
            n = next;
        }
        let mut sorted = vec![0; n as usize];
        for (i, tri) in tags.into_iter().zip(mesh.indices.as_chunks::<3>().0) {
            let offset = ends[i] as usize;
            sorted[offset..offset + 3].copy_from_slice(tri);
            ends[i] += 3;
        }
        mesh.indices = sorted;
        let mut first = 0;
        let mut pages = Vec::new();
        for end in ends {
            if first == end {
                continue;
            }
            let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
            for &i in &mesh.indices[first as usize..end as usize] {
                let p = mesh.vertices[i as usize].position.to_array();
                for k in 0..3 {
                    low[k] = low[k].min(p[k]);
                    high[k] = high[k].max(p[k]);
                }
            }
            let (a, b) = (Vec3::from(low), Vec3::from(high));
            pages.push(Page {
                center: (a + b) * 0.5,
                extent: (b - a) * 0.5,
                end,
            });
            first = end;
        }
        Self(pages)
    }

    /// A camera can be next to a bough, far from its supporting trunk.
    /// Use the centres of visible leaf groups so a gap in a fork counts
    /// as empty space. Work only from the prepared LOD 1 partition.
    pub(super) fn nearest(&self, lens: Lens, extent: [u32; 2], pose: Transform) -> f32 {
        let frustum = Frustum::new(lens, extent, pose);
        let mut d2 = f32::INFINITY;
        for page in &self.0 {
            if frustum.visible(page) {
                let point = Vec3::from(pose.transform_point(page.center.to_array()));
                let v = point - lens.eye;
                d2 = d2.min(v.dot(v));
            }
        }
        d2.max(0.01).sqrt()
    }

    pub(super) fn ranges(&self, frustum: &Frustum) -> Ranges {
        let mut ranges = Ranges::default();
        let mut start = 0;
        for page in &self.0 {
            if frustum.visible(page) {
                ranges.add(start, page.end);
            }
            start = page.end;
        }
        ranges
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_never_leaves_a_hole_when_runs_overflow() {
        let mut groups = Ranges::default();
        let mut cursor = 0;
        for i in 0..120 {
            cursor += 3 * ((i * 7 + 21) % 87);
            groups.add(cursor, cursor + 54);
            cursor += 54;
        }
        let spans = groups.iter().collect::<Vec<_>>();
        assert_eq!(spans.len(), RUNS);
        assert!(spans.windows(2).all(|s| s[0].end < s[1].start));
        cursor = 0;
        for i in 0..120 {
            cursor += 3 * ((i * 7 + 21) % 87);
            assert!(
                spans
                    .iter()
                    .any(|s| s.start <= cursor && s.end >= cursor + 54)
            );
            cursor += 54;
        }
    }
}
