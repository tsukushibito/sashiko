//! Standing water on a triangulated bed. Build once per terrain revision.
//! A priority flood labels the connected area below each spill. Curves
//! integrate the *clipped* triangles, including those crossing a cell edge.
mod archive;
use super::{DetailHit, TerrainDetail, Vec3, WaterSheet};
use crate::HydrologyMap;
use std::{
    collections::{BTreeMap, BinaryHeap},
    sync::Arc,
};

const NONE: u32 = u32::MAX;
const STEPS: usize = 32;
type Curve = [f64; STEPS + 1];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolOutlet {
    River,
    Edge,
    /// Downstream basins always have smaller indices.
    Pool(u32),
}

#[derive(Debug)]
pub struct Depression {
    pub bottom: f32,
    pub spill: f32,
    pub outlet: PoolOutlet,
    pub center: [f32; 2],
    capacity: f64,
}
impl Depression {
    pub fn capacity_m3(&self) -> f64 {
        self.capacity
    }
}

/// Shared interpolation interval for all cells of one basin. Keep the
/// exact fraction in f64 so cell projections conserve the stored volume.
#[derive(Clone, Copy, Default, Debug)]
pub struct PoolSample {
    pub level_m: f32,
    index: u32,
    fraction: f64,
}

#[derive(Debug)]
pub struct PoolShare {
    pub pool: u32,
    pub cell: u32,
    pub intake: f64,
    capacity: f64,
    full_cover: f32,
}

#[derive(Debug)]
pub struct PoolFace {
    key: u32,
    pub pool: u32,
    /// Same order, XZ and elevation as the collision triangle.
    pub bed: [Vec3; 3],
}

#[derive(Debug)]
pub struct PoolNetwork {
    map: Arc<HydrologyMap>,
    pools: Vec<Depression>,
    faces: Vec<PoolFace>,
    shares: Vec<PoolShare>,
    // Cold curves, accessed only for partially filled basins. Keep the
    // capacities, tributaries and outlets densely packed on the hot path.
    curves: Vec<Curve>,
    portions: Vec<Curve>,
    covers: Vec<[f32; STEPS + 1]>,
    river: WaterSheet,
    channel_cover: Vec<f32>,
    offsets: Vec<usize>,
    ceiling: Vec<f32>,
}
impl PoolNetwork {
    pub fn sample(&self, i: usize, amount: f64) -> PoolSample {
        let b = &self.pools[i];
        if amount <= 0. {
            return PoolSample {
                level_m: b.bottom,
                ..Default::default()
            };
        }
        if amount >= b.capacity {
            return PoolSample {
                level_m: b.spill,
                index: STEPS as u32,
                fraction: 0.,
            };
        }
        let curve = &self.curves[i];
        let k = curve[1..].partition_point(|&a| a < amount).min(STEPS - 1);
        let f = (amount - curve[k]) / (curve[k + 1] - curve[k]).max(f64::MIN_POSITIVE);
        let y = b.bottom + (b.spill - b.bottom) * ((k as f64 + f) / STEPS as f64) as f32;
        PoolSample {
            level_m: y.clamp(b.bottom, b.spill),
            index: k as u32,
            fraction: f,
        }
    }
    /// Stored volume in cubic metres and exposed fraction of the coarse
    /// cell for one share. Use the same inversion interval for both.
    #[inline]
    pub fn projection(&self, j: usize, s: PoolSample) -> (f64, f32) {
        if s.index == STEPS as u32 {
            let share = &self.shares[j];
            return (share.capacity, share.full_cover);
        }
        if s.index == 0 && s.fraction == 0. {
            return (0., 0.);
        }
        let k = s.index as usize;
        let v = &self.portions[j];
        let c = &self.covers[j];
        (
            v[k] + (v[k + 1] - v[k]) * s.fraction,
            c[k] + (c[k + 1] - c[k]) * s.fraction as f32,
        )
    }
    pub fn river(&self) -> &WaterSheet {
        &self.river
    }
    /// Exposed fraction at the authored river level in each cell.
    pub fn channel_coverage(&self) -> &[f32] {
        &self.channel_cover
    }
    pub fn map(&self) -> &Arc<HydrologyMap> {
        &self.map
    }
    pub fn pools(&self) -> &[Depression] {
        &self.pools
    }
    pub fn faces(&self) -> &[PoolFace] {
        &self.faces
    }
    pub fn shares(&self) -> &[PoolShare] {
        &self.shares
    }
    /// Conservative height bound for rain and other vertical sweeps.
    /// Includes the maximum standing level, even in a completely dry world.
    pub fn ceiling(&self) -> &[f32] {
        &self.ceiling
    }
    #[inline]
    pub fn cell(&self, i: usize) -> std::ops::Range<usize> {
        self.offsets[i]..self.offsets[i + 1]
    }
    pub fn at(&self, hit: DetailHit) -> Option<u32> {
        self.faces
            .binary_search_by_key(&hit.key, |f| f.key)
            .ok()
            .map(|i| self.faces[i].pool)
    }
}

