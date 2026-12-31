//! Authoritative grid vertices and the corresponding mesh pages for a prepared landscape.
//! Only the ray scene uses coarse distant occluders and small shrub proxies.
use super::*;
use crate::terrain::{TerrainChangeSet, TileId};
use sashiko_renderer_pbr::pbr::PbrVertex;
use std::{f32::consts::TAU, ops::Range};
mod bark;
mod camera;
pub(super) use camera::Camera;
mod cover;
mod litter;
pub(super) use litter::{TrailPage, trail_debris};
mod sediment;
pub(super) use sediment::{bed, hash, unit};
mod grove;
mod structures;
#[cfg(test)]
mod tests;
mod woodland;
pub use grove::{Grove, GroveCounts};
pub(super) use structures::{structures, surround};
pub(super) use woodland::Source as WoodlandSource;
pub use woodland::{Woodland, WoodlandCounts};
mod outcrops;
mod region;
pub use outcrops::{Outcrops, RockDraws};
pub use region::AtlasStats;
pub(super) use region::{Region, RegionOptions};
pub(super) mod mineral;
pub use cover::{Cover, Models};

/// Shared by the indirect meadow and instanced crowns in the foliage light pass.
pub(super) const FOLIAGE_FILL_NITS: [f32; 3] = [0.045, 0.055, 0.066];

/// Group compatible instances without allocating or disturbing the
/// depth order inside one mesh and material.
#[derive(Default)]
struct Draws {
    counts: Vec<usize>,
    draws: Vec<(usize, RenderObject)>,
}

impl Draws {
    fn clear(&mut self) {
        self.counts.fill(0);
        self.draws.clear();
    }
    fn push(&mut self, key: usize, draw: RenderObject) {
        self.counts[key] += 1;
        self.draws.push((key, draw));
    }
    // Stable bucket order lets camera and shadow draws share one
    // transform page per run, even across several dozen sectors.
    fn append(&mut self, visible: &mut Vec<RenderObject>) {
        if let Some(&(_, draw)) = self.draws.first() {
            let mut offset = visible.len();
            for n in &mut self.counts {
                let count = *n;
                *n = offset;
                offset += count;
            }
            visible.resize(offset, draw);
            for &(key, draw) in &self.draws {
                visible[self.counts[key]] = draw;
                self.counts[key] += 1;
            }
        }
    }
}

pub const SOIL: usize = 0;
pub const ROCK: usize = 1;
pub const SHRUB: usize = 2;
pub const BARK: usize = 3;
pub const TWIGS: usize = 4;
pub const NAMES: [&str; 5] = ["ground", "boulder", "shrub", "boulder", "shrub"];
// Keep the four central tiles independent. The 16-draw tier leaves
// two more slots for separate near/far rock and shrub geometry.
pub const TILES: [&[TileId]; 6] = [
    &[[0, 0], [1, 0], [2, 0], [3, 0], [0, 1], [3, 1]],
    &[[0, 3], [1, 3], [2, 3], [3, 3], [0, 2], [3, 2]],
    &[[1, 1]],
    &[[2, 1]],
    &[[1, 2]],
    &[[2, 2]],
];
pub const OBJECTS: usize = TILES.len() + 6;
pub const OUTCROP: usize = OBJECTS;
// Fixed IDs used by the water motion/depth captures, independent of prop counts.
pub const WATER_TOKENS: [u32; 2] = [14, 15];
/// One static batch, after the reserved river and pool capture IDs.
pub const STRUCTURES: usize = WATER_TOKENS[1] as usize;
pub const SURROUND: usize = STRUCTURES + 1;
pub const STREAM_BED: usize = SURROUND + 1;
pub const TRAIL_DEBRIS: usize = STREAM_BED + 1;
pub(super) const STATIC_DRAWS: usize = OBJECTS + 5;

