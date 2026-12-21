use super::*;

const N: usize = DetailLevel::Eighth as usize;
const BLOCK: usize = 8;
const SIDES: [[usize; 2]; 4] = [[0, 0], [0, 1], [1, 1], [1, 0]];

struct Layout {
    grid: TerrainGrid,
    width: usize,
    height: usize,
    levels: Vec<DetailLevel>,
}

impl Layout {
    fn segments(&self, [x, z]: [usize; 2]) -> usize {
        if x < self.width && z < self.height {
            self.levels[z * self.width + x] as usize
        } else {
            1
        }
    }

    // Split only the outer edge of quads touching a finer neighbour. Use
    // the identical enumeration for the budget and for emitting the mesh.
    fn quads(
        &self,
        [x, z]: [usize; 2],
        mut visit: impl FnMut(usize, usize, usize, [usize; 4]) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let segments = self.segments([x, z]);
        let step = N / segments;
        let splits = [
            [x.wrapping_sub(1), z],
            [x, z + 1],
            [x + 1, z],
            [x, z.wrapping_sub(1)],
        ]
        .map(|p| (self.segments(p) / segments).max(1));
        for v in (0..N).step_by(step) {
            for u in (0..N).step_by(step) {
                let outer = [u == 0, v + step == N, u + step == N, v == 0];
                visit(
                    u,
                    v,
                    step,
                    std::array::from_fn(|k| if outer[k] { splits[k] } else { 1 }),
                )?;
            }
        }
        Ok(())
    }
    // A corner belongs to the fine surface when *any* incident cell is
    // fine, even if this tile touches that cell only at a diagonal.
    fn touches(&self, [u, v]: [usize; 2]) -> bool {
        let [x, z] = [u / N, v / N];
        let west = u.is_multiple_of(N);
        let north = v.is_multiple_of(N);
        self.segments([x, z]) > 1
            || west && self.segments([x.wrapping_sub(1), z]) > 1
            || north && self.segments([x, z.wrapping_sub(1)]) > 1
            || west && north && self.segments([x.wrapping_sub(1), z.wrapping_sub(1)]) > 1
    }
    fn site(&self, at: [usize; 2]) -> DetailSite {
        let cell = [
            (at[0] / N).min(self.width - 1),
            (at[1] / N).min(self.height - 1),
        ];
        let fraction = std::array::from_fn(|k| (at[k] - cell[k] * N) as f32 / N as f32);
        let a = self.grid.world(cell);
        let b = self.grid.world(cell.map(|v| v + 1));
        let world = std::array::from_fn(|k| {
            if fraction[k] == 1. {
                b[k]
            } else {
                a[k] + (b[k] - a[k]) * fraction[k]
            }
        });
        DetailSite {
            cell,
            fraction,
            world,
        }
    }
}

