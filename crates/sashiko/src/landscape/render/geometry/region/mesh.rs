//! Regular near topology and the permanent horizon. Split *all* outside
//! edges of the coarse grid on the half-metre lattice. At a missing page
//! every edge vertex then has the exact same parent on both sides.
use super::*;
use crate::terrain::{
    RockField, RockInstance, TerrainSnapshot,
    atlas::{DETAIL_CELLS, DOWNSAMPLE, OVERVIEW_CELLS},
};
const N: usize = DETAIL_CELLS as usize;
const C: usize = OVERVIEW_CELLS as usize;
pub(super) const INDICES: u32 = (6 * N * N) as u32;

// Invert the sector transform on the world frame. Local normalization
// would bias the interpolation between steep rock and flat sediment.
pub(super) fn local_frame(n: Vec3) -> (Vec3, Vec3) {
    let t = Buffer::tangent(n);
    (
        Vec3::new(n.x() * METRES, n.y(), n.z() * METRES),
        Vec3::new(t.x() / METRES, t.y(), t.z() / METRES),
    )
}

pub(super) fn patch(
    atlas: &TerrainAtlas,
    id: TileId,
    page: Option<&Sector>,
) -> Result<(MeshData, TerrainSnapshot, u32)> {
    let layout = atlas.index().layout();
    let g = layout.window(id, [1, 1])?;
    let tile = if let Some(p) = page {
        p.tile().clone()
    } else {
        // Reserve the same buffer classes even if an initial read failed.
        let far = atlas.overview();
        let mut samples = Vec::with_capacity((N + 1).pow(2));
        for j in 0..=N {
            for i in 0..=N {
                let p = g.world([i, j]);
                samples.push(crate::terrain::TerrainSample::soil(
                    far.height(p).ok_or("missing fallback elevation")?,
                ));
            }
        }
        std::sync::Arc::new(crate::terrain::TerrainTile::new(g, samples)?)
    };
    let bed = TerrainSnapshot::from_tiles(g, 1, vec![tile])?;
    let mut b = Buffer {
        vertices: Vec::with_capacity((N + 1).pow(2)),
        indices: Vec::with_capacity(6 * N * N),
    };
    let mut chart = Vec::with_capacity(b.vertices.capacity());
    let sites = page
        .filter(|_| atlas.index().rocks().is_some_and(|r| r.mineral_surface))
        .and_then(Sector::sites);
    let mut exposed = Vec::new();
    for j in 0..=N {
        for i in 0..=N {
            let [x, z] = g.world([i, j]);
            let parent = atlas.overview().height([x, z]).ok_or("partial atlas")?;
            let y = bed.vertex([i, j]).elevation;
            let n = if i == 0 || j == 0 || i == N || j == N {
                atlas.overview().query([x, z]).ok_or("atlas edge")?.normal
            } else {
                bed.normal([i, j])
            };
            let local = Vec3::new(i as f32 / N as f32, y, j as f32 / N as f32);
            let (normal, t) = local_frame(n);
            let a = b.vertices.len() as u32;
            let controls = sites.map_or([0.; 2], |s| mineral::controls(s[a as usize]));
            b.vertices.push(PbrVertex::new(
                local.to_array(),
                normal.to_array(),
                [t.x(), t.y(), t.z(), 1.],
                PbrVertex::patch_uv(parent, id, layout.side(), controls)?,
            )?);
            chart.push(grain_chart([x, z]));
            if i < N && j < N {
                let c = a + N as u32 + 1;
                for face in [[a, c, a + 1], [a + 1, c, c + 1]] {
                    if sites.is_some_and(|s| mineral::exposed(face.map(|i| s[i as usize]))) {
                        exposed.extend(face);
                    } else {
                        b.indices.extend(face);
                    }
                }
            }
        }
    }
    let soil = b.indices.len() as u32;
    b.indices.extend(exposed);
    Ok((
        MeshData::terrain_patch(&b.vertices, &chart, &b.indices)?,
        bed,
        soil,
    ))
}

