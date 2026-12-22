//! Read-only, texel-addressed inputs for the native meadow kernels.
//! All offsets are element counts, kept in the exactly representable f32 range.
use super::super::{
    blade::Part,
    package::{DIVISIONS, MAX_STAND_SIDE, Prototype},
};
use crate::Vec3;
mod overhead;

/// One 25 cm sample of a terrain stand. Fill is normalized to 255,
/// height is relative to the authored grass in units of 1/150.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Site {
    pub kind: u8,
    pub fill: u8,
    pub height: u8,
}

impl Site {
    // Account for gaps when estimating coverage, but never average
    // heights across species (e.g. a lawn and tall flowering grass).
    fn representative(samples: &[Self]) -> Self {
        let mut mass = [0u32; 3];
        let mut height = [0u32; 3];
        for s in samples {
            let k = usize::from(s.kind.min(2));
            let w = u32::from(s.fill);
            mass[k] += w;
            height[k] += w * u32::from(s.height);
        }
        let mut k = 0;
        for i in [2, 1] {
            if mass[i] > mass[k] {
                k = i;
            }
        }
        if mass[k] == 0 {
            return Self::default();
        }
        let n = samples.len() as u32;
        Self {
            kind: k as u8,
            fill: ((mass.iter().sum::<u32>() + n / 2) / n).max(1) as u8,
            height: ((height[k] + mass[k] / 2) / mass[k]) as u8,
        }
    }

    fn quadrant(sites: &[Self; 16], i: usize) -> [Self; 4] {
        let start = 2 * (i % 2) + 8 * (i / 2);
        [0, 1, 4, 5].map(|j| sites[start + j])
    }

    /// The shadow proxy and both intermediate camera levels use the same half metre.
    pub fn half(sites: &[Self; 16], i: usize) -> Self {
        Self::representative(&Self::quadrant(sites, i))
    }

    /// One metre, shared by the distant camera population and shadow proxy.
    pub fn metre(sites: &[Self; 16]) -> Self {
        Self::representative(sites)
    }

    fn bits(self) -> u32 {
        u32::from(self.kind.min(2)) | u32::from(self.fill) << 2 | u32::from(self.height) << 10
    }
}

pub const PITCH: usize = 2048;
const MAX: usize = 1 << 24;
#[derive(Default)]
pub struct Table(Vec<[f32; 4]>);
pub struct Image {
    pub height: u32,
    pub bytes: Vec<u8>,
}
fn row(p: Vec3, w: f32) -> [f32; 4] {
    [p.x(), p.y(), p.z(), w]
}

// Index by organ, never by its seed (a plume and culm can share one).
// Adjacent cuts need not be nested, even for an artist-edited LOD. One
// scratch word per axis at upload, no extra texels or on-disk data.
fn neighbours(p: &Prototype<'_>, level: usize, words: &mut [u32]) {
    words.fill(0);
    if level > 0 {
        for s in p.lod[level - 1].iter().flat_map(|c| &c.strips) {
            words[s.axis as usize] = 1 << 9;
        }
    }
    if let Some(next) = p.lod.get(level + 1) {
        for s in next.iter().flat_map(|c| &c.strips) {
            // Current grid: 5 bits, next grid (1..9 or absent): 4 bits.
            // A positive width <= 1 rounded to bfloat16 fits in 14 bits.
            // Shifting its high half back costs one shift and an asfloat.
            let width = (s.width.to_bits() + 0x8000) >> 16;
            let word = &mut words[s.axis as usize];
            *word = (*word & (1 << 9)) | (s.grid.0 as u32) << 5 | width << 10;
        }
    }
}

