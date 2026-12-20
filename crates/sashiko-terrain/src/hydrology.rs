//! Static drainage topology over a resident window. Only cell centres are
//! sampled. Each square, including a square on a tile edge, has one owner.
use super::{TerrainGrid, TerrainSnapshot};
use std::{cmp::Ordering, collections::BinaryHeap};
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DrainageCell {
    pub elevation: f32,
    pub permeability: f32,
    pub soil_depth: f32,
    pub river_depth: f32,
    /// Minimum free-surface height needed to reach an outlet.
    pub spill_m: f32,
    pub slope: f32,
    pub downstream: Option<u32>,
    pub outlet: u32,
    pub catchment_m2: f32,
    pub basin: Option<u32>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Stage {
    bed: f64,
    volume: f64,
    flooded_area: f64,
}

/// Invert the piecewise-linear volume/level curve without redistributing
/// a separate pool to every cell on every tick.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Basin {
    stages: Box<[Stage]>,
    outlet: u32,
    capacity: f64,
}
impl Basin {
    pub fn overflow_cell(&self) -> usize {
        self.outlet as usize
    }
    pub fn capacity_m3(&self) -> f64 {
        self.capacity
    }
    pub fn level_m(&self, volume_m3: f64) -> f64 {
        let v = volume_m3.clamp(0., self.capacity);
        let k = self
            .stages
            .partition_point(|s| s.volume <= v)
            .saturating_sub(1);
        let s = &self.stages[k];
        s.bed + (v - s.volume) / s.flooded_area
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "StoredMap")]
pub struct HydrologyMap {
    grid: TerrainGrid,
    stride: u16,
    dims: [usize; 2],
    cells: Box<[DrainageCell]>,
    basins: Box<[Basin]>,
    order: Box<[u32]>,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    level: f32,
    id: u32,
}
impl Ord for Node {
    fn cmp(&self, b: &Self) -> Ordering {
        b.level
            .total_cmp(&self.level)
            .then_with(|| b.id.cmp(&self.id))
    }
}
impl PartialOrd for Node {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
impl PartialEq for Node {
    fn eq(&self, b: &Self) -> bool {
        self.cmp(b) == Ordering::Equal
    }
}
impl Eq for Node {}

fn neighbours(i: usize, [w, d]: [usize; 2], mut visit: impl FnMut(usize, f32)) {
    let (x, z) = (i % w, i / w);
    for j in z.saturating_sub(1)..=(z + 1).min(d - 1) {
        for k in x.saturating_sub(1)..=(x + 1).min(w - 1) {
            if j != z || k != x {
                let length = if j != z && k != x {
                    std::f32::consts::SQRT_2
                } else {
                    1.
                };
                visit(j * w + k, length);
            }
        }
    }
}

impl HydrologyMap {
    /// Priority flood from open borders. A flat or a filled pit chooses a
    /// predecessor already reached from a border, so the graph is acyclic.
    pub fn build(surface: &TerrainSnapshot, stride: u16) -> Result<Self, &'static str> {
        let grid = surface.grid();
        if stride == 0 || !grid.spec().tile_cells.is_multiple_of(stride) {
            return Err("drainage stride must divide the terrain tile");
        }
        let dims = grid.dimensions().map(|n| (n - 1) / stride as usize);
        let [w, d] = dims;
        if w * d > 4_194_304 {
            return Err("drainage window exceeds resident budget");
        }
        let dx = grid.spacing() * stride as f32;
        let mut cells = Vec::with_capacity(w * d);
        let mut queue = BinaryHeap::new();
        for z in 0..d {
            for x in 0..w {
                let id = cells.len() as u32;
                let p = center(grid, stride, [x, z]);
                let s = surface.query(p).ok_or("drainage cell outside terrain")?;
                let edge = x == 0 || z == 0 || x + 1 == w || z + 1 == d;
                if edge {
                    queue.push(Node {
                        level: s.elevation,
                        id,
                    });
                }
                cells.push(DrainageCell {
                    elevation: s.elevation,
                    permeability: s.permeability,
                    soil_depth: s.soil_depth,
                    river_depth: s.river_depth,
                    spill_m: if edge { s.elevation } else { f32::INFINITY },
                    slope: 0.,
                    downstream: None,
                    outlet: id,
                    catchment_m2: dx * dx,
                    basin: None,
                });
            }
        }
        let mut order = Vec::with_capacity(cells.len());
        while let Some(Node { level, id }) = queue.pop() {
            let i = id as usize;
            order.push(id);
            let mut steepest = 0.;
            let mut parent = cells[i].downstream;
            neighbours(i, dims, |j, len| {
                if cells[j].spill_m.is_infinite() {
                    let spill = cells[j].elevation.max(level);
                    cells[j].downstream = Some(id);
                    cells[j].spill_m = spill;
                    queue.push(Node {
                        level: spill,
                        id: j as u32,
                    });
                }
                // All strictly lower levels have already left the queue.
                let slope = (level - cells[j].spill_m) / (dx * len);
                if parent.is_some() && slope > steepest {
                    steepest = slope;
                    parent = Some(j as u32);
                }
            });
            if let Some(next) = parent {
                cells[i].downstream = parent;
                cells[i].slope = steepest;
                cells[i].outlet = cells[next as usize].outlet;
            }
        }
        order.reverse();
        for &i in &order {
            let c = cells[i as usize];
            if let Some(j) = c.downstream {
                cells[j as usize].catchment_m2 += c.catchment_m2;
            }
        }
        let basins = join_basins(&mut cells, dims, &order, dx as f64);
        Ok(Self {
            grid,
            stride,
            dims,
            cells: cells.into(),
            basins: basins.into(),
            order: order.into(),
        })
    }
    pub fn grid(&self) -> TerrainGrid {
        self.grid
    }
    pub fn stride(&self) -> u16 {
        self.stride
    }
    pub fn dimensions(&self) -> [usize; 2] {
        self.dims
    }
    pub fn cell_width(&self) -> f32 {
        self.grid.spacing() * self.stride as f32
    }
    pub fn cells(&self) -> &[DrainageCell] {
        &self.cells
    }
    pub fn basins(&self) -> &[Basin] {
        &self.basins
    }
    /// Upstream to downstream. All receivers follow all their donors.
    pub fn order(&self) -> &[u32] {
        &self.order
    }
    pub fn center(&self, i: usize) -> [f32; 2] {
        center(self.grid, self.stride, [i % self.dims[0], i / self.dims[0]])
    }
    pub fn index(&self, p: [f32; 2]) -> Option<usize> {
        if !self.grid.contains(p) {
            return None;
        }
        let [x, z] = self
            .grid
            .lattice(p)
            .map(|v| v as usize / self.stride as usize);
        Some(z.min(self.dims[1] - 1) * self.dims[0] + x.min(self.dims[0] - 1))
    }
}

