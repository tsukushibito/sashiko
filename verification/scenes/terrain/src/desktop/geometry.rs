//! Authoritative grid vertices and the corresponding mesh pages for the lab.
//! Only the ray scene uses coarse distant occluders and small shrub proxies.
use super::*;
use sashiko::terrain::{TerrainChangeSet, TerrainSnapshot, TileId};
use sashiko_renderer::pbr::PbrVertex;
use std::{f32::consts::TAU, ops::Range};
mod cover;
pub(super) use cover::{Cover, Models};

pub(super) const SOIL: usize = 0;
pub(super) const RIVER: usize = 1;
pub(super) const ROCK: usize = 2;
pub(super) const SHRUB: usize = 3;
pub(super) const GRASS: usize = 4;
pub(super) const POOL: usize = 5;
pub(super) const POOLS: usize = 2;
pub(super) const BARK: usize = 6;
pub(super) const TWIGS: usize = 7;
pub(super) const NAMES: [&str; 8] = [
    "ground", "river", "boulder", "shrub", "grass", "pool", "boulder", "shrub",
];
// Keep the four central tiles independent. The 16-draw tier leaves
// two more slots for separate near/far rock and shrub geometry.
pub(super) const TILES: [&[TileId]; 6] = [
    &[[0, 0], [1, 0], [2, 0], [3, 0], [0, 1], [3, 1]],
    &[[0, 3], [1, 3], [2, 3], [3, 3], [0, 2], [3, 2]],
    &[[1, 1]],
    &[[2, 1]],
    &[[1, 2]],
    &[[2, 2]],
];
pub(super) const OBJECTS: usize = TILES.len() + 8 + POOLS;