// Return (stored texels, stride). A zero stride retains the original triangles.
// Compare bits before sharing any position, even along signed-zero seams.
fn compact_cell(rows: &mut [[f32; 4]]) -> (usize, usize) {
    if let [a, c, b, b2, c2, d] = rows {
        // The common unsplit cell stores its XZ rectangle and four heights.
        // A skew quad or a discontinuous diagonal must remain explicit.
        if b.map(f32::to_bits) == b2.map(f32::to_bits)
            && c.map(f32::to_bits) == c2.map(f32::to_bits)
            && [a[0], b[0], a[2], c[2]].map(f32::to_bits)
                == [c[0], d[0], b[2], d[2]].map(f32::to_bits)
        {
            let bounds = [a[0], a[2], d[0], d[2]];
            let heights = [a[1], b[1], c[1], d[1]];
            rows[0] = bounds;
            rows[1] = heights;
            return (2, 1);
        }
    }
    let n = match rows.len() {
        24 => 2,
        96 => 4,
        384 => 8,
        _ => return (rows.len(), 0),
    };
    let stride = n + 1;
    let points = stride * stride;
    let mut grid = [[0.; 4]; 81];
    for (i, quad) in rows.as_chunks::<6>().0.iter().enumerate() {
        let a = i + i / n;
        grid[a] = quad[0];
        grid[a + stride] = quad[1];
        grid[a + 1] = quad[2];
        grid[a + stride + 1] = quad[5];
    }
    // Transition fans can have the same face count as a regular cell.
    // Check the entire sequence before overwriting the source.
    for (i, quad) in rows.as_chunks::<6>().0.iter().enumerate() {
        let a = i + i / n;
        let [b, c, d] = [a + 1, a + stride, a + stride + 1];
        if [a, c, b, b, c, d]
            .into_iter()
            .zip(quad)
            .any(|(j, p)| grid[j].map(f32::to_bits) != p.map(f32::to_bits))
        {
            return (rows.len(), 0);
        }
    }
    rows[..points].copy_from_slice(&grid[..points]);
    (points, stride)
}

impl Table {
    pub fn stands() -> Self {
        Self(vec![[0.; 4]; 12])
    }
    pub fn ground(origin: [f32; 2], spacing: f32, cells: [usize; 2]) -> Self {
        let mut v = vec![[0.; 4]; 2 + cells[0] * cells[1]];
        v[0] = [origin[0], origin[1], spacing, cells[0] as f32];
        v[1][0] = cells[1] as f32;
        Self(v)
    }
    pub fn triangles(&mut self, cell: usize, faces: impl Iterator<Item = [Vec3; 3]>) {
        let first = self.0.len();
        self.0.extend(faces.flatten().map(|v| row(v, 0.)));
        let count = (self.0.len() - first) / 3;
        let (stored, stride) = compact_cell(&mut self.0[first..]);
        // A regular quad can live in its cell header alone. The last
        // height doubles as the tag: zero (including a subnormal flushed
        // to zero on the GPU) must use the ordinary range representation.
        if stride == 1
            && self.0[first + 1][3].is_normal()
            && self.grid_bounds_match(cell, self.0[first])
        {
            self.0[2 + cell] = self.0[first + 1];
            self.0.truncate(first);
        } else {
            self.0[2 + cell] = [first as f32, count as f32, stride as f32, 0.];
            self.0.truncate(first + stored);
        }
    }
    fn grid_bounds_match(&self, cell: usize, bounds: [f32; 4]) -> bool {
        let [x, z, step, width] = self.0[0];
        // Scaling an integer by a normal power of two is exact. A fused
        // multiply-add on the device must give the same grid corners.
        if width < 1.
            || !step.is_normal()
            || step.to_bits() & 0x007f_ffff != 0
            || x.is_subnormal()
            || z.is_subnormal()
        {
            return false;
        }
        let i = cell % width as usize;
        let j = cell / width as usize;
        let axis = |origin: f32, n: usize| origin + n as f32 * step;
        let expected = [axis(x, i), axis(z, j), axis(x, i + 1), axis(z, j + 1)];
        expected.map(f32::to_bits) == bounds.map(f32::to_bits)
    }
    pub fn begin_field(&mut self) -> usize {
        self.0[1][1] = self.0.len() as f32;
        self.0.len()
    }
    pub fn placement(&mut self, center: Vec3, turn: usize, sites: &[Site; 16]) {
        self.0.extend(Self::placement_texels(center, turn, sites));
    }

