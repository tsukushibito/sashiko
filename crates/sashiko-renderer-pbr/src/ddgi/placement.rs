use super::{DdgiTracking, DdgiVolume};
use crate::core::graph::GraphError;
use std::collections::BTreeMap;

type Point = [f64; 3];
type Triangle = [[f32; 3]; 3];
type Bin = ([i32; 3], u8);
const HEADER: usize = 28;
/// Sparse surface samples and initial state for one DDGI lattice (one or two levels).
pub struct DdgiPlacement {
    pub(super) volume: DdgiVolume,
    pub(super) tracking: Option<DdgiTracking>,
    pub(super) triangles: usize,
    data: Vec<[u8; 4]>,
}

impl DdgiPlacement {
    /// Prepare once from the opaque triangles in material record order.
    pub fn fixed(volume: DdgiVolume, triangles: &[Triangle]) -> Result<Self, GraphError> {
        Self::build(volume, None, triangles)
    }

    /// Prepare camera-tracked relocation with all triangles as receiving surfaces.
    pub fn tracked(config: DdgiTracking, triangles: &[Triangle]) -> Result<Self, GraphError> {
        Self::build(config.near, Some(config), triangles)
    }

    /// Use only `receivers` to choose probe relocation targets. Supply both
    /// slices, in order, to the tracing backend and material buffer. Clearance,
    /// visibility and lighting rays still interact with every triangle.
    pub fn tracked_with_occluders(
        config: DdgiTracking,
        receivers: &[Triangle],
        occluders: &[Triangle],
    ) -> Result<Self, GraphError> {
        if occluders.iter().flatten().flatten().any(|v| !v.is_finite()) {
            return Err(GraphError::invalid_input("invalid DDGI surface"));
        }
        let mut placement = Self::tracked(config, receivers)?;
        placement.triangles += occluders.len();
        Ok(placement)
    }

    /// Upload to the persistent placement buffer once, alongside the cleared atlas.
    pub fn initial_data(&self) -> &[u8] {
        self.data.as_flattened()
    }
    /// Offset of eight u32 counters per physical probe: classification, pilot,
    /// static lighting, dynamic lighting, reverse visibility, shadow, placement,
    /// and one reserved word. For SDF slots 1, 3, 4 instead hold traversal
    /// steps, triangle tests and incomplete queries (excluding placement).
    /// Slot 7 flags a placement that could not finish SDF traversal.
    /// Reset at every placement dispatch.
    #[cfg(feature = "vulkan-diagnostics")]
    pub fn ray_count_offset(&self) -> u64 {
        let probes = self
            .tracking
            .map_or(self.volume.probe_count(), DdgiTracking::probes);
        self.initial_data().len() as u64 - u64::from(probes) * 32
    }

    fn build(
        volume: DdgiVolume,
        tracking: Option<DdgiTracking>,
        triangles: &[Triangle],
    ) -> Result<Self, GraphError> {
        let probes = tracking.map_or(volume.probe_count(), DdgiTracking::probes);
        let mut data = vec![[0; 4]; 4 * (HEADER + 2 * probes as usize)];
        for (level, grid) in [Some(volume), tracking.and_then(|c| c.far)]
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mut bins = BTreeMap::new();
            for tri in triangles {
                collect(grid, *tri, tracking.is_none(), &mut bins)?;
            }
            let cells = bins
                .keys()
                .map(|k| k.0)
                .fold((None, 0), |(prev, n), cell| {
                    (Some(cell), n + usize::from(prev != Some(cell)))
                })
                .1;
            let index = data.len() / 4;
            let first = index + cells + 1;
            let end = first + 2 * bins.len();
            if end > (i32::MAX as usize) / 16 {
                return Err(GraphError::invalid_input("DDGI surface index too large"));
            }
            data[level * 4..level * 4 + 3].copy_from_slice(
                &[
                    grid.origin_bias[0],
                    grid.origin_bias[1],
                    grid.origin_bias[2],
                ]
                .map(f32::to_le_bytes),
            );
            data[level * 4 + 3] = (index as u32).to_le_bytes();
            data[8 + level] = (cells as u32).to_le_bytes();
            data.resize(4 * first, [0; 4]);
            let mut prev = None;
            let mut row = index;
            for ((cell, _), surface) in bins {
                if prev != Some(cell) {
                    data[row * 4..row * 4 + 3].copy_from_slice(&cell.map(i32::to_le_bytes));
                    data[row * 4 + 3] = ((data.len() / 4) as u32).to_le_bytes();
                    prev = Some(cell);
                    row += 1;
                }
                data.extend(surface.point.map(|x| (x as f32).to_le_bytes()));
                data.push((surface.area as f32).to_le_bytes());
                data.extend(surface.normal.map(|x| (x as f32).to_le_bytes()));
                data.push([0; 4]);
            }
            data[row * 4 + 3] = (end as u32).to_le_bytes();
        }
        #[cfg(feature = "vulkan-diagnostics")]
        data.resize(data.len() + 8 * probes as usize, [0; 4]);
        Ok(Self {
            volume,
            tracking,
            triangles: triangles.len(),
            data,
        })
    }
}