#[derive(Default)]
struct Buffer {
    vertices: Vec<PbrVertex>,
    indices: Vec<u32>,
}
impl Buffer {
    fn add(&mut self, p: Vec3, n: Vec3, uv: [f32; 2]) -> Result<()> {
        // Tangent +X, bitangent -Z on the horizontal plane.
        let axis = if n.x().abs() > 0.999 {
            Vec3::Z
        } else {
            Vec3::X
        };
        let t = (axis - n * n.dot(axis)).normalize_or_zero();
        self.vertices.push(PbrVertex::new(
            p.to_array(),
            n.to_array(),
            [t.x(), t.y(), t.z(), 1.],
            uv,
        )?);
        Ok(())
    }
    fn finish(mut self) -> Result<MeshData> {
        // Keep object IDs and instance capacity stable on documents where a
        // river or a species has been removed entirely.
        if self.indices.is_empty() {
            self.triangle(
                [Vec3::ZERO, Vec3::X, Vec3::Z].map(|v| v - Vec3::Y * 120.),
                Vec3::Y,
            )?;
        }
        Ok(MeshData::pbr(&self.vertices, &self.indices)?)
    }
    fn triangle(&mut self, face: [Vec3; 3], n: Vec3) -> Result<()> {
        for p in face {
            self.indices.push(self.vertices.len() as u32);
            self.add(p, n, [p.x() / 3., -p.z() / 3.])?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Rays {
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub materials: Vec<u8>,
    pub soil: Range<u32>,
    pub groups: Vec<Range<u32>>,
    pub types: Vec<usize>,
    pub receivers: usize,
}
impl Rays {
    fn len(&self) -> u32 {
        self.triangles.len() as u32
    }
    fn push(&mut self, pts: [Vec3; 3], rgb: [f32; 3]) {
        let [a, b, c] = pts;
        let n = (b - a).cross(c - a);
        if n.dot(n) < 1e-10 {
            return;
        }
        let n = n.normalize_or_zero();
        self.triangles.push(pts.map(Vec3::to_array));
        self.materials.extend(
            [n.x(), n.y(), n.z(), 0., rgb[0], rgb[1], rgb[2], 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
    }
    fn group(&mut self, kind: usize, first: u32) {
        if first < self.len() {
            self.groups.push(first..self.len());
            self.types.push(kind);
        }
    }
    fn terrain(&mut self, ground: &TerrainSnapshot) {
        let g = ground.grid();
        // Cover the stream, bank, valley walls and visible sheltering rocks.
        let point = |i, j| {
            let [x, z] = g.world([i, j]);
            Vec3::new(x, ground.vertex([i, j]).elevation, z)
        };
        for j in (144..352).step_by(2) {
            for i in (144..368).step_by(2) {
                let a = point(i, j);
                let b = point(i + 2, j);
                let c = point(i, j + 2);
                let d = point(i + 2, j + 2);
                let q = ground.vertex([i, j]);
                let [stone, soil, grass, gravel] = q.material.map(|w| w as f32 / 255.);
                let mut rgb = std::array::from_fn(|k| {
                    stone * [0.24, 0.22, 0.21][k]
                        + soil * [0.25, 0.145, 0.072][k]
                        + grass * [0.095, 0.113, 0.043][k]
                        + gravel * 0.21
                });
                if q.river_depth > 0. {
                    rgb = [0.023, 0.046, 0.04];
                }
                self.push([a, c, b], rgb);
                self.push([b, c, d], rgb);
            }
        }
        self.soil = 0..self.len();
        self.receivers = self.triangles.len();
    }
}

pub(super) struct Page {
    pub slot: usize,
    pub kind: usize,
    pub mesh: MeshData,
}
pub(super) struct Geometry {
    pub pages: Vec<Page>,
    pub cover: Cover,
    pub ponds: [Option<usize>; POOLS],
    pub rays: Option<Rays>,
}

// Visit a small patch before advancing along a long row so adjacent rows
// reuse transformed vertices. The triangle faces and winding are unchanged.
fn tile_indices(output: &mut Vec<u32>, triangles: &[[u32; 3]], cells: usize, offset: u32) {
    const BLOCK: usize = 8;
    output.reserve(triangles.len() * 3);
    for strip in triangles.chunks(2 * cells * BLOCK) {
        for start in (0..2 * cells).step_by(2 * BLOCK) {
            let end = (start + 2 * BLOCK).min(2 * cells);
            for row in strip.chunks_exact(2 * cells) {
                output.extend(row[start..end].iter().flatten().map(|i| i + offset));
            }
        }
    }
}

impl Geometry {
    pub fn build(
        cook: &TerrainCook,
        models: Option<&Models>,
        previous: Option<(&TerrainChangeSet, &Cover)>,
        gi: bool,
    ) -> Result<Self> {
        let surface = cook.surface();
        if surface.grid().spec() != lab::ravine().recipe.grid.spec() {
            return Err("expected the terrain lab grid".into());
        }
        let mut pages = Vec::with_capacity(OBJECTS);
        for (slot, ids) in TILES.iter().enumerate() {
            if previous.is_some_and(|(c, _)| {
                !ids.iter()
                    .any(|id| c.shading.contains(id) || c.samples.contains(id))
            }) {
                continue;
            }
            let mut patch = Buffer::default();
            let mut detail_uv = Vec::new();
            for &id in *ids {
                let mesh = surface.mesh(id)?;
                let offset = patch.vertices.len() as u32;
                let [i, j] = surface.grid().tile_origin(id);
                let stride = surface.grid().cells() + 1;
                for (k, &p) in mesh.vertices().iter().enumerate() {
                    let n = surface.normal([i + k % stride, j + k / stride]);
                    patch.add(p, n, uv(p))?;
                    detail_uv.push(grain_chart(p));
                }
                tile_indices(&mut patch.indices, mesh.triangles(), stride - 1, offset);
            }
            let mesh = MeshData::pbr_uv1(&patch.vertices, &detail_uv, &patch.indices)?;
            pages.push(Page {
                slot,
                kind: SOIL,
                mesh,
            });
        }
        let cover = if let Some(models) = models {
            let cover = Cover::scatter(surface);
            cover.raster(models, previous.map(|(_, c)| c), &mut pages)?;
            cover
        } else {
            Cover::default()
        };
        let rays = gi.then(|| cover.rays(surface));
        if previous.is_none_or(|(c, _)| !c.drainage.is_empty()) {
            pages.push(Page {
                slot: TILES.len(),
                kind: RIVER,
                mesh: river(surface)?.finish()?,
            });
        }
        let ponds = lab::reflecting_pools(cook);
        if previous.is_none_or(|(c, _)| !c.drainage.is_empty()) {
            for (k, cell) in ponds.into_iter().enumerate() {
                pages.push(Page {
                    slot: TILES.len() + 4 + k,
                    kind: POOL,
                    mesh: pond(cook, cell)?,
                });
            }
        }
        pages.sort_unstable_by_key(|p| p.slot);
        Ok(Self {
            pages,
            rays,
            cover,
            ponds,
        })
    }
}
fn uv(p: Vec3) -> [f32; 2] {
    [0.5 + p.x() / 256., 0.5 - p.z() / 256.]
}

// Metres. Offset the repeating chart gradually along both axes. All five
// scan maps follow this chart, leaving the hydrology and cover UVs intact.
fn grain_chart(p: Vec3) -> [f32; 2] {
    let [x, y, z] = p.to_array();
    [
        x + 0.19 * (z * 0.86 + x * 0.51).sin() + 0.053 * (x * 2.13 - z * 1.57).cos(),
        -z - 0.25 * y + 0.16 * (x * 0.91 - z * 0.58).cos() + 0.061 * (z * 2.04 + x * 1.36).sin(),
    ]
}

// A level sheet clips against the exact terrain triangles. A connected
// flood at the spill height bounds the mesh. Its outer edge slopes under
// the terrain where the finer grid has a lower saddle than the water grid.
fn pond(cook: &TerrainCook, cell: Option<usize>) -> Result<MeshData> {
    let mut out = Buffer::default();
    let Some(seed) = cell else {
        return out.finish();
    };
    let map = cook.hydrology().ok_or("missing pool lattice")?;
    let surface = cook.surface();
    let grid = surface.grid();
    let [w, h] = grid.dimensions();
    let mut wet = vec![false; w * h];
    let c = map.cells()[seed];
    let point = grid.lattice(map.center(seed)).map(|x| x as usize);
    let mut stack = vec![point];
    let mut bounds = [point, point];
    while let Some([i, j]) = stack.pop() {
        if i >= w || j >= h || wet[j * w + i] {
            continue;
        }
        let p = [i, j];
        let q = surface.vertex(p);
        if q.elevation > c.spill_m || q.river_depth > 0. {
            continue;
        }
        let k = map.index(grid.world(p)).ok_or("outside water lattice")?;
        let [x, z] = map.center(k);
        let d = map.cell_width();
        let on_shore = [(0., 0.), (d, 0.), (-d, 0.), (0., d), (0., -d)]
            .into_iter()
            .any(|(dx, dz)| {
                map.index([x + dx, z + dz])
                    .is_some_and(|id| map.cells()[id].basin == c.basin)
            });
        if !on_shore {
            continue;
        }
        wet[j * w + i] = true;
        for (axis, v) in p.into_iter().enumerate() {
            bounds[0][axis] = bounds[0][axis].min(v);
            bounds[1][axis] = bounds[1][axis].max(v);
        }
        let (a, b) = (i.wrapping_sub(1), j.wrapping_sub(1));
        stack.extend([
            [a, j],
            [i, b],
            [i + 1, j],
            [i, j + 1],
            [a, j + 1],
            [i + 1, b],
        ]);
    }
    let [[a, b], [u, v]] = bounds;
    for j in b.saturating_sub(1)..=(h - 2).min(v) {
        for i in a.saturating_sub(1)..=(w - 2).min(u) {
            for face in [
                [[i, j], [i, j + 1], [i + 1, j]],
                [[i + 1, j], [i, j + 1], [i + 1, j + 1]],
            ] {
                if !face.iter().any(|&[x, z]| wet[z * w + x]) {
                    continue;
                }
                for p in face {
                    let [x, z] = grid.world(p);
                    let y = if wet[p[1] * w + p[0]] {
                        0.
                    } else {
                        (surface.vertex(p).elevation - c.spill_m - 0.01).min(0.)
                    };
                    out.indices.push(out.vertices.len() as u32);
                    out.add(Vec3::new(x, y, z), Vec3::Y, [x / 16., -z / 16.])?;
                }
            }
        }
    }
    out.finish()
}

fn river(surface: &TerrainSnapshot) -> Result<Buffer> {
    let mut out = Buffer::default();
    let g = surface.grid();
    let [w, h] = g.dimensions();
    for j in 1..h {
        for i in 1..w {
            let at = [[i - 1, j - 1], [i, j - 1], [i - 1, j], [i, j]];
            let cell = at.map(|p| surface.vertex(p));
            if cell.iter().all(|q| q.river_depth <= 0.001) {
                continue;
            }
            let mut points = [Vec3::ZERO; 4];
            for k in 0..4 {
                let [x, z] = g.world(at[k]);
                let q = cell[k];
                let y = if q.river_depth > 0. {
                    q.elevation + q.river_depth
                } else {
                    // Extend the sheet slightly under the bank so the actual
                    // shoreline is the intersection with the terrain.
                    let [x, z] = at[k];
                    let mut sum = 0.;
                    let mut count = 0.;
                    for j in z.saturating_sub(1)..=(z + 1).min(h - 1) {
                        for i in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                            let a = surface.vertex([i, j]);
                            if a.river_depth > 0. {
                                sum += a.elevation + a.river_depth;
                                count += 1.;
                            }
                        }
                    }
                    (sum / count).min(q.elevation - 0.003)
                };
                points[k] = Vec3::new(x, y, z);
            }
            for face in [[0, 2, 1], [1, 2, 3]] {
                if face.iter().any(|&k| cell[k].river_depth > 0.001) {
                    out.triangle(face.map(|k| points[k]), Vec3::Y)?;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko::terrain::HeightGrid;

    #[test]
    fn patch_order_keeps_every_collision_face_and_its_winding() {
        for cells in [1, 7, 8, 17, 128] {
            let grid = HeightGrid::sample(Vec3::ZERO, cells, 0.5, |x, z| x - z).unwrap();
            let mut indices = vec![100, 101, 102];
            tile_indices(&mut indices, grid.triangles(), cells.into(), 103);
            let mut expected = grid.triangles().to_vec();
            let (faces, rest) = indices[3..].as_chunks::<3>();
            assert!(rest.is_empty());
            let mut actual: Vec<_> = faces.iter().map(|f| f.map(|v| v - 103)).collect();
            actual.sort_unstable();
            expected.sort_unstable();
            assert_eq!(actual, expected);
        }
    }
}