// Area below a horizontal cut on a triangle with sorted vertex heights.
// This is the derivative of mean_depth. Handle flat edges before division.
fn submerged([a, b, c]: [f64; 3], h: f64) -> f64 {
    if h <= a {
        0.
    } else if h >= c {
        1.
    } else if h < b {
        (h - a).powi(2) / ((b - a) * (c - a))
    } else {
        1. - (c - h).powi(2) / ((c - a) * (c - b))
    }
}

// Integral of max(level - linear bed, 0) divided by projected area.
// Above the middle vertex subtract the dry triangle using the same formula.
fn mean_depth([a, b, c]: [f64; 3], h: f64) -> f64 {
    if h <= a {
        return 0.;
    }
    if h >= c {
        return h - (a + b + c) / 3.;
    }
    if h < b {
        (h - a).powi(3) / (3. * (b - a) * (c - a))
    } else {
        h - (a + b + c) / 3. + (c - h).powi(3) / (3. * (c - a) * (c - b))
    }
}

// The minimum (height.total_cmp, vertex index) must always win, including
// on plateaus and across signed zero. Encode once per insertion so every
// heap comparison is a single integer comparison, with no quantisation.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Node(u64);
impl Node {
    fn new(h: f32, index: u32) -> Self {
        let bits = h.to_bits();
        let ordered = if h.is_sign_negative() {
            !bits
        } else {
            bits ^ (1 << 31)
        };
        Self(!((u64::from(ordered) << 32) | u64::from(index)))
    }
    fn index(self) -> usize {
        (!self.0 as u32) as usize
    }
}

struct Vertex {
    p: Vec3,
    spill: f32,

    pool: u32,
    drain: PoolOutlet,
}
#[derive(Debug)]
struct Triangle {
    key: u32,
    cell: u32,
    points: [u32; 3],
}

/// Editor-only connectivity for a subsequent bed edit. The key references
/// the current bed only. No predecessor, flood result or runtime water state
/// is retained or written into a cooked network.
#[derive(Debug, Clone)]
pub struct DrainagePlan {
    bed: TerrainDetail,
    topology: Arc<Topology>,
}

#[derive(Debug)]
enum Seed {
    Duplicate,
    Bed,
    River,
    Edge,
}

#[derive(Debug)]
struct Topology {
    stride: u16,
    seeds: Vec<Seed>,
    faces: Vec<Triangle>,
    offsets: Vec<usize>,
    edges: Vec<u32>,
}

impl DrainagePlan {
    fn matches(&self, bed: &TerrainDetail, stride: u16) -> bool {
        let g = bed.base.grid();
        if self.topology.stride != stride || self.bed.base.grid() != g {
            return false;
        }
        // Every seam, seed and face key depends only on planar connectivity
        // and the authored river field. Spill heights are never reused.
        let [w, h] = g.dimensions();
        self.bed.tiles.iter().zip(bed.tiles.iter()).all(|(a, b)| {
            a.cells == b.cells
                && a.faces == b.faces
                && a.points.len() == b.points.len()
                && a.points.iter().zip(&b.points).all(|(p, q)| {
                    p.x().to_bits() == q.x().to_bits() && p.z().to_bits() == q.z().to_bits()
                })
        }) && (0..h).all(|z| {
            (0..w).all(|x| {
                self.bed.base.vertex([x, z]).river_depth == bed.base.vertex([x, z]).river_depth
            })
        })
    }
}

