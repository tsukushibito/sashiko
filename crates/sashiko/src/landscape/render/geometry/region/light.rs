//! The raster lattice is camera-morphed. Ray queries instead use a stable
//! world-space 2 m lattice and closed proxies of the major masses. Two
//! independent record ranges preserve the ground wet mask and rock film.
use super::*;
use crate::terrain::{RockField, RockInstance, RockKind, TerrainSnapshot};
use sashiko_renderer_pbr::acceleration::{
    AccelerationStructureConfig, AccelerationStructureManager as Manager, BuildBudget,
    Geometry as Shape, GeometryClass, Placement, PoolConfig,
};
const GRID: usize = 32;
const MASSES: usize = 96;
const GROUND: usize = 2 * GRID * GRID;
const ROCKS: usize = 24 * MASSES;
const TOTAL: usize = GROUND + ROCKS;
const RECORD: usize = 32;
const SCENES: usize = 5;

pub(super) struct Library(Vec<mesh::Shell>);
impl Library {
    pub(super) fn new(field: Option<&RockField>) -> Self {
        Self(
            field
                .into_iter()
                .flat_map(|f| &f.library.prototypes)
                .map(|p| mesh::Shell::new(&p.indirect))
                .collect(),
        )
    }
}

struct Surface {
    vertices: Vec<Vec3>,
    indices: Vec<u32>,
    data: Vec<u8>,
}
impl Surface {
    fn new(vertices: usize, faces: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(vertices),
            indices: Vec::with_capacity(3 * faces),
            data: Vec::with_capacity(faces * RECORD),
        }
    }
    fn face(&mut self, ix: [u32; 3], color: [f32; 3]) {
        self.indices.extend(ix);
        let [a, b, c] = ix.map(|i| self.vertices[i as usize]);
        let n = (b - a).cross(c - a).normalize_or_zero();
        self.data.extend(
            [n.x(), n.y(), n.z(), 0., color[0], color[1], color[2], 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
    }
    fn mesh(&self) -> Result<MeshData> {
        let mut data = Buffer::default();
        data.vertices.reserve(self.vertices.len());
        for &v in &self.vertices {
            data.add(v, Vec3::Y, [0.; 2])?;
        }
        Ok(MeshData::surface(&data.vertices, &self.indices)?)
    }
}

/// Sized at cook/decode time. The record arrays cannot change size when
/// the next sector has fewer cliffs. Degenerate padding never produces hits.
pub(super) struct Payload {
    pub meshes: [MeshData; 2],
    records: [Vec<u8>; 2],
}

pub(super) fn geometry(
    bed: &TerrainSnapshot,
    rocks: &[RockInstance],
    lib: &Library,
) -> Result<Payload> {
    let g = bed.grid();
    let stride = g.cells() / GRID;
    let mut terrain = Surface::new((GRID + 1).pow(2), GROUND);
    for j in 0..=GRID {
        for i in 0..=GRID {
            let at = [i * stride, j * stride];
            let [x, z] = g.world(at);
            terrain
                .vertices
                .push(Vec3::new(x, bed.vertex(at).elevation, z));
        }
    }
    for j in 0..GRID {
        for i in 0..GRID {
            let a = (j * (GRID + 1) + i) as u32;
            let c = a + GRID as u32 + 1;
            let q = bed.vertex([i * stride, j * stride]);
            let [stone, soil, grass, gravel] = q.material.map(|w| f32::from(w) / 255.);
            let rgb = std::array::from_fn(|k| {
                stone * [0.28, 0.265, 0.24][k]
                    + soil * [0.127, 0.084, 0.054][k]
                    + grass * [0.047, 0.05, 0.02][k]
                    + gravel * [0.111, 0.08, 0.048][k]
            });
            terrain.face([a, c, a + 1], rgb);
            terrain.face([a + 1, c, c + 1], rgb);
        }
    }
    let mut sorted: Vec<_> = rocks.iter().filter(|p| p.kind != RockKind::Scree).collect();
    let area = |r: &RockInstance| {
        let [a, b, c] = r.pose.size.to_array();
        a * b + b * c + c * a
    };
    sorted.sort_unstable_by(|a, b| area(b).total_cmp(&area(a)).then(a.id.cmp(&b.id)));
    let mut stone = Surface::new(14 * MASSES, ROCKS);
    for r in sorted.into_iter().take(MASSES) {
        let m = &lib.0[r.prototype as usize];
        let base = stone.vertices.len() as u32;
        stone
            .vertices
            .extend(m.vertices.map(|(p, _)| r.pose.point(p)));
        let tone = 1. - 0.29 * r.weathering;
        let rgb = [0.28, 0.27, 0.25].map(|c| c * tone);
        for f in m.indices.as_chunks::<3>().0 {
            stone.face(f.map(|i| base + i), rgb);
        }
    }
    stone.vertices.resize(14 * MASSES, terrain.vertices[0]);
    stone.indices.resize(3 * ROCKS, 0);
    stone.data.resize(RECORD * ROCKS, 0);
    Ok(Payload {
        meshes: [terrain.mesh()?, stone.mesh()?],
        records: [terrain.data, stone.data],
    })
}

pub(super) struct Pair {
    pub(super) handles: [MeshHandle; 2],
    data: [Vec<u8>; 2],
}
impl Pair {
    pub(super) fn create(payload: Payload, meshes: &mut Meshes) -> Result<Self> {
        let [bed, rock] = payload.meshes;
        Ok(Self {
            handles: [meshes.create(bed)?, meshes.create(rock)?],
            data: payload.records,
        })
    }
    pub(super) fn stage(&mut self, payload: Payload, meshes: &mut Meshes) -> Result<()> {
        for (h, data) in self.handles.into_iter().zip(payload.meshes) {
            meshes.update(h, data)?;
        }
        self.data = payload.records;
        Ok(())
    }
    fn offsets(slot: usize, len: usize) -> [u32; 2] {
        [(slot * GROUND) as u32, (len * GROUND + slot * ROCKS) as u32]
    }
}

impl Region {
    /// The startup uploads have already populated the meshes. Construct
    /// the first TLAS over a bounded number of builds per submission.
    pub(in crate::landscape::render) fn build_scene(
        &mut self,
        renderer: &mut WindowRenderer,
        meshes: &Meshes,
        eye: Vec3,
    ) -> Result<()> {
        let n = self.slots.len();
        let handles = self.slots[0]
            .light
            .as_ref()
            .ok_or("missing terrain ray pair")?
            .handles;
        let class = |h| -> Result<_> {
            Ok(GeometryClass {
                layout: meshes.ray_layout(h, false)?,
                // A retired draw slot may keep a complete old scene
                // until the next use of its graph, even across many
                // replacements on another slot. Reserve disjoint children
                // for preparation, both frame slots and the active TLAS,
                // plus one new BLAS of this class in the staged scene.
                slots: (SCENES - 1) * n + 1,
            })
        };
        let classes = [class(handles[0])?, class(handles[1])?];
        let config = AccelerationStructureConfig {
            meshes: n * 2,
            pool: PoolConfig {
                geometries: &classes,
                compact: &[],
                instances: (n * 2) as u32,
                scenes: SCENES,
                hit_records: ((n * TOTAL) as u32).try_into()?,
                max_bytes: 256 << 20,
            },
            budget: BuildBudget {
                blas_builds: 2,
                triangles: (2 * ROCKS) as u64,
                copies: 0,
            },
        };
        let mut manager = Manager::prepare(renderer.runtime_info(), config)?
            .ok_or("terrain needs hardware ray queries")?;
        for (i, slot) in self.slots.iter().enumerate() {
            let meshes_for_slot = slot.light.as_ref().unwrap().handles;
            for (mesh, offset) in meshes_for_slot.into_iter().zip(Pair::offsets(i, n)) {
                let h = manager.scene.register(
                    meshes,
                    Shape {
                        mesh,
                        lod: 0,
                        pose: None,
                    },
                )?;
                manager.scene.add(Placement::new(h, offset))?;
            }
        }
        for _ in 0..n {
            let mut queue = renderer.transfer_queue()?;
            let mut g = queue.begin()?;
            let ready = manager
                .record(&mut g, meshes.streams(), eye.to_array())?
                .is_some();
            let receipt = queue.submit(&g.compile()?)?;
            manager.accept(&receipt)?;
            let mut done = queue
                .wait(receipt.id(), WAIT)?
                .ok_or("terrain initial acceleration timeout")?;
            manager.retire(&mut done)?;
            if ready {
                self.stats.ray_bytes = manager.stats().reserved_bytes;
                self.stats.ray_triangles = n * TOTAL;
                self.manager = Some(manager);
                return Ok(());
            }
        }
        Err("incomplete terrain acceleration scene".into())
    }

    pub(in crate::landscape::render) fn probes(
        &self,
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        tracking: DdgiTracking,
        geo: &Rays,
    ) -> Result<(WindowProbes, Vec<usize>)> {
        let n = self.slots.len();
        let mut records = Vec::with_capacity(RECORD * TOTAL * n);
        for k in 0..2 {
            for s in &self.slots {
                records.extend_from_slice(&s.light.as_ref().unwrap().data[k]);
            }
        }
        let [a, b] = geo.bounds;
        let end = (n * GROUND) as u32;
        let rocks = end..(n * TOTAL) as u32;
        let wet = WetLayout {
            extent: geo.water,
            center_xz: std::array::from_fn(|k| 0.5 * (a[k] + b[k])),
            size_xz: std::array::from_fn(|k| b[k] - a[k]),
            ground: 0..end,
            saturated_to_dry: 0.48,
            water_to_saturated: crate::rain::WATER_REFLECTANCE,
            groups: std::slice::from_ref(&rocks),
        };
        let view = self
            .manager
            .as_ref()
            .and_then(Manager::current)
            .ok_or("missing terrain TLAS")?;
        let probes = WindowProbes::prepare_streamed(
            renderer,
            assets,
            tracking,
            view,
            &geo.triangles[..geo.receivers],
            &records,
            Some(wet),
        )?;
        Ok((probes, vec![ROCK]))
    }

    pub(super) fn relight(
        &mut self,
        renderer: &mut WindowRenderer,
        meshes: &Meshes,
        probes: &mut WindowProbes,
        eye: Vec3,
        i: usize,
    ) -> Result<FrameId> {
        let pair = self.slots[i].light.as_ref().unwrap();
        let [a, b] = Pair::offsets(i, self.slots.len());
        let records = [(a, pair.data[0].as_slice()), (b, pair.data[1].as_slice())];
        let id = probes.submit_replacement(
            renderer,
            self.manager.as_mut().unwrap(),
            meshes,
            eye.to_array(),
            &records,
        )?;
        self.stats.ray_updates += 1;
        self.stats.ray_uploads += (TOTAL * RECORD) as u64;
        Ok(id)
    }
}