    /// Exactly five float4s per metre for both full and partial uploads.
    /// The header holds the metre sample and turn. Each remaining texel
    /// stores one quadrant. Its low 18 bits per channel retain fine samples,
    /// the spare six bits of XYZ carry the half-metre sample (see meadow.comp).
    pub fn placement_texels(center: Vec3, turn: usize, sites: &[Site; 16]) -> [[f32; 4]; 5] {
        let mut texels = [[0.; 4]; 5];
        let main = Site::metre(sites);
        texels[0] = row(
            center,
            if main.fill == 0 {
                -1.
            } else {
                ((main.bits() << 3) | (turn as u32 & 7)) as f32
            },
        );
        for (i, out) in texels[1..].iter_mut().enumerate() {
            let quadrant = Site::quadrant(sites, i);
            let half = Site::representative(&quadrant).bits();
            *out = std::array::from_fn(|j| {
                (quadrant[j].bits() | ((half >> (6 * j)) & 63) << 18) as f32
            });
        }
        texels
    }
    /// Return the longest strip per draw bin. Trimming the index grid at
    /// this ring only removes triangles collapsed at the tip for every
    /// blade in the bin. Empty bins keep a valid one-segment template.
    pub fn add(&mut self, slot: usize, p: &Prototype<'_>) -> Result<[usize; 10], &'static str> {
        let mut lengths = [1; 10];
        if slot >= 3 {
            return Err("only three meadow materials are supported");
        }
        let base = self.0.len();
        let profile = p.profile;
        let side = profile.side;
        if !(1..=MAX_STAND_SIDE).contains(&side) {
            return Err("unsupported grass stand dimensions");
        }
        let mut reach = self.0[0][3].max(1.65);
        self.0[4 * slot] = [side as f32, profile.flex, base as f32, 0.];
        self.0[4 * slot + 1].copy_from_slice(&profile.ends[..4]);
        self.0[4 * slot + 2].copy_from_slice(&profile.fade[..4]);
        self.0[4 * slot + 3] = [profile.ends[4], profile.fade[4], 0., 0.];
        self.0.resize(base + side * side * 26, [0.; 4]);
        let axes = self.0.len();
        let light = overhead::Overhead::new(side, &p.axes);
        for a in &p.axes {
            // Compute once at upload. Wind and contact bend about the
            // foot while preserving radial distance. Allow 0.71 m from
            // the metre centre, off-centre tillers and the full Y scale.
            let offset = (a.root - a.origin).length();
            for point in a.curve {
                let delta = point - a.root;
                let extent = Vec3::new(delta.x(), delta.y() * 1.7, delta.z()).length();
                reach = reach.max(0.71 + offset + extent + a.width);
            }
            let kind = match a.part {
                Part::Culm => 0,
                Part::Leaf => 1,
                Part::Stem => 2,
                Part::Silk => 3,
            };
            // Unused bits in the organ code carry both sky samples. All
            // fields are exact integers in the existing floating-point atlas.
            let tag = kind | (light.endpoints(a) << 2);
            self.0.extend([
                row(a.curve[0], tag as f32),
                row(a.curve[1], a.fold),
                row(a.curve[2], a.twist),
                row(a.side, f32::from(a.tile)),
                row(a.root, a.ambient),
                [
                    a.damage,
                    (a.seed >> 40) as f32,
                    a.stiffness,
                    (a.plant >> 40) as f32,
                ],
            ]);
        }
        self.0[0][3] = reach;
        let mut cursor = base;
        let mut adjacent = vec![0u32; p.axes.len()];
        for (l, cells) in p.lod.iter().enumerate() {
            neighbours(p, l, &mut adjacent);
            let div = DIVISIONS[l];
            let width = side * div;
            let center = |i: usize| (i as f32 + 0.5) / div as f32 - side as f32 * 0.5;
            for (i, c) in cells.iter().enumerate() {
                let start = self.0.len();
                let ranges = {
                    // A visible cell contributes to a small set of grid shapes.
                    // Contiguous ranges let the budget pass count them without
                    // visiting individual blades. Keep a stable, spatially mixed
                    // prefix if an exceptionally dense plot exhausts its quota.
                    let mut by_shape: [Vec<_>; 10] = Default::default();
                    for s in &c.strips {
                        let a = &p.axes[s.axis as usize];
                        let shape = match (a.part, l) {
                            (_, 3 | 4) => 5 + l,
                            (Part::Stem, 0) if a.sheath() => 4 + usize::from(a.tile >= 8),
                            (Part::Culm | Part::Stem, _) => 2,
                            (Part::Silk, 0) => 3,
                            (Part::Leaf, 0) => usize::from(s.grid.0 > 8),
                            _ => 5 + l,
                        };
                        lengths[shape] = lengths[shape].max(s.grid.0);
                        by_shape[shape].push(s);
                    }
                    let n = by_shape.iter().filter(|b| !b.is_empty()).count();
                    self.0.resize(start + n, [0.; 4]);
                    let mut at = start;
                    let key = |idx: u32| (p.axes[idx as usize].seed, idx);
                    for batch in &mut by_shape {
                        // L2+ keeps the cogon prefix independent of turf thinning.
                        // L0 parent lookups still use the unmodified seed order.
                        batch.sort_unstable_by_key(|s| {
                            let axis = &p.axes[s.axis as usize];
                            // Distant flower heads and their supporting culms
                            // share a seed. Arrange complete pairs before leaves
                            // so pressure can reduce them in units of two.
                            (
                                l >= 2 && axis.tile < 8,
                                l >= 3 && axis.part == Part::Leaf,
                                key(s.axis),
                            )
                        });
                    }
                    for (shape, batch) in by_shape.iter().enumerate() {
                        if batch.is_empty() {
                            continue;
                        }
                        let first = self.0.len();
                        let cogon = if l >= 2 {
                            batch.partition_point(|s| p.axes[s.axis as usize].tile >= 8)
                        } else {
                            0
                        };
                        let pairs = if l >= 3 {
                            batch[..cogon]
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .take_while(|pair| {
                                    let a = &p.axes[pair[0].axis as usize];
                                    let b = &p.axes[pair[1].axis as usize];
                                    a.part == Part::Culm
                                        && b.part == Part::Silk
                                        && a.plant == b.plant
                                })
                                .count()
                        } else {
                            0
                        };
                        // The strip budget keeps this below 24 significant bits.
                        self.0[at] = [
                            first as f32,
                            batch.len() as f32,
                            (shape | pairs << 4) as f32,
                            cogon as f32,
                        ];
                        at += 1;
                        self.0.resize(first + batch.len(), [0.; 4]);
                        for (j, s) in batch.iter().enumerate() {
                            let a = &p.axes[s.axis as usize];
                            // A positive address points to the parent frame and its
                            // position in the deterministic capacity-limited prefix.
                            let link = if l >= 2 {
                                // Local blade azimuth in 32 sectors and the leaf-atlas tile.
                                // L2 uses the same code when it unfolds into a distant
                                // ribbon. The GPU applies the site's reflection and turn.
                                let sector = (a.side.z().atan2(a.side.x())
                                    * (32. / std::f32::consts::TAU))
                                    .round() as i32;
                                ((sector & 31) * 16 + i32::from(a.tile)) as f32
                            } else if let Some(c) = a.collar.filter(|_| l == 0) {
                                let parent = s
                                    .axis
                                    .checked_sub(a.rings() as u32 + 1 - u32::from(c.ring))
                                    .ok_or("invalid sheath index")?;
                                let parents = &by_shape[4 + usize::from(a.tile >= 8)];
                                let rank = parents
                                    .binary_search_by_key(&key(parent), |x| key(x.axis))
                                    .map_err(|_| "missing sheath in grass cell")?;
                                let link = self.0.len();
                                self.0.push(row(c.tip, c.diameter));
                                self.0.push([
                                    c.ring as f32,
                                    c.sector as f32,
                                    rank as f32,
                                    parents.len() as f32,
                                ]);
                                link as f32
                            } else {
                                0.
                            };
                            self.0[first + j] = [
                                (axes + 6 * s.axis as usize) as f32,
                                (s.grid.0 as u32 | adjacent[s.axis as usize]) as f32,
                                s.width,
                                link,
                            ];
                        }
                    }
                    n
                };
                let shade = if l >= 3 { light.metre(i) } else { 0 };
                self.0[cursor] = [
                    start as f32,
                    (ranges | (shade as usize) << 4) as f32,
                    center(i % width),
                    center(i / width),
                ];
                cursor += 1;
            }
        }
        if self.0.len() > MAX {
            return Err("grass prototype table exceeds capacity");
        }
        Ok(lengths)
    }
    pub fn finish(self) -> Result<Image, &'static str> {
        if self.0.is_empty() || self.0.len() > MAX {
            return Err("grass record table exceeds capacity");
        }
        let height = self.0.len().div_ceil(PITCH);
        let size = height * PITCH * 16;
        let mut bytes = Vec::with_capacity(size);
        for r in self.0 {
            bytes.extend_from_slice(r.map(f32::to_le_bytes).as_flattened());
        }
        bytes.resize(size, 0);
        Ok(Image {
            height: height as u32,
            bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(n: usize) -> Vec<[Vec3; 3]> {
        let p = |i: usize, j: usize| {
            Vec3::new(
                i as f32 * 0.3,
                (i * 11 + j * j) as f32 * 0.1,
                -0.7 * j as f32,
            )
        };
        let mut faces = Vec::new();
        for z in 0..n {
            for x in 0..n {
                let [a, b, c, d] = [p(x, z), p(x + 1, z), p(x, z + 1), p(x + 1, z + 1)];
                faces.extend([[a, c, b], [b, c, d]]);
            }
        }
        faces
    }

    #[test]
    fn shared_ground_preserves_every_corner_and_the_next_cell_offset() {
        let mut table = Table::ground([0.; 2], 2., [2, 2]);
        let mut start = 6;
        for (cell, n) in [1, 2, 4, 8].into_iter().enumerate() {
            let input = faces(n);
            table.triangles(cell, input.iter().copied());
            let stride = if n == 1 { 1 } else { n + 1 };
            assert_eq!(
                table.0[cell + 2],
                [start as f32, input.len() as f32, stride as f32, 0.]
            );
            let rows = &table.0[start..];
            let point = |k: usize| {
                if stride == 1 {
                    [rows[0][(k % 2) * 2], rows[1][k], rows[0][1 + (k / 2) * 2]]
                } else {
                    [rows[k][0], rows[k][1], rows[k][2]]
                }
            };
            for (i, face) in input.into_iter().enumerate() {
                let a = i / 2 + (i / 2) / n;
                let [b, c, d] = [a + 1, a + n + 1, a + n + 2];
                let corners = if i % 2 == 0 { [a, c, b] } else { [b, c, d] };
                for (v, k) in face.into_iter().zip(corners) {
                    assert_eq!(v.to_array().map(f32::to_bits), point(k).map(f32::to_bits));
                }
            }
            start += if n == 1 { 2 } else { (n + 1) * (n + 1) };
        }
        table.begin_field();
        assert_eq!(table.0[1][1], start as f32);
    }

    #[test]
    fn regular_quads_inline_only_exact_grid_coordinates_and_unambiguous_heights() {
        let mut table = Table::ground([-1., -0.5], 0.5, [2, 2]);
        let quad = |x: f32, z: f32, last: f32| {
            let a = Vec3::new(x, 0., z);
            let b = Vec3::new(x + 0.5, 0.3, z);
            let c = Vec3::new(x, -0.2, z + 0.5);
            let d = Vec3::new(x + 0.5, last, z + 0.5);
            [[a, c, b], [b, c, d]].into_iter()
        };
        table.triangles(0, quad(-1., -0.5, -1.5));
        table.triangles(1, quad(-0.5, -0.5, -0.));
        table.triangles(2, quad((-1.0_f32).next_up(), 0., 1.));
        table.triangles(3, quad(-0.5, 0., 1.5));
        table.begin_field();
        assert_eq!(table.0[2], [0., 0.3, -0.2, -1.5]);
        assert_eq!(table.0[3], [6., 2., 1., 0.]);
        assert_eq!(table.0[4], [8., 2., 1., 0.]);
        assert_eq!(table.0[5], [0., 0.3, -0.2, 1.5]);
        assert_eq!(table.0[1][1], 10.);
        assert_eq!(table.0[7][3].to_bits(), (-0.0_f32).to_bits());
        assert_eq!(table.0[8][0], (-1.0_f32).next_up());

        let mut tiny = Table::ground([0.; 2], 0.5, [1; 2]);
        tiny.triangles(0, quad(0., 0., f32::from_bits(1)));
        assert_eq!(tiny.0[2], [3., 2., 1., 0.]);
        assert_eq!(tiny.0[4][3].to_bits(), 1);
        let decimal = Table::ground([0.; 2], 0.3, [1; 2]);
        assert!(!decimal.grid_bounds_match(0, [0., 0., 0.3, 0.3]));
    }

    #[test]
    fn discontinuous_or_reordered_faces_keep_the_explicit_sequence() {
        for n in [1, 2, 4, 8] {
            let mut input = faces(n);
            input[1].swap(0, 1);
            let mut table = Table::ground([0.; 2], 1., [1; 2]);
            table.triangles(0, input.iter().copied());
            assert_eq!(table.0[2], [3., input.len() as f32, 0., 0.]);
            let expected: Vec<_> = input.into_iter().flatten().map(|v| row(v, 0.)).collect();
            assert_eq!(&table.0[3..], expected);
        }
        let mut quad = faces(1);
        quad[1][0] = Vec3::new(0.3, 1.1, 0.);
        let mut table = Table::ground([0.; 2], 1., [1; 2]);
        table.triangles(0, quad.into_iter());
        assert_eq!(table.0[2][2], 0.);
    }

    #[test]
    fn mixed_quadrants_survive_packing_without_point_sampling() {
        let full = Site {
            kind: 0,
            fill: 240,
            height: 165,
        };
        let short = Site {
            kind: 1,
            fill: 240,
            height: 80,
        };
        let mut sites = [full; 16];
        for i in [2, 3, 6, 7, 10] {
            sites[i] = short;
        }
        sites[0] = Site::default();
        sites[15] = Site {
            height: 135,
            ..full
        };
        let words = Table::placement_texels(Vec3::ZERO, 5, &sites);
        assert_eq!(words[0][3] as u32 & 7, 5);
        assert_eq!(
            (words[0][3] as u32) >> 3,
            Site {
                fill: 225,
                height: 162,
                ..full
            }
            .bits()
        );
        for i in 0..4 {
            let q = words[i + 1].map(|v| v as u32);
            let half = (q[0] >> 18) | ((q[1] >> 18) << 6) | ((q[2] >> 18) << 12);
            assert_eq!(half, Site::half(&sites, i).bits());
        }
        for z in 0..4 {
            for x in 0..4 {
                assert_eq!(
                    words[1 + x / 2 + 2 * (z / 2)][x % 2 + 2 * (z % 2)] as u32 & 0x3ffff,
                    sites[x + z * 4].bits()
                );
            }
        }
        assert_eq!(Site::half(&sites, 0), Site { fill: 180, ..full });
        assert_eq!(Site::half(&sites, 1), short);
        assert_eq!(
            Site::half(&sites, 3),
            Site {
                height: 155,
                ..full
            }
        );
    }
    #[test]
    fn placement_is_exact_at_the_maximum_field_density() {
        let mut t = Table::ground([-1., -1.], 2., [1, 1]);
        t.triangles(0, [[Vec3::ZERO, Vec3::Z, Vec3::X]].into_iter());
        t.begin_field();
        let site = Site {
            kind: 2,
            fill: 255,
            height: 255,
        };
        t.placement(Vec3::ZERO, 3, &[site; 16]);
        t.placement(Vec3::X, 0, &[Site::default(); 16]);
        let first = t.0[1][1] as usize;
        assert_eq!(first, 6);
        assert_eq!(t.0[first][3] as u32, (site.bits() << 3) | 3);
        assert_eq!(t.0[first + 5][3], -1.);
        for &word in t.0[first + 1..first + 5].as_flattened() {
            let value = word as u32;
            assert_eq!(
                [value & 3, (value >> 2) & 255, (value >> 10) & 255],
                [2, 255, 255]
            );
        }
        let img = t.finish().unwrap();
        assert_eq!(img.height, 1);
        assert_eq!(img.bytes.len(), PITCH * 16);
    }
}