impl TerrainDetail {
    /// Flood the resident bed, letting water leave through river vertices and
    /// open edges. Pool membership and intake do not depend on the camera.
    pub fn drainage(&self, map: Arc<HydrologyMap>) -> Result<PoolNetwork, &'static str> {
        Ok(self.drainage_after(map, None)?.0)
    }

    /// Reuse only identical connectivity and route the entire bed again,
    /// including changed outlets beyond the brush footprint.
    pub fn drainage_after(
        &self,
        map: Arc<HydrologyMap>,
        previous: Option<&DrainagePlan>,
    ) -> Result<(PoolNetwork, DrainagePlan), &'static str> {
        let (mut network, plan) = self.standing(map, previous, None)?;
        self.add_channel(&mut network);
        Ok((network, plan))
    }

    /// The river follows authored levels independently of the priority flood.
    /// Permit editor work on that exact channel while the basins are routed.
    /// No partial network is observable, even if a worker fails.
    pub fn drainage_while<T>(
        &self,
        map: Arc<HydrologyMap>,
        previous: Option<&DrainagePlan>,
        prepare: impl FnOnce(&WaterSheet) -> T,
    ) -> Result<(PoolNetwork, DrainagePlan, T), &'static str> {
        // The channel reader starts before the worker can report an error.
        if map.grid() != self.base.grid() {
            return Err("drainage grid mismatch");
        }
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new()
                .name("terrain-drainage".into())
                .spawn_scoped(scope, || self.standing(map.clone(), previous, None))
                .map_err(|_| "cannot start terrain drainage")?;
            let mut cover = vec![0.; map.cells().len()];
            let mut ceiling = vec![f32::NEG_INFINITY; map.cells().len()];
            let river = self.channel(&map, &mut cover, &mut ceiling);
            let candidate = prepare(&river);
            let (mut network, plan) = worker
                .join()
                .map_err(|_| "terrain drainage worker panicked")??;
            network.channel_cover = cover;
            network.river = river;
            for (a, b) in network.ceiling.iter_mut().zip(ceiling) {
                *a = a.max(b);
            }
            Ok((network, plan, candidate))
        })
    }

    /// Use a conservative floor for depressions on a regular mesh. The
    /// priority flood, storage curves, visible pond triangles and outlets
    /// all use this floor. Channels retain their authored levels. The
    /// opaque terrain clips the inundated area to the current LOD.
    pub fn drainage_below(
        &self,
        map: Arc<HydrologyMap>,
        floor: &[f32],
    ) -> Result<PoolNetwork, &'static str> {
        let grid = self.base.grid();
        if floor.len() != grid.sample_count()
            || self
                .tiles
                .iter()
                .any(|tile| tile.points.len() != (grid.cells() + 1).pow(2))
        {
            return Err("pond floor requires a regular bed of equal dimensions");
        }
        let (mut network, _) = self.standing(map, None, Some(floor))?;
        self.add_channel(&mut network);
        Ok(network)
    }

    fn standing(
        &self,
        map: Arc<HydrologyMap>,
        previous: Option<&DrainagePlan>,
        floor: Option<&[f32]>,
    ) -> Result<(PoolNetwork, DrainagePlan), &'static str> {
        let g = self.base.grid();
        if g != map.grid() {
            return Err("drainage grid mismatch");
        }
        let topology = match previous.filter(|p| p.matches(self, map.stride())) {
            Some(p) => p.topology.clone(),
            None => Arc::new(self.drainage_topology(&map)?),
        };
        let mut points = Vec::with_capacity(topology.offsets.len() - 1);
        let mut queue = BinaryHeap::new();
        for (&p, seed) in self
            .tiles
            .iter()
            .flat_map(|tile| &tile.points)
            .zip(&topology.seeds)
        {
            let drain = match seed {
                Seed::Duplicate => continue,
                Seed::River => PoolOutlet::River,
                Seed::Edge | Seed::Bed => PoolOutlet::Edge,
            };
            let p = if let Some(surface) = floor {
                let [x, z] = g.lattice([p.x(), p.z()]).map(|a| a.round() as usize);
                let [w, h] = g.dimensions();
                if x >= w || z >= h || !(-100_000. ..=p.y()).contains(&surface[z * w + x]) {
                    return Err("invalid pond floor");
                }
                Vec3::new(p.x(), surface[z * w + x], p.z())
            } else {
                p
            };
            let spill = if matches!(seed, Seed::Bed) {
                f32::INFINITY
            } else {
                queue.push(Node::new(p.y(), points.len() as u32));
                p.y()
            };
            points.push(Vertex {
                p,
                spill,
                pool: NONE,
                drain,
            });
        }
        let network = flood(map, points, queue, &topology)?;
        Ok((
            network,
            DrainagePlan {
                bed: self.clone(),
                topology,
            },
        ))
    }

    fn add_channel(&self, network: &mut PoolNetwork) {
        network.river = self.channel(
            &network.map,
            &mut network.channel_cover,
            &mut network.ceiling,
        );
    }
    fn channel(&self, map: &HydrologyMap, cover: &mut [f32], ceiling: &mut [f32]) -> WaterSheet {
        let stride = usize::from(map.stride());
        let width = map.dimensions()[0];
        let area = map.cell_width().powi(2);
        self.river_sheet(|[x, z], bed, surface| {
            let i = z / stride * width + x / stride;
            let [a, b, c] = bed;
            let mut relative = std::array::from_fn(|k| f64::from(bed[k].y() - surface[k].y()));
            relative.sort_unstable_by(f64::total_cmp);
            let wet = 0.5 * (b - a).cross(c - a).y().abs() * submerged(relative, 0.) as f32;
            cover[i] = (cover[i] + wet / area).min(1.);
            for p in surface {
                ceiling[i] = ceiling[i].max(p.y());
            }
        })
    }

    fn drainage_topology(&self, map: &HydrologyMap) -> Result<Topology, &'static str> {
        let g = self.base.grid();
        let [lo, hi] = g.bounds();
        let mut seeds = Vec::with_capacity(self.tiles.iter().map(|t| t.points.len()).sum());
        let mut count = 0usize;
        let mut seams = BTreeMap::new();
        let mut faces = Vec::with_capacity(self.tiles.iter().map(|t| t.faces.len()).sum());
        let stride = usize::from(map.stride());
        for id in g.tiles() {
            let tile = self.tile(id).unwrap();
            let [ox, oz] = g.tile_origin(id);
            let min = g.world([ox, oz]);
            let max = g.world([ox + g.cells(), oz + g.cells()]);
            let mut indices = Vec::with_capacity(tile.points.len());
            for &p in &tile.points {
                let xz = [p.x(), p.z()];
                let edge =
                    |a: [f32; 2], b: [f32; 2]| (0..2).any(|k| xz[k] == a[k] || xz[k] == b[k]);
                let index = u32::try_from(count).map_err(|_| "too many drainage points")?;
                if edge(min, max) && !edge(lo, hi) {
                    let k = *seams.entry(xz.map(f32::to_bits)).or_insert(index);
                    if k != index {
                        indices.push(k);
                        seeds.push(Seed::Duplicate);
                        continue;
                    }
                }
                let river = self.base.river_depth(xz).is_some_and(|d| d > 0.);
                seeds.push(if river {
                    Seed::River
                } else if edge(lo, hi) {
                    Seed::Edge
                } else {
                    Seed::Bed
                });
                count += 1;
                indices.push(index);
            }
            for (i, range) in tile.cells.iter().enumerate() {
                let x = ox + i % g.cells();
                let z = oz + i / g.cells();
                let cell = (z / stride * map.dimensions()[0] + x / stride) as u32;
                for (k, tri) in tile.faces[range.start as usize..range.end as usize]
                    .iter()
                    .enumerate()
                {
                    faces.push(Triangle {
                        key: self.face_key([x, z], k),
                        cell,
                        points: tri.map(|v| indices[v as usize]),
                    });
                }
            }
        }
        // Every interior edge has the opposite winding on its neighbouring
        // triangle. Boundary vertices are already seeded.
        let mut offsets = vec![0usize; count + 1];
        for face in &faces {
            for i in face.points {
                offsets[i as usize] += 1;
            }
        }
        let mut total = 0;
        for i in &mut offsets {
            total += *i;
            *i = total;
        }
        let mut edges = vec![0u32; total];
        for face in &faces {
            for k in 0..3 {
                let n = &mut offsets[face.points[k] as usize];
                *n -= 1;
                edges[*n] = face.points[(k + 1) % 3];
            }
        }
        Ok(Topology {
            stride: map.stride(),
            seeds,
            faces,
            offsets,
            edges,
        })
    }
}