#[derive(Default)]
pub struct Buffer {
    pub vertices: Vec<PbrVertex>,
    pub indices: Vec<u32>,
}
impl Buffer {
    fn tangent(n: Vec3) -> Vec3 {
        // Tangent +X, bitangent -Z on the horizontal plane.
        let axis = if n.x().abs() > 0.999 {
            Vec3::Z
        } else {
            Vec3::X
        };
        (axis - n * n.dot(axis)).normalize_or_zero()
    }
    fn add(&mut self, p: Vec3, n: Vec3, uv: [f32; 2]) -> Result<()> {
        let t = Self::tangent(n);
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
    fn caster(mut self) -> Result<MeshData> {
        self.ensure_triangle()?;
        Ok(MeshData::surface_with_shadow_meshlets(
            &self.vertices,
            &self.indices,
            sashiko_renderer_pbr::mesh::ShadowPartition::Spatial,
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
pub struct Rays {
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub materials: Vec<u8>,
    pub soil: Range<u32>,
    pub groups: Vec<Range<u32>>,
    pub types: Vec<usize>,
    pub receivers: usize,
    pub bounds: [[f32; 2]; 2],
    pub water: [u32; 2],
    pub probes: Option<crate::terrain::ProbeSite>,
    pub coverage: ProbeCoverage,
}
impl Rays {
    pub(super) fn center(&self) -> [f32; 2] {
        std::array::from_fn(|i| 0.5 * (self.bounds[0][i] + self.bounds[1][i]))
    }

    fn probe_layout(&self) -> (crate::terrain::ProbeSite, Option<u32>) {
        let [x, z] = self.center();
        let mut p = self.probes.unwrap_or(crate::terrain::ProbeSite {
            min: [x - 15., -5., z - 15.],
            max: [x + 15., 7., z + 15.],
            counts: [10, 4, 10],
            updates: 80,
        });
        if self.coverage == ProbeCoverage::Site {
            return (p, None);
        }
        // Keep the outer volume at four site widths. Shorter near cells
        // resolve more variation between crowns with the same update budget.
        const FAR_SCALE: u32 = 5;
        let inset = (1. - 4. / FAR_SCALE as f32) * 0.5;
        for (lo, hi) in p.min.iter_mut().zip(&mut p.max) {
            let margin = (*hi - *lo) * inset;
            *lo += margin;
            *hi -= margin;
        }
        (p, Some(FAR_SCALE))
    }

    pub(super) fn tracking(&self) -> Result<DdgiTracking> {
        let (p, scale) = self.probe_layout();
        let volume = DdgiVolume::new(p.min, p.max, p.counts)?;
        let far = scale.map(|scale| (scale, p.updates));
        Ok(DdgiTracking::new(volume, p.updates, far, true)?.with_rough_reflections())
    }

    fn includes_tree(&self, root: Vec3, radius: f32) -> bool {
        if self.coverage == ProbeCoverage::Landscape {
            return true;
        }
        let [x, z] = self.probes.map_or_else(
            || self.center(),
            |p| [(p.min[0] + p.max[0]) * 0.5, (p.min[2] + p.max[2]) * 0.5],
        );
        (root.x() - x).hypot(root.z() - z) <= 56. + radius
    }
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
            if self.types.last() == Some(&kind)
                && let Some(last) = self.groups.last_mut()
                && last.end == first
            {
                last.end = self.triangles.len() as u32;
                return;
            }
            self.groups.push(first..self.len());
            self.types.push(kind);
        }
    }
    fn receiver_grid(&self, g: crate::terrain::TerrainGrid) -> ([Range<usize>; 2], usize) {
        let [a, b] = g.bounds();
        let limits = |k: usize| {
            let last = g.dimensions()[k] - 1;
            if self.coverage == ProbeCoverage::Landscape {
                return 0..last;
            }
            let (lo, hi) = self.probes.map_or_else(
                || {
                    let mid = (a[k] + b[k]) * 0.5;
                    (mid - 56., mid + if k == 0 { 56. } else { 48. })
                },
                |p| (p.min[k * 2] - 41., p.max[k * 2] + 41.),
            );
            let start = (((lo - a[k]) / g.spacing()).floor() as usize).min(last - 1);
            let end = (((hi - a[k]) / g.spacing()).ceil() as usize).clamp(start + 1, last);
            start..end
        };
        let axes = std::array::from_fn(limits);
        // One static ray scene, never re-centred or rebuilt on camera movement.
        // Bound the receiver count even for finer heightfields.
        let cells = match self.coverage {
            ProbeCoverage::Site => 256,
            ProbeCoverage::Landscape => 640,
        };
        let step = ((1. / g.spacing()).round() as usize)
            .max(1)
            .max(axes[0].len().max(axes[1].len()).div_ceil(cells));
        (axes, step)
    }
    fn terrain(&mut self, ground: TerrainSurface<'_>) {
        let g = ground.detail.base().grid();
        self.bounds = g.bounds();
        self.water = ground.drainage.dimensions().map(|n| n as u32);
        self.probes = ground.scene.probes;
        let point = |i, j| {
            let [x, z] = g.world([i, j]);
            Vec3::new(x, ground.detail.height([x, z]).unwrap(), z)
        };
        let ([columns, rows], step) = self.receiver_grid(g);
        let faces = 2 * columns.len().div_ceil(step) * rows.len().div_ceil(step);
        self.triangles.reserve(faces);
        self.materials.reserve(faces * 32);
        for j in rows.clone().step_by(step) {
            for i in columns.clone().step_by(step) {
                let u = (i + step).min(columns.end);
                let v = (j + step).min(rows.end);
                let a = point(i, j);
                let b = point(u, j);
                let c = point(i, v);
                let d = point(u, v);
                let q = ground.detail.base().vertex([i, j]);
                let [stone, soil, grass, gravel] = q.material.map(|w| w as f32 / 255.);
                let rgb = std::array::from_fn(|k| {
                    stone * [0.14, 0.06, 0.026][k]
                        + soil * [0.127, 0.084, 0.054][k]
                        + grass * [0.047, 0.050, 0.020][k]
                        + gravel * [0.111, 0.080, 0.048][k]
                });
                let rgb = ground.habitat.sites[j * g.dimensions()[0] + i]
                    .albedo(rgb, &ground.habitat.palette);
                let rgb = mineral::indirect(ground, [a.x(), a.z()], rgb);
                self.push([a, c, b], rgb);
                self.push([b, c, d], rgb);
            }
        }
        self.soil = 0..self.len();
        self.receivers = self.triangles.len();
    }
}

pub struct Page {
    pub slot: usize,
    pub kind: usize,
    pub mesh: MeshData,
}

fn outcrop(field: &crate::terrain::RockField, mut buffer: Buffer) -> Result<MeshData> {
    if !field.mineral_surface {
        return buffer.caster();
    }
    buffer.ensure_triangle()?;
    let gravel = buffer
        .vertices
        .iter()
        .map(|v| {
            let [x, _, z] = v.position();
            grain_chart([x, z])
        })
        .collect::<Vec<_>>();
    Ok(MeshData::surface_uv1_with_shadow_meshlets(
        &buffer.vertices,
        &gravel,
        &buffer.indices,
        sashiko_renderer_pbr::mesh::ShadowPartition::Spatial,
    )?)
}
pub struct Geometry {
    pub pages: Vec<Page>,
    pub cover: Cover,
    pub rays: Option<Rays>,
}

impl Geometry {
    /// Keep the object and its motion ID stable through the first and last
    /// mineral edit. The placeholder is outside the playable bed.
    pub fn ensure_edit_slot(&mut self) -> Result<()> {
        if !self.pages.iter().any(|p| p.slot == OUTCROP) {
            let i = self.pages.partition_point(|p| p.kind == SOIL);
            self.pages.insert(
                i,
                Page {
                    slot: OUTCROP,
                    kind: ROCK,
                    mesh: Buffer::default().caster()?,
                },
            );
        }
        Ok(())
    }
    pub fn build(
        ground: &Ground,
        models: Option<&Models>,
        previous: Option<(&TerrainChangeSet, &Cover)>,
        gi: Option<ProbeCoverage>,
        normals: &textures::Texture,
    ) -> Result<Self> {
        if ground.atlas.is_some() {
            if gi == Some(ProbeCoverage::Landscape) {
                return Err("a terrain atlas supplies its own regional ray scene".into());
            }
            let cover = Cover::default();
            // Regional probes take their occluders and materials from
            // resident sectors. Only the receiver surface is shared.
            let rays = gi.map(|_| {
                let mut data = Rays::default();
                data.terrain(ground.surface());
                data
            });
            return Ok(Self {
                pages: Vec::new(),
                cover,
                rays,
            });
        }
        Self::from_surface(ground.surface(), models, previous, gi, normals)
    }
    pub fn from_surface(
        ground: TerrainSurface<'_>,
        models: Option<&Models>,
        previous: Option<(&TerrainChangeSet, &Cover)>,
        gi: Option<ProbeCoverage>,
        normals: &textures::Texture,
    ) -> Result<Self> {
        let surface = ground.detail.base();
        let tiles: Vec<_> = surface.grid().tiles().collect();
        let groups = [tiles.as_slice()];
        let layout = if tiles.len() == 16 && tiles.last() == Some(&[3, 3]) {
            &TILES[..]
        } else {
            &groups[..]
        };
        let mut pages = Vec::with_capacity(OBJECTS + 1);
        let mut stone = Buffer::default();
        let strata = mineral::map(ground);
        // The exposed bed is one continuous mesh across all terrain patches.
        // Contact paint from a placement changes the apron, never its triangles.
        let retain_bed = previous.is_some_and(|(c, _)| {
            !c.rocks.surface
                && c.bedrock.is_empty()
                && c.collision.is_empty()
                && c.shading.is_empty()
        });
        for (slot, ids) in layout.iter().enumerate() {
            if retain_bed
                || (strata.is_none()
                    && previous.is_none_or(|(c, _)| !c.rocks.surface)
                    && previous.is_some_and(|(c, _)| {
                        !ids.iter()
                            .any(|id| c.collision.contains(id) || c.shading.contains(id))
                    }))
            {
                continue;
            }
            let (mut patch, mut detail_uv) =
                patch_surface(ground.detail, ids, strata.is_none().then_some(normals))?;
            if let Some(map) = strata {
                mineral::partition(ground.detail, ids, map, &mut patch, &mut stone)?;
                if patch.indices.is_empty() {
                    patch.ensure_triangle()?;
                    detail_uv.resize(patch.vertices.len(), [0.; 2]);
                }
            }
            let mesh = MeshData::surface_uv1_with_shadow_meshlets(
                &patch.vertices,
                &detail_uv,
                &patch.indices,
                sashiko_renderer_pbr::mesh::ShadowPartition::Ground,
            )?;
            pages.push(Page {
                slot,
                kind: SOIL,
                mesh,
            });
        }
        if !retain_bed
            && let Some(field) = ground
                .rocks
                .filter(|r| r.mineral_surface || !r.instances.is_empty())
        {
            pages.push(Page {
                slot: OUTCROP,
                kind: ROCK,
                mesh: outcrop(field, stone)?,
            });
        }
        let cover = if let Some(models) = models {
            let cover = Cover::scatter(ground, models)?;
            cover.raster(models, previous.map(|(_, c)| c), &mut pages)?;
            cover
        } else {
            Cover::default()
        };
        let rays = gi.map(|coverage| cover.surface_rays(ground, coverage));
        // Terrain-only draws include exposed bedrock even without decorative props.
        pages.sort_unstable_by_key(|p| (p.slot >= TILES.len() && p.slot != OUTCROP, p.slot));
        Ok(Self { pages, rays, cover })
    }
}

pub fn water(ground: &Ground, bounds: Bounds) -> Result<Option<MeshData>> {
    finish_water(
        channel(&ground.detail, ground.pools.river(), &ground.stream)?,
        ground,
        bounds,
    )
}

use sashiko_renderer_pbr::passes::water::{WaterMesh, WaterVertex};
/// Build the river portion while the priority flood is still running.
pub fn channel(
    detail: &TerrainDetail,
    sheet: &crate::terrain::WaterSheet,
    stream: &crate::landscape::StreamSurface,
) -> Result<WaterMesh> {
    let mut mesh = WaterMesh::default();
    // Several triangles in the refined cell share the same river corner.
    // Reuse the detailed ground and flow queries only for this generation.
    let mut recent = [None::<(Vec3, WaterVertex)>; 16];
    let mut cursor = 0;
    let mut river = |p: Vec3| {
        if let Some((_, vertex)) = recent.iter().flatten().find(|(q, _)| *q == p) {
            return *vertex;
        }
        let xz = [p.x(), p.z()];
        let current = detail.base().flow_at(xz).expect("water inside terrain");
        let vertex = WaterVertex {
            bed: [p.x(), detail.height(xz).expect("channel bed"), p.z()],
            river_level: p.y(),
            current,
            ..Default::default()
        };
        recent[cursor] = Some((p, vertex));
        cursor = (cursor + 1) % recent.len();
        vertex
    };
    for (index, face) in sheet.triangles().enumerate() {
        let mut children = stream.triangles(index).peekable();
        if children.peek().is_none() {
            mesh.triangle(face.map(&mut river), None)?;
        }
        for child in children {
            mesh.triangle(
                child.map(|v| WaterVertex {
                    bed: [v.position.x(), v.bed, v.position.z()],
                    river_level: v.position.y(),
                    current: v.flow.to_array(),
                    aeration: v.foam,
                    swell: v.swell,
                    wash: v.wash,
                }),
                None,
            )?;
        }
    }
    Ok(mesh)
}
pub fn finish_water(
    mut mesh: WaterMesh,
    ground: &Ground,
    bounds: Bounds,
) -> Result<Option<MeshData>> {
    for face in ground.pools.faces() {
        // The prepared depression already carries its exact bed vertices.
        let points = face.bed.map(|p| WaterVertex {
            bed: p.to_array(),
            ..Default::default()
        });
        mesh.triangle(points, Some(face.pool))?;
    }
    Ok(mesh.finish(bounds)?)
}

pub fn patch(
    detail: &crate::terrain::TerrainDetail,
    ids: &[TileId],
) -> Result<(Buffer, Vec<[f32; 2]>)> {
    patch_surface(detail, ids, None)
}

fn patch_surface(
    detail: &crate::terrain::TerrainDetail,
    ids: &[TileId],
    normals: Option<&textures::Texture>,
) -> Result<(Buffer, Vec<[f32; 2]>)> {
    let mut patch = Buffer::default();
    let mut detail_uv = Vec::new();
    for &id in ids {
        let mesh = detail.tile(id).ok_or("missing detailed tile")?;
        let offset = patch.vertices.len() as u32;
        for (&p, &n) in mesh.vertices().iter().zip(mesh.normals()) {
            // Rock relief modifies shading only. Keep collision, flow and brush hits on the detailed bed.
            let mut shading = n;
            if let Some(map) = normals
                && let Some(rock) = detail.base().rock_weight([p.x(), p.z()])
                && rock > 0.
            {
                let [x, y, z] = p.to_array();
                let [a, b, c] = n.to_array().map(|v| v.powi(4));
                let sample = |u, v| map.sample(u, v).map(|s| (s - 127.5) / 127.5);
                let [u, v, _] = sample(z, -y);
                let [s, t, _] = sample(x, -z);
                let [l, m, _] = sample(x, -y);
                let slope = Vec3::new(b * s + c * l, -a * v - c * m, a * u - b * t) / (a + b + c);
                shading = (n + (slope - n * n.dot(slope)) * rock).normalize_or_zero();
            }
            patch.add(p, shading, uv(detail.base().grid(), p))?;
            detail_uv.push(grain_chart([p.x(), p.z()]));
        }
        patch
            .indices
            .extend(mesh.triangles().iter().flatten().map(|i| *i + offset));
    }
    Ok((patch, detail_uv))
}

fn uv(g: crate::terrain::TerrainGrid, p: Vec3) -> [f32; 2] {
    let [a, b] = g.bounds();
    [
        (p.x() - a[0]) / (b[0] - a[0]),
        (b[1] - p.z()) / (b[1] - a[1]),
    ]
}

// One repeat per 80 cm. A vertical shear can cancel a whole texture
// axis on a slope. Keep the gravel warp a contraction in XZ (both
// absolute derivative row sums below 0.47), also during a height morph.
// Exposed rock uses a separate triplanar projection in metres.
pub fn grain_chart([x, z]: [f32; 2]) -> [f32; 2] {
    [
        x + 0.19 * (z * 0.86 + x * 0.51).sin() + 0.053 * (x * 2.13 - z * 1.57).cos(),
        -z + 0.16 * (x * 0.91 - z * 0.58).cos() + 0.061 * (z * 2.04 + x * 1.36).sin(),
    ]
    .map(|v| v * 1.25)
}