fn center(g: TerrainGrid, stride: u16, p: [usize; 2]) -> [f32; 2] {
    let a = g.world(p.map(|v| v * stride as usize));
    let b = g.world(p.map(|v| (v + 1) * stride as usize));
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

fn join_basins(cells: &mut [DrainageCell], dims: [usize; 2], order: &[u32], dx: f64) -> Vec<Basin> {
    let mut basins = Vec::new();
    let mut members = Vec::new();
    let area = dx * dx;
    // Earliest discovered point in the component has its receiver outside.
    for &start in order.iter().rev() {
        let i = start as usize;
        let c = cells[i];
        if c.basin.is_some() || c.elevation >= c.spill_m {
            continue;
        }
        let id = Some(basins.len() as u32);
        cells[i].basin = id;
        members.clear();
        members.push(i);
        let mut head = 0;
        while head < members.len() {
            let k = members[head];
            head += 1;
            neighbours(k, dims, |j, _| {
                if cells[j].basin.is_none()
                    && cells[j].elevation < c.spill_m
                    && cells[j].spill_m == c.spill_m
                {
                    cells[j].basin = id;
                    members.push(j);
                }
            });
        }
        members.sort_unstable_by(|&a, &b| cells[a].elevation.total_cmp(&cells[b].elevation));
        let mut stages = Vec::with_capacity(members.len());
        let (mut volume, mut last, mut flooded_area) = (0., cells[members[0]].elevation as f64, 0.);
        for &j in &members {
            let bed = cells[j].elevation as f64;
            volume += (bed - last) * flooded_area;
            flooded_area += area;
            last = bed;
            stages.push(Stage {
                bed,
                volume,
                flooded_area,
            });
        }
        let capacity = volume + (c.spill_m as f64 - last) * flooded_area;
        basins.push(Basin {
            stages: stages.into(),
            capacity,
            outlet: c.downstream.expect("interior spill receiver"),
        });
    }
    basins
}

#[derive(serde::Deserialize)]
struct StoredMap {
    grid: TerrainGrid,
    stride: u16,
    dims: [usize; 2],
    cells: Box<[DrainageCell]>,
    basins: Box<[Basin]>,
    order: Box<[u32]>,
}
impl TryFrom<StoredMap> for HydrologyMap {
    type Error = &'static str;
    fn try_from(m: StoredMap) -> Result<Self, Self::Error> {
        let StoredMap {
            grid,
            stride,
            dims,
            cells,
            basins,
            order,
        } = m;
        let n = cells.len();
        let invalid = "invalid stored drainage";
        if stride == 0
            || !grid.spec().tile_cells.is_multiple_of(stride)
            || dims != grid.dimensions().map(|x| (x - 1) / stride as usize)
            || n != dims[0] * dims[1]
            || order.len() != n
        {
            return Err(invalid);
        }
        let mut seen = vec![false; n];
        for &i in order.iter().rev() {
            let c = cells.get(i as usize).ok_or(invalid)?;
            if seen[i as usize]
                || c.downstream
                    .is_some_and(|j| seen.get(j as usize) != Some(&true))
                || c.basin.is_some_and(|k| k as usize >= basins.len())
                || c.outlet as usize >= n
                || !(0.0..=1.).contains(&c.permeability)
                || c.soil_depth < 0.
                || c.river_depth < 0.
                || c.catchment_m2 < 0.
            {
                return Err(invalid);
            }
            seen[i as usize] = true;
        }
        if basins.iter().any(|b| {
            b.outlet as usize >= n
                || b.capacity < 0.
                || b.stages.is_empty()
                || b.stages.iter().any(|s| s.flooded_area <= 0.)
        }) {
            return Err(invalid);
        }
        Ok(Self {
            grid,
            stride,
            dims,
            cells,
            basins,
            order,
        })
    }
}