fn flood(
    map: Arc<HydrologyMap>,
    mut points: Vec<Vertex>,
    mut queue: BinaryHeap<Node>,
    topology: &Topology,
) -> Result<PoolNetwork, &'static str> {
    let Topology {
        faces,
        offsets,
        edges,
        ..
    } = topology;
    let mut pools = Vec::new();
    let mut stack = Vec::new();
    while let Some(node) = queue.pop() {
        let i = node.index();
        let h = points[i].spill;
        let drain = points[i].drain;
        for &neighbor in &edges[offsets[i]..offsets[i + 1]] {
            let v = &mut points[neighbor as usize];
            if v.spill.is_finite() {
                continue;
            }
            v.drain = drain;
            if v.p.y() >= h {
                v.spill = v.p.y();
                queue.push(Node::new(v.spill, neighbor));
                continue;
            }
            // Fill all connected points below this saddle in one pass.
            let id = pools.len() as u32;
            let mut low = v.p;
            v.spill = h;
            stack.push(neighbor);
            while let Some(k) = stack.pop() {
                let j = k as usize;
                let v = &mut points[j];
                v.pool = id;
                v.drain = PoolOutlet::Pool(id);
                if v.p.y() < low.y() {
                    low = v.p;
                }
                for &m in &edges[offsets[j]..offsets[j + 1]] {
                    let w = &mut points[m as usize];
                    if w.spill.is_finite() {
                        continue;
                    }
                    w.spill = h.max(w.p.y());
                    if w.p.y() < h {
                        stack.push(m);
                    } else {
                        w.drain = PoolOutlet::Pool(id);
                        queue.push(Node::new(w.spill, m));
                    }
                }
            }
            pools.push(Depression {
                bottom: low.y(),
                spill: h,
                center: [low.x(), low.z()],
                outlet: drain,
                capacity: 0.,
            });
        }
    }
    let mut curves = vec![[0.; STEPS + 1]; pools.len()];
    let cell_area = f64::from(map.cell_width()).powi(2);
    let mut parts = BTreeMap::new();
    let mut wet_faces = Vec::new();
    let mut ceiling = vec![f32::NEG_INFINITY; map.cells().len()];
    for f in faces {
        let max = &mut ceiling[f.cell as usize];
        for k in f.points {
            let v = &points[k as usize];
            *max = max.max(v.spill);
        }
        let Some(id) = f
            .points
            .iter()
            .map(|&i| points[i as usize].pool)
            .find(|&i| i != NONE)
        else {
            continue;
        };
        let basin = &mut pools[id as usize];
        let curve = &mut curves[id as usize];
        let bed = f.points.map(|i| points[i as usize].p);
        let [a, b, c] = bed;
        let area = 0.5 * f64::from((b - a).cross(c - a).y().abs());
        let mut y = bed.map(|p| f64::from(p.y()));
        y.sort_unstable_by(f64::total_cmp);
        let share = parts
            .entry((f.cell, id))
            .or_insert((0.0, [0.; STEPS + 1], [0f32; STEPS + 1]));
        for (k, entry) in curve.iter_mut().enumerate().skip(1) {
            let h = f64::from(basin.bottom)
                + (f64::from(basin.spill) - f64::from(basin.bottom)) * (k as f64 / STEPS as f64);
            let volume = area * mean_depth(y, h).max(0.);
            *entry += volume;
            share.1[k] += volume;
            share.2[k] += (area * submerged(y, h) / cell_area) as f32;
        }
        basin.capacity = curve[STEPS];
        wet_faces.push(PoolFace {
            key: f.key,
            pool: id,
            bed,
        });
    }
    wet_faces.sort_unstable_by_key(|f| f.key);
    // Attribute runoff by horizontal area. Only intercept it in the cells
    // reached by that pool. Distant slopes retain the coarse travel time.
    let mut active = vec![false; map.cells().len()];
    for &(i, _) in parts.keys() {
        active[i as usize] = true;
    }
    for f in faces {
        if !active[f.cell as usize] {
            continue;
        }
        let [a, b, c] = f.points.map(|k| &points[k as usize]);
        let sink = [a, b, c]
            .into_iter()
            .min_by(|a, b| a.p.y().total_cmp(&b.p.y()))
            .unwrap();
        if let PoolOutlet::Pool(id) = sink.drain
            && let Some(s) = parts.get_mut(&(f.cell, id))
        {
            s.0 += 0.5 * f64::from((b.p - a.p).cross(c.p - a.p).y().abs()) / cell_area;
        }
    }
    let mut offsets = vec![0; map.cells().len() + 1];
    let mut shares = Vec::with_capacity(parts.len());
    let mut remaining = 1f64;
    let mut portions = Vec::with_capacity(parts.len());
    let mut covers = Vec::with_capacity(parts.len());
    for ((i, pool), (amount, curve, cover)) in parts {
        let count = &mut offsets[i as usize + 1];
        if *count == 0 {
            remaining = 1.;
        }
        *count += 1;
        let intake = amount.min(remaining);
        remaining -= intake;
        shares.push(PoolShare {
            cell: i,
            pool,
            intake,
            capacity: curve[STEPS],
            full_cover: cover[STEPS],
        });
        portions.push(curve);
        covers.push(cover);
    }
    for i in 1..offsets.len() {
        offsets[i] += offsets[i - 1];
    }
    Ok(PoolNetwork {
        channel_cover: vec![0.; map.cells().len()],
        river: WaterSheet::default(),
        covers,
        map,
        pools,
        faces: wet_faces,
        curves,
        portions,
        shares,
        offsets,
        ceiling,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DetailLevel, GridSpec, GroundRelief, TerrainSample, TerrainSnapshot};
    #[test]
    fn priority_preserves_height_and_vertex_order() {
        let elevations = [
            1.,
            0.,
            -0.,
            f32::MAX,
            -1.,
            0.,
            f32::MIN,
            -1.,
            f32::MIN_POSITIVE,
        ];
        let mut heap = BinaryHeap::new();
        let mut order = Vec::new();
        for (i, h) in elevations.into_iter().enumerate() {
            heap.push(Node::new(h, i as u32));
            order.push(i);
        }
        order.sort_by(|&a, &b| elevations[a].total_cmp(&elevations[b]).then(a.cmp(&b)));
        for i in order {
            assert_eq!(heap.pop().unwrap().index(), i);
        }
    }

    #[test]
    fn clipped_depth_integral() {
        assert_eq!(submerged([0.; 3], 0.), 0.);
        assert_eq!(submerged([0.; 3], 1.), 1.);
        assert_eq!(submerged([0., 1., 1.], 0.5), 0.25);
        assert_eq!(submerged([0., 0., 1.], 0.5), 0.75);
        assert_eq!(mean_depth([0., 0., 0.], 2.), 2.);
        assert_eq!(mean_depth([1., 2., 2.], 1.), 0.);
        assert!((mean_depth([0., 1., 1.], 0.5) - 1. / 24.).abs() < 1e-12);
        assert!((mean_depth([0., 0., 1.], 0.5) - 5. / 24.).abs() < 1e-12);
    }
    #[test]
    fn conservative_floor_changes_only_the_storage_bed() {
        let g = GridSpec {
            origin: [-1, -1],
            spacing_mm: 8000,
            tile_cells: 2,
            tiles: [1, 1],
        }
        .try_into()
        .unwrap();
        let base = TerrainSnapshot::from_fn(g, 1, |_| TerrainSample::soil(5.)).unwrap();
        let map = Arc::new(HydrologyMap::build(&base, 1).unwrap());
        let bed =
            TerrainDetail::sample(&base, 8, |_| DetailLevel::Base, |_| unreachable!()).unwrap();
        let mut lower = [5.; 9];
        assert!(bed.drainage_below(map.clone(), &lower[..8]).is_err());
        for v in [5.5, f32::NEG_INFINITY, f32::NAN] {
            lower[4] = v;
            assert!(bed.drainage_below(map.clone(), &lower).is_err());
        }
        lower[4] = 3.;
        let ponds = bed.drainage_below(map.clone(), &lower).unwrap();
        assert_eq!(ponds.pools().len(), 1);
        let pool = &ponds.pools()[0];
        assert_eq!((pool.bottom, pool.spill), (3., 5.));
        assert!(pool.capacity_m3() > 0.);
        assert_eq!(ponds.at(bed.hit([0., 0.]).unwrap()), Some(0));
        assert_eq!(bed.height([0., 0.]), Some(5.));
        assert!(bed.drainage(map).unwrap().pools().is_empty());
    }

    #[test]
    fn buried_rut_crosses_four_tiles_without_double_counting() {
        let g = GridSpec {
            origin: [-4, -4],
            spacing_mm: 500,
            tile_cells: 4,
            tiles: [2, 2],
        }
        .try_into()
        .unwrap();
        let base = TerrainSnapshot::from_fn(g, 1, |_| TerrainSample::soil(0.)).unwrap();
        let map = HydrologyMap::build(&base, 4).unwrap();
        assert!(map.basins().is_empty());
        let ground = TerrainDetail::sample(
            &base,
            10000,
            |_| DetailLevel::Eighth,
            |s| {
                let [x, z] = s.world;
                GroundRelief {
                    elevation: (x.abs().max(z.abs()) - 0.25).min(0.),
                    compaction: 0.,
                }
            },
        )
        .unwrap();
        let map = Arc::new(map);
        let smaller = GridSpec {
            tiles: [1, 1],
            ..g.spec()
        }
        .try_into()
        .unwrap();
        let other = TerrainSnapshot::from_fn(smaller, 1, |_| TerrainSample::soil(0.)).unwrap();
        let wrong = Arc::new(HydrologyMap::build(&other, 4).unwrap());
        assert!(matches!(
            ground.drainage_while(wrong, None, |_| panic!("invalid grid reached the editor")),
            Err("drainage grid mismatch")
        ));
        let (net, plan) = ground.drainage_after(map.clone(), None).unwrap();
        // Fill the rut while retaining every seam and outlet. A cached
        // connection must not carry the previous basin or its capacity.
        let flat = TerrainDetail::sample(
            &base,
            10000,
            |_| DetailLevel::Eighth,
            |_| GroundRelief {
                elevation: 0.,
                compaction: 0.,
            },
        )
        .unwrap();
        let (filled, next) = flat.drainage_after(map.clone(), Some(&plan)).unwrap();
        assert!(Arc::ptr_eq(&plan.topology, &next.topology));
        assert!(filled.pools().is_empty());
        assert!(filled.encode() == flat.drainage(map).unwrap().encode());
        let (_, restored) = ground
            .drainage_after(
                Arc::new(HydrologyMap::build(&base, 2).unwrap()),
                Some(&next),
            )
            .unwrap();
        assert!(!Arc::ptr_eq(&restored.topology, &next.topology));
        assert_eq!(net.pools.len(), 1);
        let basin = &net.pools[0];
        assert_eq!(basin.outlet, PoolOutlet::Edge);
        assert_eq!(net.shares.len(), 4);
        assert_eq!(net.at(ground.hit([0., 0.]).unwrap()), Some(0));
        assert!((basin.capacity_m3() - 1. / 48.).abs() < 0.001);
        let mut covered = 0.;
        for k in 0..=100 {
            let amount = basin.capacity_m3() * (k as f64 / 100.);
            let sample = net.sample(0, amount);
            let level = sample.level_m;
            assert!((basin.bottom..=basin.spill).contains(&level));
            let (sum, coverage) = (0..net.shares.len())
                .map(|j| net.projection(j, sample))
                .fold((0., 0.), |(v, c), (a, b)| (v + a, c + b));
            assert!((sum - amount).abs() < 1e-8);
            let next = coverage * net.map.cell_width().powi(2);
            assert!(next >= covered);
            covered = next;
        }
        assert!((0.22..=0.251).contains(&covered), "{covered}");
    }
}