pub(super) fn prepare(
    base: &TerrainSnapshot,
    limit: usize,
    mut refine: impl FnMut([usize; 2]) -> DetailLevel,
    mut relief: impl FnMut(DetailSite) -> GroundRelief,
    previous: Option<(&TerrainDetail, &[bool])>,
) -> Result<TerrainDetail, &'static str> {
    let grid = base.grid();
    let [width, height] = grid.dimensions().map(|d| d - 1);
    let n = grid.cells();
    let mut layout = Layout {
        grid,
        width,
        height,
        levels: vec![DetailLevel::Base; width * height],
    };
    let cached = |id| {
        let (old, changed) = previous?;
        let [x, z] = grid.tile_origin(id);
        let x0 = x.saturating_sub(1);
        let x1 = (x + n + 1).min(width);
        if (z.saturating_sub(1)..=(z + n + 1).min(height))
            .any(|j| changed[j * (width + 1) + x0..=j * (width + 1) + x1].contains(&true))
        {
            return None;
        }
        old.tile(id)
    };
    // Re-evaluate resolution only on rebuilt tiles and their immediate
    // neighbours. Call the recipe at most once per cell in row-major order.
    let mut needed = vec![previous.is_none(); width * height];
    if previous.is_some() {
        for id in grid.tiles().filter(|&id| cached(id).is_none()) {
            let [x, z] = grid.tile_origin(id);
            for j in z.saturating_sub(1)..(z + n + 1).min(height) {
                needed[j * width + x.saturating_sub(1)..j * width + (x + n + 1).min(width)]
                    .fill(true);
            }
        }
    }
    for (k, level) in layout.levels.iter_mut().enumerate() {
        if needed[k] {
            *level = refine([k % width, k / width]);
        }
    }
    let mut remaining = limit;
    for id in grid.tiles() {
        if let Some(tile) = cached(id) {
            remaining = remaining
                .checked_sub(tile.faces.len())
                .ok_or("terrain detail triangle budget")?;
            continue;
        }
        let [x, z] = grid.tile_origin(id);
        for p in (z..z + n).flat_map(|j| (x..x + n).map(move |i| [i, j])) {
            layout.quads(p, |_, _, _, sides| {
                let faces = if sides == [1; 4] {
                    2
                } else {
                    sides.iter().sum()
                };
                remaining = remaining
                    .checked_sub(faces)
                    .ok_or("terrain detail triangle budget")?;
                Ok(())
            })?;
        }
    }

    let mut tiles = Vec::with_capacity(grid.tile_count());
    let mut seams = BTreeMap::<[u32; 2], (Vec3, f32, Vec3)>::new();
    let mut boundary = Vec::new();
    let side = n * N + 1;
    // Only the last row of one strip is needed by the next strip.
    let last_row = side * BLOCK * N;
    let mut slots = vec![u32::MAX; last_row + side];
    for (page, id) in grid.tiles().enumerate() {
        let [ox, oz] = grid.tile_origin(id);
        let first = boundary.len();
        let mut tile = if let Some(old) = cached(id) {
            let mut tile = old.clone();
            tile.normals.clear();
            let lo = grid.world([ox, oz]);
            let hi = grid.world([ox + n, oz + n]);
            for (i, p) in tile.points.iter().enumerate() {
                if p.x() == lo[0] || p.z() == lo[1] || p.x() == hi[0] || p.z() == hi[1] {
                    boundary.push((page, i, [p.x().to_bits(), p.z().to_bits()]));
                }
            }
            tile
        } else {
            let mut tile = DetailTile {
                points: Vec::with_capacity((n + 1).pow(2)),
                normals: Vec::new(),
                wear: Vec::with_capacity((n + 1).pow(2)),
                faces: Vec::with_capacity(2 * n * n),
                cells: vec![0..0; n * n],
            };
            slots[..side].fill(u32::MAX);
            for bz in (0..n).step_by(BLOCK) {
                if bz > 0 {
                    slots.copy_within(last_row.., 0);
                }
                slots[side..].fill(u32::MAX);
                let mut point = |x: usize, z: usize| -> Result<u32, &'static str> {
                    let slot = &mut slots[(z - bz * N) * side + x];
                    if *slot != u32::MAX {
                        return Ok(*slot);
                    }
                    let at = [ox * N + x, oz * N + z];
                    let site = layout.site(at);
                    let s = if layout.touches(at) {
                        relief(site)
                    } else {
                        // Transition centres retain the original diagonal.
                        let elevation = if x.is_multiple_of(N) && z.is_multiple_of(N) {
                            base.vertex(at.map(|i| i / N)).elevation
                        } else {
                            base.height(site.world).ok_or("detail outside grid")?
                        };
                        GroundRelief {
                            elevation,
                            compaction: 0.,
                        }
                    };
                    if !(s.elevation.abs() <= 100_000. && (0. ..=1.).contains(&s.compaction)) {
                        return Err("invalid terrain relief");
                    }
                    *slot = tile.points.len() as u32;
                    tile.points
                        .push(Vec3::new(site.world[0], s.elevation, site.world[1]));
                    tile.wear.push(s.compaction);
                    if x == 0 || z == 0 || x + 1 == side || z + 1 == side {
                        boundary.push((page, *slot as usize, site.world.map(f32::to_bits)));
                    }
                    Ok(*slot)
                };
                // Keep strips short for post-transform cache locality.
                for bx in (0..n).step_by(BLOCK) {
                    for j in bz..(bz + BLOCK).min(n) {
                        for i in bx..(bx + BLOCK).min(n) {
                            let p = [ox + i, oz + j];
                            let start = tile.faces.len() as u32;
                            let [x, z] = [i * N, j * N];
                            layout.quads(p, |u, v, step, sides| {
                                let (x, z) = (x + u, z + v);
                                if sides == [1; 4] {
                                    let (a, b) = (point(x, z)?, point(x + step, z)?);
                                    let (c, d) = (point(x, z + step)?, point(x + step, z + step)?);
                                    tile.faces.extend([[a, c, b], [b, c, d]]);
                                } else {
                                    let center = point(x + step / 2, z + step / 2)?;
                                    let mut last = point(x, z)?;
                                    for (k, pieces) in sides.into_iter().enumerate() {
                                        let a = SIDES[k];
                                        let b = SIDES[(k + 1) % 4];
                                        for s in 1..=pieces {
                                            let at = |k: usize| {
                                                (a[k] * (pieces - s) + b[k] * s) * step / pieces
                                            };
                                            let next = point(x + at(0), z + at(1))?;
                                            tile.faces.push([center, last, next]);
                                            last = next;
                                        }
                                    }
                                }
                                Ok(())
                            })?;
                            tile.cells[j * n + i] = start..tile.faces.len() as u32;
                        }
                    }
                }
            }
            tile
        };
        // Recompute unnormalised sums in the original triangle order.
        // A changed neighbour can affect a shared normal on a reused page.
        tile.normals.resize(tile.points.len(), Vec3::ZERO);
        for face in &tile.faces {
            let [a, b, c] = face.map(|i| tile.points[i as usize]);
            let normal = (b - a).cross(c - a);
            if normal.y() <= 0. {
                return Err("unrepresentable detail spacing");
            }
            for &idx in face {
                tile.normals[idx as usize] += normal;
            }
        }
        for &(_, i, at) in &boundary[first..] {
            let s = seams
                .entry(at)
                .or_insert((tile.points[i], tile.wear[i], Vec3::ZERO));
            if s.0 != tile.points[i] || s.1 != tile.wear[i] {
                return Err("inconsistent terrain detail seam");
            }
            s.2 += tile.normals[i];
        }
        for n in &mut tile.normals {
            *n = n.normalize_or_zero();
        }
        tiles.push(tile);
    }
    for (page, i, at) in boundary {
        tiles[page].normals[i] = seams[&at].2.normalize_or_zero();
    }
    Ok(TerrainDetail {
        base: base.clone(),
        tiles: tiles.into(),
    })
}