struct Bed<'a> {
    base: &'a TerrainSnapshot,
    geometry: Buffer,
    chart: Vec<[f32; 2]>,
}
impl Bed<'_> {
    fn vertex(&mut self, [x, z]: [f32; 2]) -> Result<u32> {
        let q = self.base.query([x, z]).ok_or("outside coarse atlas")?;
        let p = Vec3::new(x, q.elevation, z);
        self.chart.push(grain_chart([x, z]));
        let i = self.geometry.vertices.len() as u32;
        self.geometry.add(p, q.normal, uv(self.base.grid(), p))?;
        Ok(i)
    }

    fn sector(&mut self, id: TileId) -> Result<()> {
        let [x0, z0] = self.base.grid().world(id.map(|v| usize::from(v) * C));
        let world = |[x, z]: [usize; 2]| [x0 + x as f32 * 8., z0 + z as f32 * 8.];
        let offset = self.geometry.vertices.len() as u32;
        for j in 0..=C {
            for i in 0..=C {
                self.vertex(world([i, j]))?;
            }
        }
        let index = |[i, j]: [usize; 2]| offset + (j * (C + 1) + i) as u32;
        for j in 0..C {
            for i in 0..C {
                let a = [i, j];
                let b = [i + 1, j];
                let c = [i, j + 1];
                let d = [i + 1, j + 1];
                for face in [[a, c, b], [b, c, d]] {
                    let edges = [0, 1, 2].map(|k| {
                        let a = face[k];
                        let b = face[(k + 1) % 3];
                        let boundary = (0..2).any(|i| a[i] == b[i] && (a[i] == 0 || a[i] == C));
                        (a, b, boundary)
                    });
                    if edges.iter().all(|e| !e.2) {
                        self.geometry.indices.extend(face.map(index));
                        continue;
                    }
                    // Fan around an interior point so even the two exterior
                    // edges of a corner cell need no special triangulation.
                    let mid = self.vertex(std::array::from_fn(|axis| {
                        let [a, b, c] = face.map(|p| world(p)[axis]);
                        a + ((b - a) + (c - a)) / 3.
                    }))?;
                    for (a, b, boundary) in edges {
                        let mut previous = index(a);
                        if boundary {
                            let start = world(a);
                            let end = world(b);
                            for k in 1..DOWNSAMPLE {
                                let f = k as f32 / DOWNSAMPLE as f32;
                                let node = self.vertex(std::array::from_fn(|d| {
                                    start[d] + (end[d] - start[d]) * f
                                }))?;
                                self.geometry.indices.extend([mid, previous, node]);
                                previous = node;
                            }
                        }
                        self.geometry.indices.extend([mid, previous, index(b)]);
                    }
                }
            }
        }
        Ok(())
    }
}

// Project the corners and face centres of a cube to support points of the
// actual indirect hull. 14 shared vertices and 24 triangles per distant mass.
pub(in crate::landscape::render::geometry) struct Shell {
    pub(in crate::landscape::render::geometry) vertices: [(Vec3, Vec3); 14],
    pub(in crate::landscape::render::geometry) indices: [u32; 72],
}
impl Shell {
    pub(in crate::landscape::render::geometry) fn new(m: &crate::terrain::RockMesh) -> Self {
        let normals = m.normals();
        let vertices = std::array::from_fn(|i| {
            let v = if i < 8 {
                Vec3::from([1, 2, 4].map(|k| if i & k == 0 { -1. } else { 1. }))
            } else {
                [-Vec3::X, Vec3::X, -Vec3::Y, Vec3::Y, -Vec3::Z, Vec3::Z][i - 8]
            };
            // Prefer the outer surface close to this direction. A pure
            // extremum on flat faces tends to collapse adjacent corners.
            let dir = v.normalize_or_zero();
            let fit = |p: Vec3| p.dot(dir) - 0.9 * (p - dir * p.dot(dir)).length();
            let k = (0..m.positions.len())
                .max_by(|&a, &b| fit(m.positions[a]).total_cmp(&fit(m.positions[b])))
                .unwrap();
            (m.positions[k], normals[k])
        });
        let mut indices = [0; 72];
        for (k, face) in [
            [0, 4, 6, 2],
            [1, 3, 7, 5],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 2, 3, 1],
            [4, 5, 7, 6],
        ]
        .into_iter()
        .enumerate()
        {
            for j in 0..4 {
                let at = 12 * k + 3 * j;
                indices[at..at + 3].copy_from_slice(&[8 + k as u32, face[j], face[(j + 1) % 4]]);
            }
        }
        Self { vertices, indices }
    }
    fn append(
        &self,
        r: &RockInstance,
        base: &TerrainSnapshot,
        b: &mut Buffer,
        mineral: bool,
    ) -> Result<()> {
        let offset = b.vertices.len() as u32;
        let world = self.vertices.map(|(p, _)| r.pose.point(p));
        let shift = Vec3::Y * seat(world, base, r.pose.size.y()).min(0.);
        let cell = mineral::site(r);
        for (&(p, n), v) in self.vertices.iter().zip(world) {
            let uv = if mineral {
                mineral::shell_controls(cell, p)
            } else {
                [p.x(), -p.z()]
            };
            b.add(v + shift, r.pose.normal(n), uv)?;
        }
        b.indices.extend(self.indices.map(|i| i + offset));
        Ok(())
    }
}