#[derive(Default)]
struct Surface {
    point: Point,
    normal: Point,
    largest: f64,
    area: f64,
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(p: Point) -> f64 {
    p.iter().map(|v| v * v).sum::<f64>().sqrt()
}

// A triangle clipped by six half spaces has at most nine vertices.
#[derive(Clone, Copy)]
struct Polygon {
    pts: [Point; 12],
    n: usize,
}
impl Polygon {
    fn clip(&self, axis: usize, limit: f64, above: bool) -> Self {
        let mut out = Self {
            pts: [[0.; 3]; 12],
            n: 0,
        };
        if self.n == 0 {
            return out;
        }
        let mut a = self.pts[self.n - 1];
        for &b in &self.pts[..self.n] {
            if (a[axis] < limit && b[axis] > limit) || (b[axis] < limit && a[axis] > limit) {
                let t = (limit - a[axis]) / (b[axis] - a[axis]);
                out.pts[out.n] = std::array::from_fn(|i| a[i] + t * (b[i] - a[i]));
                out.pts[out.n][axis] = limit;
                out.n += 1;
            }
            let retained = if above {
                b[axis] >= limit
            } else {
                b[axis] <= limit
            };
            if retained {
                out.pts[out.n] = b;
                out.n += 1;
            }
            a = b;
        }
        out
    }
}

fn collect(
    grid: DdgiVolume,
    triangle: Triangle,
    fixed: bool,
    bins: &mut BTreeMap<Bin, Surface>,
) -> Result<(), GraphError> {
    let tri = triangle.map(|p| p.map(f64::from));
    if tri.iter().flatten().any(|v| !v.is_finite()) {
        return Err(GraphError::invalid_input("invalid DDGI surface"));
    }
    let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let magnitude = length(n);
    if magnitude == 0. {
        return Ok(());
    }
    let normal = n.map(|x| x / magnitude);
    let axis = (0..3)
        .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
        .unwrap();
    let direction = axis as u8 * 2 + u8::from(n[axis] < 0.);
    let mut poly = Polygon {
        pts: [[0.; 3]; 12],
        n: 3,
    };
    poly.pts[..3].copy_from_slice(&tri);

    // Clip one axis at a time so a long diagonal does not visit its whole bounding box.
    let range = |p: Polygon, axis: usize| -> Result<std::ops::RangeInclusive<i32>, GraphError> {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for pt in &p.pts[..p.n] {
            let v = ((pt[axis] - f64::from(grid.origin_bias[axis])) * 2.
                / f64::from(grid.step_limit[axis]))
            .floor();
            lo = lo.min(v);
            hi = hi.max(v);
        }
        if fixed {
            // Gather clamps receivers in the boundary inset to the outermost cell.
            let last = f64::from(2 * (grid.counts[axis] - 1) - 1);
            lo = lo.clamp(0., last);
            hi = hi.clamp(0., last);
        }
        if lo < -8388608. || hi > 8388608. || hi - lo > 1048576. {
            return Err(GraphError::invalid_input(
                "DDGI surface grid exceeds addressable extent",
            ));
        }
        Ok(lo as i32..=hi as i32)
    };
    let slab = |p: Polygon, axis: usize, coord: i32| {
        let edge = |k| {
            f64::from(grid.origin_bias[axis])
                + f64::from(k) * f64::from(grid.step_limit[axis]) * 0.5
        };
        let inset = f64::from(grid.origin_bias[3]) * 1.0001;
        let lo = edge(coord) - if fixed && coord == 0 { inset } else { 0. };
        let hi = edge(coord + 1)
            + if fixed && coord + 1 == 2 * (grid.counts[axis] as i32 - 1) {
                inset
            } else {
                0.
            };
        p.clip(axis, lo, true).clip(axis, hi, false)
    };
    for x in range(poly, 0)? {
        let x_slice = slab(poly, 0, x);
        if x_slice.n < 3 {
            continue;
        }
        for y in range(x_slice, 1)? {
            let y_slice = slab(x_slice, 1, y);
            if y_slice.n < 3 {
                continue;
            }
            for z in range(y_slice, 2)? {
                let p = slab(y_slice, 2, z);
                if p.n < 3 {
                    continue;
                }
                let mut moment = [0.; 3];
                let mut area = 0.;
                for i in 2..p.n {
                    let [a, b, c] = [p.pts[0], p.pts[i - 1], p.pts[i]];
                    let weight = length(cross(sub(b, a), sub(c, a))) * 0.5;
                    for j in 0..3 {
                        moment[j] += weight * (a[j] + b[j] + c[j]) / 3.;
                    }
                    area += weight;
                }
                if area == 0. {
                    continue;
                }
                let indices = [x, y, z];
                let cell = indices.map(|v| v.div_euclid(2));
                let subcell = (x & 1) | ((y & 1) << 1) | ((z & 1) << 2);
                let bin = bins
                    .entry((cell, subcell as u8 * 6 + direction))
                    .or_default();
                bin.area += area;
                if bin.area > f64::from(f32::MAX) {
                    return Err(GraphError::invalid_input("DDGI surface area overflow"));
                }
                // Keep a true point on one clipped primitive even for noncoplanar faces.
                if area > bin.largest {
                    bin.largest = area;
                    bin.point = moment.map(|v| v / area);
                    bin.normal = normal;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn occluders_keep_the_complete_scene_count_without_adding_relocation_targets() {
        let volume = DdgiVolume::new([-1.; 3], [1.; 3], [4; 3]).unwrap();
        let config = DdgiTracking::new(volume, 8, Some((2, 4)), true).unwrap();
        let floor = [[-1., 0., -1.], [0., 0., 1.], [1., 0., -1.]];
        let wall = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let ground = DdgiPlacement::tracked(config, &[floor]).unwrap();
        let full = DdgiPlacement::tracked(config, &[floor, wall]).unwrap();
        let selected = DdgiPlacement::tracked_with_occluders(config, &[floor], &[wall]).unwrap();
        assert_eq!(selected.triangles, full.triangles);
        assert_eq!(selected.initial_data(), ground.initial_data());
        assert!(selected.initial_data().len() < full.initial_data().len());
        let invalid = [[f32::NAN; 3]; 3];
        assert!(DdgiPlacement::tracked_with_occluders(config, &[floor], &[invalid]).is_err());
    }

    #[test]
    fn clipping_preserves_area_sidedness_and_boundary_receivers() {
        let volume = DdgiVolume::new([-1.; 3], [1.; 3], [4; 3]).unwrap();
        for z in [-1., 0., 1.] {
            let triangle = [[-1., -1., z], [1., -1., z], [0., 1., z]];
            let mut bins = BTreeMap::new();
            for tri in [triangle, [triangle[2], triangle[1], triangle[0]]] {
                collect(volume, tri, true, &mut bins).unwrap();
            }
            for direction in [-1., 1.] {
                let mut area = 0.;
                for surface in bins.values().filter(|s| s.normal[2] == direction) {
                    assert!((surface.point[2] - f64::from(z)).abs() < 1e-8);
                    assert!(surface.point[0].abs() <= (1. - surface.point[1]) * 0.5 + 1e-8);
                    area += surface.area;
                }
                assert!((area - 2.).abs() < 1e-8, "{z}: {area}");
            }
        }
    }
    #[test]
    fn separate_storeys_in_a_cell_keep_real_surface_points() {
        let volume = DdgiVolume::new([-1.; 3], [1.; 3], [2; 3]).unwrap();
        let mut bins = BTreeMap::new();
        for y in [-0.25, 0.25] {
            collect(
                volume,
                [[-0.75, y, -0.75], [0.75, y, 0.75], [0.75, y, -0.75]],
                true,
                &mut bins,
            )
            .unwrap();
        }
        for y in [-0.25, 0.25] {
            let area: f64 = bins
                .values()
                .filter(|s| (s.point[1] - y).abs() < 1e-8)
                .map(|s| s.area)
                .sum();
            assert!((area - 1.125).abs() < 1e-8);
        }
    }
}
