//! Authoritative grid vertices and the corresponding mesh pages for the lab.
//! Only the ray scene uses coarse distant occluders and small shrub proxies.
use super::*;
use sashiko::terrain::{TerrainChangeSet, TileId};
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
use lab::POOLS;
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
    fn ensure_triangle(&mut self) -> Result<()> {
        // Keep object IDs and instance capacity stable on documents where a
        // river or a species has been removed entirely.
        if self.indices.is_empty() {
            self.triangle(
                [Vec3::ZERO, Vec3::X, Vec3::Z].map(|v| v - Vec3::Y * 120.),
                Vec3::Y,
            )?;
        }
        Ok(())
    }
    fn finish(mut self) -> Result<MeshData> {
        self.ensure_triangle()?;
        Ok(MeshData::pbr(&self.vertices, &self.indices)?)
    }
    fn caster(mut self) -> Result<MeshData> {
        self.ensure_triangle()?;
        Ok(MeshData::pbr_with_shadow_meshlets(
            &self.vertices,
            &self.indices,
            sashiko_renderer::mesh::ShadowPartition::Spatial,
        )?)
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
    fn terrain(&mut self, ground: &Ground) {
        let g = ground.detail.base().grid();
        // Cover the stream, bank, valley walls and visible sheltering rocks.
        let point = |i, j| {
            let [x, z] = g.world([i, j]);
            Vec3::new(x, ground.detail.height([x, z]).unwrap(), z)
        };
        for j in (144..352).step_by(2) {
            for i in (144..368).step_by(2) {
                let a = point(i, j);
                let b = point(i + 2, j);
                let c = point(i, j + 2);
                let d = point(i + 2, j + 2);
                let q = ground.detail.base().vertex([i, j]);
                let [stone, soil, grass, gravel] = q.material.map(|w| w as f32 / 255.);
                let mut rgb = std::array::from_fn(|k| {
                    stone * [0.14, 0.06, 0.026][k]
                        + soil * [0.127, 0.084, 0.054][k]
                        + grass * [0.047, 0.050, 0.020][k]
                        + gravel * [0.111, 0.080, 0.048][k]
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
    pub rays: Option<Rays>,
}

impl Geometry {
    pub fn build(
        ground: &Ground,
        models: Option<&Models>,
        previous: Option<(&TerrainChangeSet, &Cover)>,
        gi: bool,
    ) -> Result<Self> {
        let surface = ground.detail.base();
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
            let (patch, detail_uv) = patch(&ground.detail, ids)?;
            let mesh = MeshData::pbr_uv1_with_shadow_meshlets(
                &patch.vertices,
                &detail_uv,
                &patch.indices,
                sashiko_renderer::mesh::ShadowPartition::Spatial,
            )?;
            pages.push(Page {
                slot,
                kind: SOIL,
                mesh,
            });
        }
        let cover = if let Some(models) = models {
            let cover = Cover::scatter(ground);
            cover.raster(models, previous.map(|(_, c)| c), &mut pages)?;
            cover
        } else {
            Cover::default()
        };
        let rays = gi.then(|| cover.rays(ground));
        if previous.is_none_or(|(c, _)| !c.drainage.is_empty() || !c.collision.is_empty()) {
            let mut river = Buffer::default();
            for face in ground.river.triangles() {
                river.triangle(face, Vec3::Y)?;
            }
            pages.push(Page {
                slot: TILES.len(),
                kind: RIVER,
                mesh: river.finish()?,
            });
            for (k, sheet) in ground.sheets.iter().enumerate() {
                let (out, chart) = pool_patch(&ground.detail, sheet)?;
                pages.push(Page {
                    slot: TILES.len() + 4 + k,
                    kind: POOL,
                    mesh: MeshData::pbr_uv1(&out.vertices, &chart, &out.indices)?,
                });
            }
        }
        pages.sort_unstable_by_key(|p| p.slot);
        Ok(Self { pages, rays, cover })
    }
}

// A shallow pool inherits the tint and grain of its bed. Keep the wave
// normals on their own 16 m repeat. The translated water height must not
// move the buried gravel or change its alignment at the shoreline.
fn pool_patch(
    detail: &TerrainDetail,
    sheet: &sashiko::terrain::WaterSheet,
) -> Result<(Buffer, Vec<[f32; 2]>)> {
    let mut out = Buffer::default();
    let mut chart = Vec::with_capacity(3 * sheet.triangles().len());
    for face in sheet.triangles() {
        for p in face {
            let y = detail.height([p.x(), p.z()]).ok_or("missing pool bed")?;
            chart.push(grain_chart(Vec3::new(p.x(), y, p.z())));
            out.indices.push(out.vertices.len() as u32);
            out.add(p, Vec3::Y, uv(p))?;
        }
    }
    out.ensure_triangle()?;
    chart.resize(out.vertices.len(), [0.; 2]);
    Ok((out, chart))
}

fn patch(
    detail: &sashiko::terrain::TerrainDetail,
    ids: &[TileId],
) -> Result<(Buffer, Vec<[f32; 2]>)> {
    let mut patch = Buffer::default();
    let mut detail_uv = Vec::new();
    for &id in ids {
        let mesh = detail.tile(id).ok_or("missing detailed tile")?;
        let offset = patch.vertices.len() as u32;
        for (&p, &n) in mesh.vertices().iter().zip(mesh.normals()) {
            patch.add(p, n, uv(p))?;
            detail_uv.push(grain_chart(p));
        }
        patch
            .indices
            .extend(mesh.triangles().iter().flatten().map(|i| *i + offset));
    }
    Ok((patch, detail_uv))
}

fn uv(p: Vec3) -> [f32; 2] {
    [0.5 + p.x() / 256., 0.5 - p.z() / 256.]
}

// One repeat per 80 cm, with a gradual warp along both axes. Supply the
// final chart once per vertex for all five grain maps. UV0 stays metric
// over the entire 256 m terrain for weather, cover and macro colour.
fn grain_chart(p: Vec3) -> [f32; 2] {
    let [x, y, z] = p.to_array();
    [
        x + 0.78 * y * (x / 17.).clamp(-1., 1.)
            + 0.19 * (z * 0.86 + x * 0.51).sin()
            + 0.053 * (x * 2.13 - z * 1.57).cos(),
        -z - 0.25 * y + 0.16 * (x * 0.91 - z * 0.58).cos() + 0.061 * (z * 2.04 + x * 1.36).sin(),
    ]
    .map(|v| v * 1.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_raster_page_uses_the_collision_faces_and_chart_exactly_once() -> Result<()> {
        let cook = TerrainCook::new(lab::ravine())?;
        let detail = cook.detail(lab::FACE_BUDGET)?;
        let mut ids = std::collections::BTreeSet::new();
        for group in TILES {
            let (data, chart) = patch(&detail, group)?;
            let (faces, rest) = data.indices.as_chunks::<3>();
            assert!(rest.is_empty());
            let mut faces = faces.iter();
            assert_eq!(data.vertices.len(), chart.len());
            for &id in group {
                assert!(ids.insert(id));
                let source = detail.tile(id).unwrap();
                for face in source.triangles() {
                    for (&index, &local) in faces.next().unwrap().iter().zip(face) {
                        let p = source.vertices()[local as usize];
                        assert_eq!(data.vertices[index as usize].position(), p.to_array());
                        assert_eq!(chart[index as usize], grain_chart(p));
                    }
                }
            }
            assert!(faces.next().is_none());
        }
        assert_eq!(ids.len(), detail.base().grid().tile_count());
        let map = cook.hydrology().unwrap();
        for seed in lab::reflecting_pools(&cook) {
            let sheet = detail.basin(map, seed.unwrap())?;
            let (data, chart) = pool_patch(&detail, &sheet)?;
            assert_eq!(chart.len(), sheet.triangles().len() * 3);
            for (i, p) in sheet.triangles().flatten().enumerate() {
                let y = detail.height([p.x(), p.z()]).unwrap();
                assert_eq!(data.vertices[i].position(), p.to_array());
                assert_eq!(chart[i], grain_chart(Vec3::new(p.x(), y, p.z())));
            }
        }
        let empty = pool_patch(&detail, &Default::default())?;
        assert_eq!(empty.0.vertices.len(), empty.1.len());
        Ok(())
    }
}