pub(super) struct Strip {
    pub(super) bed: RenderObject,
    pub(super) rocks: Option<RenderObject>,
    // Prefixes in index units. Any consecutive run of visible sectors
    // with the same coverage can be emitted as one indexed draw.
    pub(super) offsets: Vec<[u32; 2]>,
    pub(super) bounds: Vec<(Vec3, f32)>,
}

pub(super) fn horizon(
    atlas: &TerrainAtlas,
    field: Option<&RockField>,
    meshes: &mut Meshes,
    material: [MaterialHandle; 2],
) -> Result<Vec<Strip>> {
    let side = atlas.index().layout().side();
    let base = atlas.overview();
    let mineral = field.is_some_and(|f| f.mineral_surface);
    let hulls = field
        .into_iter()
        .flat_map(|f| &f.library.prototypes)
        .map(|p| Shell::new(&p.indirect))
        .collect::<Vec<_>>();
    let mut rows = Vec::with_capacity(side as usize);
    for z in 0..side {
        let mut bed = Bed {
            base,
            geometry: Buffer::default(),
            chart: Vec::new(),
        };
        let mut masses = Buffer::default();
        let mut offsets = vec![[0; 2]];
        let mut bounds = Vec::with_capacity(side as usize);
        for (x, group) in atlas.distant_row(z)?.into_iter().enumerate() {
            let v0 = bed.geometry.vertices.len();
            let r0 = masses.vertices.len();
            bed.sector([x as u16, z])?;
            for r in &group {
                if field.is_some_and(|f| !f.instances.is_empty()) && outcrops::landmark(r) {
                    continue;
                }
                hulls[r.prototype as usize].append(r, base, &mut masses, mineral)?;
            }
            offsets.push([
                bed.geometry.indices.len() as u32,
                masses.indices.len() as u32,
            ]);
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for v in bed.geometry.vertices[v0..]
                .iter()
                .chain(&masses.vertices[r0..])
            {
                for (i, y) in v.position().into_iter().enumerate() {
                    min[i] = min[i].min(y);
                    max[i] = max[i].max(y);
                }
            }
            let a = Vec3::from(min);
            let b = Vec3::from(max);
            bounds.push(((a + b) * 0.5, (b - a).length() * 0.5 + 1.));
        }
        let terrain =
            MeshData::surface_uv1(&bed.geometry.vertices, &bed.chart, &bed.geometry.indices)?;
        let bed = RenderObject::new(meshes.create(terrain)?, material[0]);
        let rocks = if masses.indices.is_empty() {
            None
        } else {
            let b = &masses;
            let mesh = if mineral {
                MeshData::surface_uv1(&b.vertices, &vec![[0.; 2]; b.vertices.len()], &b.indices)?
            } else {
                MeshData::surface(&b.vertices, &b.indices)?
            };
            Some(RenderObject::new(meshes.create(mesh)?, material[1]))
        };
        rows.push(Strip {
            bed,
            rocks,
            offsets,
            bounds,
        });
    }
    Ok(rows)
}
