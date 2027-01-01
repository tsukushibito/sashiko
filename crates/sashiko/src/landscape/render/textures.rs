use super::*;
use crate::environment::sky::{Atlas, PreparedSky, Sky};
use geometry::*;
use sashiko_renderer_pbr::{
    core::{
        graph::{ImageDesc, ImageRegion},
        runtime::{FrameId, ManagedImage},
    },
    material::{MaterialHandle, MaterialTexture},
    pipeline::{AssetPreparation, EnvironmentMaps},
};
use std::{sync::Arc, time::Instant};

mod compact;
pub(super) mod joinery;
mod minerals;
mod surround;
mod swatches;
mod tracks;
mod trail;
pub use minerals::Minerals;

#[derive(Default)]
pub(super) struct Scenery {
    pub decals: Option<ir::decal::Atlas>,
    pub fixed_tracks: bool,
    pub structures: Option<MaterialHandle>,
    pub surround: Option<MaterialHandle>,
    pub bed: Option<MaterialHandle>,
    pub litter: Option<MaterialHandle>,
}

pub const ROCK_SIZE: usize = 1024;
pub(super) const COVER_RATE: usize = 4;

pub struct MaterialSource<'a> {
    pub root: &'a Path,
    pub maps: Option<(
        &'a crate::asset::ObjectStore,
        &'a super::super::TerrainAsset,
    )>,
}
impl MaterialSource<'_> {
    pub fn uptake(&self) -> Result<[f32; 2]> {
        if let Some((_, asset)) = self.maps {
            return Ok(asset.uptake);
        }
        let path = self.root.join("response.json");
        if !path.try_exists()? {
            return Ok([1.; 2]);
        }
        let values: [f32; 2] = serde_json::from_slice(&std::fs::read(path)?)?;
        if values.iter().any(|v| !(0.0..=16.).contains(v)) {
            return Err("invalid substrate water response".into());
        }
        Ok(values)
    }
    pub(super) fn timber(
        &self,
        blocks: &[crate::terrain::TerrainBlock],
    ) -> Result<Option<crate::asset::terrain::timber::Kit>> {
        use crate::asset::terrain::timber;
        if blocks.iter().all(|b| b.finish.timber_profile().is_none()) {
            return Ok(None);
        }
        Ok(Some(timber::Kit::read(&self.read(timber::FILE)?, blocks)?))
    }
    pub fn stone_normals(&self) -> Result<Texture> {
        Texture::parse("stone_n", self.read("stone_n.rgba")?)
    }
    fn read(&self, key: &str) -> Result<Vec<u8>> {
        if let Some((store, asset)) = self.maps {
            if let Some(reference) = asset.vegetation.get(key) {
                return Ok(store.load(reference)?.to_vec());
            }
            Ok(store
                .load(asset.maps.get(key).ok_or("missing ground texture")?)?
                .to_vec())
        } else {
            let plant = self.root.join("plants").join(key);
            Ok(std::fs::read(if plant.is_file() {
                plant
            } else {
                self.root.join(key)
            })?)
        }
    }
}
pub struct Texture {
    pub desc: ImageDesc,
    pub data: Vec<u8>,
}
impl Texture {
    fn parse(name: &str, mut data: Vec<u8>) -> Result<Self> {
        let header = data.get(..12).ok_or("missing map header")?;
        let [w, h, m] = std::array::from_fn(|i| {
            u32::from_le_bytes(header[4 * i..4 * i + 4].try_into().unwrap())
        });
        let side = match name {
            "bark" => 512u32,
            "soil" | "soil_n" | "gravel" | "gravel_n" | "relief" => 2048,
            _ => 1024,
        };
        let expected = if matches!(name, "sward" | "sward_relief") {
            (6144, 4096, 7)
        } else {
            (side, side, side.ilog2() + 1)
        };
        if (w, h, m) != expected {
            return Err("incomplete lab mip chain".into());
        }
        data.drain(..12);
        let desc = if name.ends_with("_n") || matches!(name, "relief" | "sward_relief") {
            ImageDesc::rgba8(w, h)
        } else {
            ImageDesc::rgba8_srgb(w, h)
        }
        .with_mip_levels(m);
        if desc.byte_len() != Some(data.len() as u64) {
            return Err("truncated texture".into());
        }
        Ok(Self { desc, data })
    }
    // Bake all three planar samples from metre coordinates on a static
    // surface. The normal weights are continuous across the tile edges.
    pub(super) fn sample(&self, u: f32, v: f32) -> [f32; 3] {
        let at = |a: f32| ((a * (1024. / 6.5)).floor() as i32 & 1023) as usize;
        let i = 4 * (at(u) + 1024 * at(v));
        std::array::from_fn(|k| self.data[i + k] as f32)
    }
}

#[derive(Clone)]
pub struct Baked {
    cells: [usize; 2],
    apron: Vec<u8>,
    apron_width: usize,
    pub color: Vec<u8>,
    pub cover: Vec<u8>,
    // Preserve the matching offscreen terrain and grain coordinates. A
    // local brush edit need not query every triangle in the watershed.
    pub horizon: Vec<[u8; 8]>,
    reflection_window: Option<[f32; 3]>,
    pub chart: Vec<[u8; 8]>,
    pub variation: std::sync::Arc<[i8]>,
    pub bank: Vec<f32>,
    pub sites: Vec<crate::terrain::GroundCover>,
    pub habitat: Vec<u8>,
    pub extra: Vec<u8>,
}

/// Smooth deterministic value noise in the range -1..=1.
pub fn noise(x: f32, y: f32) -> f32 {
    let value = |x: u32, y: u32| {
        let mut n = x.wrapping_mul(0x237b_f2a5) ^ y.wrapping_mul(0x8235_db87);
        n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
        n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
        ((n ^ (n >> 16)) as i32) as f32 / i32::MAX as f32
    };
    let smooth = |t: f32| t * t * (3. - 2. * t);
    let [i, j] = [x, y].map(|v| v.floor() as i32 as u32);
    let [u, v] = [x, y].map(|v| smooth(v - v.floor()));
    let row = |j| value(i, j) * (1. - u) + value(i.wrapping_add(1), j) * u;
    row(j) * (1. - v) + row(j.wrapping_add(1)) * v
}

// Replace the broad contrast removed from the repeating scans at cook
// time. Sample in metres so the pattern survives tile and grid changes.
fn mineral_tint(x: f32, z: f32, patch: f32) -> f32 {
    let broad = noise((0.8 * x + 0.6 * z) / 17., (0.8 * z - 0.6 * x) / 17.);
    let local = noise(
        (0.6 * x - 0.8 * z) / 5. + 17.,
        (0.8 * x + 0.6 * z) / 5. - 9.,
    );
    224. + 36. * patch + 11. * broad + 8. * local
}

// Cache broad and small patches in the terrain chart. They never depend
// on the tile or camera, and are shared by every edit and undo.
pub(super) fn surface_patch(x: f32, y: f32) -> i8 {
    (47. * noise(x / 27., y / 33.) + 55. * noise(x / 5.1, y / 7.3) + 25. * noise(x / 1.6, y / 1.8))
        as i8
}
fn patches([cw, ch]: [usize; 2]) -> Vec<i8> {
    (0..cw * ch)
        .map(|i| {
            let x = (i % cw) as f32;
            let y = (i / cw) as f32;
            surface_patch(x, y)
        })
        .collect()
}
enum Update<'a> {
    Tiles,
    Cover,
    Cells(&'a [bool]),
}
impl Baked {
    pub fn new(grid: crate::terrain::TerrainGrid) -> Result<Self> {
        let cells = grid.dimensions().map(|n| n - 1);
        let [cw, ch] = cells.map(|n| n * COVER_RATE);
        let [rw, rh] = cells.map(|n| n * 2);
        if cw.max(ch) > 16384 || cw * ch > 16_777_216 {
            return Err("terrain surface exceeds resident texture budget".into());
        }
        Ok(Self {
            cells,
            apron: Vec::new(),
            apron_width: 0,
            color: vec![0; rw * rh * 4],
            cover: vec![0; cw * ch * 4],
            horizon: vec![[0; 8]; rw * rh],
            reflection_window: None,
            chart: vec![[0; 8]; rw * rh],
            variation: patches([cw, ch]).into(),
            bank: Vec::new(),
            sites: Vec::new(),
            habitat: vec![0; cw * ch * 4],
            extra: vec![0; cw * ch * 4],
        })
    }
    fn for_ground(ground: &Ground, stone: &Texture) -> Result<Self> {
        let mut baked = Baked::new(ground.detail.base().grid())?;
        baked.prepare_apron(ground.surface());
        baked.fill_cells(
            &ground.habitat,
            &ground.detail,
            stone,
            None,
            Update::Tiles,
            ground.pools.river(),
        )?;
        Ok(baked)
    }

    fn prepare_apron(&mut self, ground: TerrainSurface<'_>) -> Vec<u8> {
        let next = mineral::map(ground)
            .map(|m| mineral::apron(m, &ground.habitat.contacts))
            .unwrap_or_default();
        std::mem::replace(&mut self.apron, next)
    }
    pub fn fill(
        &mut self,
        site: &super::super::Habitat,
        detail: &TerrainDetail,
        map: &Texture,
        changes: Option<&TerrainChangeSet>,
    ) -> Result<()> {
        self.fill_cells(site, detail, map, changes, Update::Tiles, &detail.river())
    }
    /// Re-evaluate the exact chart inputs of an edit with the same atlas.
    /// A moved channel influences neighbouring dry corners, and downhill
    /// catchments can change habitat far beyond the brush.
    pub fn update(
        &mut self,
        before: &TerrainDetail,
        ground: &Ground,
        map: &Texture,
        delta: &TerrainChangeSet,
    ) -> Result<()> {
        self.update_surface(before, ground.surface(), map, delta)
            .map(drop)
    }
    fn update_surface(
        &mut self,
        before: &TerrainDetail,
        ground: TerrainSurface<'_>,
        map: &Texture,
        delta: &TerrainChangeSet,
    ) -> Result<Vec<bool>> {
        let detail = ground.detail;
        let grid = detail.base().grid();
        let [w, h] = self.cells;
        if grid != before.base().grid()
            || grid.dimensions() != [w + 1, h + 1]
            || self.sites.is_empty()
        {
            return Err("incompatible terrain edit".into());
        }
        let mut dirty = vec![false; w * h];
        let previous_apron = self.prepare_apron(ground);
        for (k, site) in ground.habitat.sites.iter().enumerate() {
            if *site != self.sites[k]
                || ground.habitat.bank[k] != self.bank[k]
                || previous_apron.get(k) != self.apron.get(k)
            {
                let (x, z) = (k % (w + 1), k / (w + 1));
                for row in z.saturating_sub(1)..z.min(h - 1) + 1 {
                    dirty[row * w + x.saturating_sub(1)..=row * w + x.min(w - 1)].fill(true);
                }
            }
        }
        for &id in &delta.samples {
            let [ox, oz] = grid.tile_origin(id);
            for z in oz..=oz + grid.cells() {
                for x in ox..=ox + grid.cells() {
                    if detail.base().vertex([x, z]) != before.base().vertex([x, z]) {
                        // A cell uses four corners and the one-vertex halo for normal and river levels.
                        for row in z.saturating_sub(2)..=(z + 1).min(h - 1) {
                            dirty[row * w + x.saturating_sub(2)..=row * w + (x + 1).min(w - 1)]
                                .fill(true);
                        }
                    }
                }
            }
        }
        // Compare the actual triangle data, not tile-local vertex indices:
        // inserting a single refined cell can renumber an entire page.
        for &id in &delta.shading {
            let [ox, oz] = grid.tile_origin(id);
            for z in oz..oz + grid.cells() {
                for x in ox..ox + grid.cells() {
                    if dirty[z * w + x] {
                        continue;
                    }
                    let (a, af) = before.cell([x, z]).ok_or("missing prior cell")?;
                    let (b, bf) = detail.cell([x, z]).ok_or("missing edited cell")?;
                    dirty[z * w + x] = af.len() != bf.len()
                        || af
                            .iter()
                            .flatten()
                            .zip(bf.iter().flatten())
                            .any(|(&i, &j)| {
                                let (i, j) = (i as usize, j as usize);
                                a.vertices()[i] != b.vertices()[j]
                                    || a.compaction()[i] != b.compaction()[j]
                            });
                }
            }
        }
        self.fill_cells(
            ground.habitat,
            detail,
            map,
            None,
            Update::Cells(&dirty),
            ground.river,
        )?;
        Ok(dirty)
    }

    fn fill_cells(
        &mut self,
        site: &super::super::Habitat,
        detail: &TerrainDetail,
        map: &Texture,
        changes: Option<&TerrainChangeSet>,
        update: Update<'_>,
        river: &crate::terrain::WaterSheet,
    ) -> Result<()> {
        let [cw, ch] = self.cells.map(|n| n * COVER_RATE);
        let [rw, rh] = self.cells.map(|n| n * 2);
        if detail.base().grid().dimensions() != self.cells.map(|n| n + 1) {
            return Err("incompatible terrain chart".into());
        }
        let ground = detail.base();
        let grid = ground.grid();
        let bank = &site.bank;
        let sites = &site.sites;
        let [w, _] = grid.dimensions();
        for id in grid.tiles() {
            let [ox, oz] = grid.tile_origin(id);
            if changes.is_some_and(|c| !c.shading.contains(&id) && !c.samples.contains(&id))
                && (oz..=oz + grid.cells()).all(|j| {
                    let r = (j * w + ox)..=(j * w + ox + grid.cells());
                    self.sites[r.clone()] == sites[r.clone()] && self.bank[r.clone()] == bank[r]
                })
            {
                continue;
            }
            for j in oz..oz + grid.cells() {
                for i in ox..ox + grid.cells() {
                    if let Update::Cells(cells) = update
                        && !cells[j * self.cells[0] + i]
                    {
                        continue;
                    }
                    if matches!(update, Update::Cover) {
                        let k = j * w + i;
                        if [k, k + 1, k + w, k + w + 1]
                            .iter()
                            .all(|&x| sites[x] == self.sites[x])
                        {
                            continue;
                        }
                    }
                    let a = ground.vertex([i, j]);
                    let b = ground.vertex([i + 1, j]);
                    let c = ground.vertex([i, j + 1]);
                    let d = ground.vertex([i + 1, j + 1]);
                    let [x, z] = grid.world([i, j]);
                    let detailed = detail.cell([i, j]).unwrap().1.len() > 2;
                    let k = j * w + i;
                    let stones = if self.apron.is_empty() {
                        [0; 4]
                    } else {
                        [k, k + 1, k + w, k + w + 1].map(|i| self.apron[i])
                    };
                    let talus = |u: f32, v: f32, variation: f32| {
                        if stones == [0; 4] {
                            return 0.;
                        }
                        let [a, b, c, d] = stones;
                        let row = |x: u8, y: u8| f32::from(x) * (1. - u) + f32::from(y) * u;
                        let w = (row(a, b) * (1. - v) + row(c, d) * v) / 255.;
                        (w + 4.25 * variation * w * (1. - w)).clamp(0., 1.)
                    };
                    let margin = |u: f32, v: f32| {
                        let row = |j: usize| bank[j * w + i] * (1. - u) + bank[j * w + i + 1] * u;
                        row(j) * (1. - v) + row(j + 1) * v
                    };
                    for y1 in 0..COVER_RATE {
                        for x1 in 0..COVER_RATE {
                            let u = (x1 as f32 + 0.5) / COVER_RATE as f32;
                            let v = (y1 as f32 + 0.5) / COVER_RATE as f32;
                            let weight = |k: usize| {
                                let w = |s: u8| s as f32 / 255.;
                                let t = w(a.material[k]) * (1. - u) + w(b.material[k]) * u;
                                let b = w(c.material[k]) * (1. - u) + w(d.material[k]) * u;
                                t * (1. - v) + b * v
                            };
                            let pixel = (ch - 1 - j * COVER_RATE - y1) * cw + i * COVER_RATE + x1;
                            let m = self.variation[pixel] as f32 / 127.;
                            let gravel = weight(3);
                            let debris = talus(u, v, m);
                            let rut = if detailed {
                                detail
                                    .sample_at([x + u * grid.spacing(), z + v * grid.spacing()])
                                    .unwrap()
                                    .compaction
                            } else {
                                0.
                            };
                            let bank = margin(u, v);
                            // Capillary reach at the actual waterline. The
                            // broader mineral zone still drives the grain mix.
                            let water = if bank > 0. {
                                let hit = detail
                                    .hit([x + u * grid.spacing(), z + v * grid.spacing()])
                                    .unwrap();
                                river.height(hit, 0.).map_or(0., |level| {
                                    let height = hit.ground.elevation - level + 0.004 * m;
                                    let reach = 0.085 - 0.052 * gravel;
                                    ((reach - height) / (reach + 0.012)).clamp(0., 1.)
                                })
                            } else {
                                0.
                            };
                            let index = j * w + i;
                            let habitat = std::array::from_fn::<_, 5, _>(|k| {
                                let row = |idx: usize| {
                                    sites[idx].0[k] * (1. - u) + sites[idx + 1].0[k] * u
                                };
                                (row(index) * (1. - v) + row(index + w) * v)
                                    * (1. - rut)
                                    * (1. - water)
                                    * (1. - debris)
                            });
                            let density =
                                (1. + 0.42 * m).min(1. / habitat.iter().sum::<f32>().max(0.01));
                            let paint = habitat.map(|v| (v * density * 255. + 0.5) as u8);
                            let offset = 4 * pixel;
                            self.habitat[offset..offset + 4].copy_from_slice(&paint[..4]);
                            let broad = site.phase[index] * (1. - u) * (1. - v)
                                + site.phase[index + 1] * u * (1. - v)
                                + site.phase[index + w] * (1. - u) * v
                                + site.phase[index + w + 1] * u * v;
                            self.extra[offset..offset + 4].copy_from_slice(&[
                                paint[4],
                                (140. + m * 70.) as u8,
                                (128. + broad * 116.) as u8,
                                (water * 255.) as u8,
                            ]);
                            // BA interpolate from
                            // fine soil via the height test to continuous gravel.
                            let fraction = (gravel + 0.69 * gravel.min(1. - gravel) - 0.35 * rut
                                + 0.91 * bank
                                + 0.5 * m)
                                .clamp(0., 1.);
                            let fraction = fraction + debris * (1. - fraction);
                            let weights = [water * 0.80, rut, fraction * 2., fraction * 2. - 1.];
                            self.cover[4 * pixel..4 * pixel + 4]
                                .copy_from_slice(&weights.map(|w| (w * 255. + 0.5) as u8));
                        }
                    }
                    let n = ground.normal([i, j]);
                    let [ax, ay, az] = n.to_array().map(|s| s.powi(4));
                    for y1 in 0..2 {
                        for x1 in 0..2 {
                            let u = 0.25 + 0.5 * x1 as f32;
                            let v = 0.25 + 0.5 * y1 as f32;
                            let x = x + u * grid.spacing();
                            let z = z + v * grid.spacing();
                            let h = if u + v <= 1. {
                                a.elevation * (1. - u - v) + b.elevation * u + c.elevation * v
                            } else {
                                d.elevation * (u + v - 1.)
                                    + b.elevation * (1. - v)
                                    + c.elevation * (1. - u)
                            };
                            let px = map.sample(z, -h);
                            let py = map.sample(x, -z);
                            let pz = map.sample(x, -h);
                            let index = 4 * ((rh - 1 - 2 * j - y1) * rw + 2 * i + x1);
                            // Low-frequency colour belongs to the site, not the
                            // repeating photo. Leave mineral deposits on the bank.
                            let pixel =
                                (ch - 1 - j * COVER_RATE - 2 * y1) * cw + i * COVER_RATE + 2 * x1;
                            let m = self.variation[pixel] as f32 / 127.;
                            let value = mineral_tint(x, z, m);
                            let debris = talus(u, v, m);
                            let rock = (b.material[0] as f32 + c.material[0] as f32) / 510.;
                            for k in 0..3 {
                                let wall = (ax * px[k] + ay * py[k] + az * pz[k]) / (ax + ay + az);
                                let lowland = value;
                                let mineral = (wall * [1.9, 2.0, 2.3][k]).min(255.);
                                let base = (1. - rock) * lowland + rock * mineral;
                                // The contact ring is crushed granite. Its linear
                                // tint times the gravel factor is shared with the
                                // buried edge of the mineral material.
                                let grit = [196., 218., 252.][k];
                                self.color[index + k] = (base + (grit - base) * debris) as u8;
                            }
                            self.color[index + 3] = 255;
                            self.landscape(&site.palette, detail, 2 * i + x1, 2 * j + y1)?;
                        }
                    }
                }
            }
        }
        self.bank.clone_from(bank);
        self.sites.clone_from(sites);
        Ok(())
    }

    // Reflection rows follow increasing world Z, unlike the material
    // chart. Sample the actual relief, including the bottom of each rut.
    fn landscape(
        &mut self,
        palette: &crate::terrain::GroundPalette,
        ground: &TerrainDetail,
        i: usize,
        j: usize,
    ) -> Result<()> {
        let [cw, ch] = self.cells.map(|n| n * COVER_RATE);
        let [rw, rh] = self.cells.map(|n| n * 2);
        let g = ground.base().grid();
        let [x, z] = g.world([0, 0]);
        let [u, v] = [i, j].map(|k| (k as f32 + 0.5) * g.spacing() * 0.5);
        let p = [x + u, z + v];
        let y = ground.height(p).ok_or("missing reflected terrain height")?;
        let base = 4 * ((rh - 1 - j) * rw + i);
        let pixel = 4 * ((ch - 1 - 2 * j) * cw + 2 * i);
        let f = (self.cover[pixel + 2] as f32 + self.cover[pixel + 3] as f32) / 510.;
        let wet = 1. - self.cover[pixel] as f32 * (0.55 / 255.);
        let rgb = std::array::from_fn(|k| {
            let tint = (self.color[base + k] as f32 / 255.).powi(2);
            wet * tint * ((1. - f) * [0.139, 0.095, 0.061][k] + f * [0.132, 0.111, 0.084][k])
        });
        let weights = std::array::from_fn(|k| {
            if k == 4 {
                self.extra[pixel] as f32 / 255.
            } else {
                self.habitat[pixel + k] as f32 / 255.
            }
        });
        let rgb = crate::terrain::GroundCover(weights).albedo(rgb, palette);
        let index = j * rw + i;
        self.horizon[index] = WaterSurface::pack_texel([rgb[0], rgb[1], rgb[2], y]);
        let [u, v] = grain_chart(p);
        let compaction = self.cover[pixel + 1] as f32 / 255.;
        let retention = 1. - 0.34 * f - 0.09 * compaction;
        self.chart[index] =
            WaterSurface::pack_texel([u - p[0] * 1.25, v + p[1] * 1.25, f, retention]);
        Ok(())
    }

    // Planes share one descriptor. The page producer reads the first plane
    // with the separate weight grid. Hybrid drawing samples weights here too,
    // so it can reuse both source atlases without a thirteenth material map.
    fn site_layout(&self, planes: usize) -> (ImageDesc, usize) {
        let [w, h] = self.cells.map(|v| v * COVER_RATE);
        // Baked::new caps the area at 4096^2, so one axis always fits.
        if h * planes <= 16384 {
            (
                ImageDesc::rgba8(w as u32, (h * planes) as u32),
                self.extra.len(),
            )
        } else {
            (ImageDesc::rgba8((w * planes) as u32, h as u32), w * 4)
        }
    }

    fn upload_extra(
        &self,
        r: &mut WindowRenderer,
        field: &meadow::Field,
        hybrid: bool,
    ) -> Result<ManagedImage> {
        let planes = 1 + usize::from(hybrid) + usize::from(!field.far.is_empty());
        if planes == 1 {
            return upload(r, self.mask(), &self.extra);
        }
        let (desc, pitch) = self.site_layout(planes);
        let pixels = self.pack_site(pitch, hybrid, &field.far);
        upload(r, desc, &pixels)
    }

    fn pack_site(&self, pitch: usize, hybrid: bool, meadow: &[u8]) -> Vec<u8> {
        let mut pixels =
            Vec::with_capacity(self.extra.len() * (1 + usize::from(hybrid)) + meadow.len());
        for start in (0..self.extra.len()).step_by(pitch) {
            let range = start..start + pitch;
            pixels.extend_from_slice(&self.extra[range.clone()]);
            if hybrid {
                pixels.extend_from_slice(&self.habitat[range.clone()]);
            }
            if !meadow.is_empty() {
                pixels.extend_from_slice(&meadow[range]);
            }
        }
        pixels
    }
    fn replace(
        self,
        r: &mut WindowRenderer,
        field: meadow::Field,
        old: &SurfaceMaps,
    ) -> Result<SurfaceMaps> {
        let [w, h] = self.cells;
        let cw = w * COVER_RATE;
        let ch = h * COVER_RATE;
        let b = &old.baked;
        let extra = if old.field.far.len() != field.far.len() {
            Arc::new(self.upload_extra(r, &field, false)?)
        } else {
            let offset = if ch <= 8192 {
                [0, ch as u32]
            } else {
                [cw as u32, 0]
            };
            let mut patches = Vec::with_capacity(2);
            if let Some(rows) = changed_rows(&b.extra, &self.extra, cw * 4) {
                patches.push(strip(&self.extra, cw, 4, rows, [0; 2]));
            }
            if let Some(rows) = changed_rows(&old.field.far, &field.far, cw * 4) {
                patches.push(strip(&field.far, cw, 4, rows, offset));
            }
            if patches.is_empty() {
                old.images[3].clone()
            } else {
                Arc::new(transfer(r, |r| {
                    r.patch_texture("terrain", &old.images[3], &patches)
                })?)
            }
        };
        let mut patch = |image: &Arc<ManagedImage>,
                         before: &[u8],
                         after: &[u8],
                         width,
                         size|
         -> Result<Arc<ManagedImage>> {
            let Some(rows) = changed_rows(before, after, width * size) else {
                return Ok(image.clone());
            };
            let area = strip(after, width, size, rows, [0; 2]);
            Ok(Arc::new(transfer(r, |r| {
                r.patch_texture("terrain", image, &[area])
            })?))
        };
        Ok(SurfaceMaps {
            images: [
                patch(&old.images[0], &b.color, &self.color, w * 2, 4)?,
                patch(&old.images[1], &b.cover, &self.cover, cw, 4)?,
                patch(&old.images[2], &b.habitat, &self.habitat, cw, 4)?,
                extra,
            ],
            horizon: patch(
                &old.horizon,
                b.horizon.as_flattened(),
                self.horizon.as_flattened(),
                w * 2,
                8,
            )?,
            chart: patch(
                &old.chart,
                b.chart.as_flattened(),
                self.chart.as_flattened(),
                w * 2,
                8,
            )?,
            field,
            baked: self,
        })
    }
    fn upload(
        self,
        renderer: &mut WindowRenderer,
        field: meadow::Field,
        hybrid: bool,
        tiled: Option<[Texture; 2]>,
    ) -> Result<SurfaceMaps> {
        let [weights, details] = if let Some(pair) = tiled {
            renderer.prepare_initial_images(pair.iter().map(|i| i.desc))?;
            let mut queue = renderer.transfer_queue()?;
            let mut load =
                |t: Texture| queue.upload_initial("ground tiles", t.desc, &t.data, 3 << 20, WAIT);
            let [a, b] = pair;
            [load(a)?, load(b)?]
        } else {
            [
                upload(renderer, self.mask(), &self.habitat)?,
                self.upload_extra(renderer, &field, hybrid)?,
            ]
        };
        Ok(SurfaceMaps {
            images: [
                upload(renderer, self.tint(), &self.color)?.into(),
                upload(renderer, self.mask(), &self.cover)?.into(),
                weights.into(),
                details.into(),
            ],
            horizon: upload(renderer, self.horizon_desc(), self.horizon.as_flattened())?.into(),
            chart: upload(renderer, self.reflected(), self.chart.as_flattened())?.into(),
            field,
            baked: self,
        })
    }
}

pub struct Maps {
    pub minerals: Minerals,
    pub(super) pages: Option<super::ground_pages::Pages>,
    pub sky: PreparedSky,
    grid: crate::terrain::TerrainGrid,
    pub atlas: ManagedImage,
    pub drops: ManagedImage,
    pub ibl: EnvironmentMaps,
    fixed: Vec<ManagedImage>,
    reservations: Vec<ImageDesc>,
    stone: Texture,
    pub surface: SurfaceMaps,
}

pub struct SurfaceMaps {
    pub(super) field: meadow::Field,
    baked: Baked,
    pub(super) images: [Arc<ManagedImage>; 4],
    pub horizon: Arc<ManagedImage>,
    pub chart: Arc<ManagedImage>,
}
impl SurfaceMaps {
    pub fn bind(&self, materials: &mut Materials, handles: &[MaterialHandle; 5]) -> Result<()> {
        let handle = handles[SOIL];
        {
            for (key, tex) in ["tint", "cover", "habitat", "habitat_extra"]
                .into_iter()
                .zip(&self.images)
            {
                materials.set_image(handle, key, fixed(tex)?)?;
            }
        }
        Ok(())
    }
}
pub fn upload(
    renderer: &mut WindowRenderer,
    desc: ImageDesc,
    bytes: &[u8],
) -> Result<ManagedImage> {
    upload_group(renderer, desc, bytes, "terrain")
}
pub(super) fn upload_group(
    renderer: &mut WindowRenderer,
    desc: ImageDesc,
    bytes: &[u8],
    group: &'static str,
) -> Result<ManagedImage> {
    transfer(renderer, |r| r.upload_texture(group, desc, bytes))
}

pub(super) fn transfer(
    renderer: &mut WindowRenderer,
    mut submit: impl FnMut(
        &mut WindowRenderer,
    ) -> std::result::Result<
        (FrameId, ManagedImage),
        sashiko_renderer_pbr::AssetPrepareError,
    >,
) -> Result<ManagedImage> {
    let start = Instant::now();
    // A paint can arrive with both presentation slots still occupied.
    // Poll only a retryable submission. Never resubmit an accepted upload.
    let (ticket, image) = loop {
        match submit(renderer) {
            Ok(v) => break v,
            Err(e)
                if start.elapsed() < WAIT
                    && e.capacity().is_some_and(|c| {
                        c.recovery() == sashiko_renderer_pbr::CapacityRecovery::Poll
                    }) =>
            {
                std::thread::yield_now()
            }
            Err(e) => return Err(e.into()),
        }
    };
    while !renderer.poll_texture_upload(ticket)? {
        if start.elapsed() > WAIT {
            return Err("terrain texture upload timeout".into());
        }
        std::thread::yield_now();
    }
    Ok(image)
}

// A full-width strip needs no repacking. For paired textures the two
// planes may be stacked vertically or placed side by side.
fn strip(
    data: &[u8],
    width: usize,
    texel: usize,
    rows: std::ops::Range<usize>,
    offset: [u32; 2],
) -> (ImageRegion, &[u8]) {
    let stride = width * texel;
    (
        ImageRegion {
            mip_level: 0,
            origin: [offset[0], offset[1] + rows.start as u32],
            extent: [width as u32, rows.len() as u32],
        },
        &data[rows.start * stride..rows.end * stride],
    )
}

pub(super) fn changed_rows<T: PartialEq>(
    a: &[T],
    b: &[T],
    width: usize,
) -> Option<std::ops::Range<usize>> {
    let mut rows = a.chunks_exact(width).zip(b.chunks_exact(width));
    let first = rows.position(|(x, y)| x != y)?;
    let end = rows
        .rposition(|(x, y)| x != y)
        .map_or(first + 1, |last| first + 2 + last);
    Some(first..end)
}

pub(super) fn fixed(owner: &ManagedImage) -> Result<MaterialTexture> {
    Ok(MaterialTexture::new(
        owner.snapshot().clone(),
        0..owner.snapshot().desc().mip_levels,
    )?)
}
pub fn color() -> ImageDesc {
    ImageDesc::rgba8_srgb(ROCK_SIZE as u32, ROCK_SIZE as u32)
}
impl Baked {
    fn tint(&self) -> ImageDesc {
        if self.apron_width > 0 {
            return ImageDesc::rgba8_srgb(self.apron_width as u32, self.apron_width as u32);
        }
        let [x, y] = self.cells.map(|n| n as u32 * 2);
        ImageDesc::rgba8_srgb(x, y)
    }
    fn mask(&self) -> ImageDesc {
        if self.apron_width > 0 {
            return ImageDesc::rgba8(self.apron_width as u32, self.apron_width as u32);
        }
        let [x, y] = self.cells.map(|n| (n * COVER_RATE) as u32);
        ImageDesc::rgba8(x, y)
    }
    fn reflected(&self) -> ImageDesc {
        let [x, y] = self.cells.map(|n| n as u32 * 2);
        ImageDesc::rgba16_float(x, y)
    }
    fn horizon_desc(&self) -> ImageDesc {
        self.reflected()
            .with_mip_levels(if self.reflection_window.is_some() {
                2
            } else {
                1
            })
    }
}
pub fn ravine_sky(moonlit: bool) -> Result<PreparedSky> {
    use crate::environment::sky::{Moon, Path, Phase};
    let mut sky = Sky::default();
    sky.sun.color = [1., 0.938, 0.855];
    // A small number of bright stars survive both the point-spread
    // filter and the moonlit sky. Keep the catalogue and point sizes.
    sky.stars.intensity = [0.00004, 0.065];
    sky.stars.power = 13.;
    if moonlit {
        // Authored one-day track, culminating over the stream at 21:30
        // (azimuth 5°, altitude 20°). The orbit is below the horizon by day.
        sky.moons.push(Moon {
            orbit: Some(Path {
                azimuth_deg: 26.546745,
                altitude_deg: 13.018261,
                axis: [0.08377948, -0.27563736, -0.9576038],
                period_days: 1.,
            }),
            phase_mode: Phase::Fixed,
            phase_offset: 0.5,
            // Ground-level beam, normal to the ray. At 20° elevation the
            // longer air column has already attenuated blue more than red.
            color: [1., 0.91, 0.78],
            full_moon_lux: 0.17,
            // Integrates to 0.170 lx with the procedural albedo at 0.52°.
            luminance: 5650.,
            ..Moon::default()
        });
    }
    Ok(sky.prepare()?)
}

fn stamp_response(relief: &mut [u8], ground: &Ground) {
    // The spare tile is never sampled by filtered cover UVs. Its top
    // two rows hold the active palette's physical response at mip zero.
    let byte = |x: f32| (x * 255.).round() as u8;
    for (i, m) in ground.habitat.palette.iter().enumerate() {
        let [lo, hi] = ((m.width_m * 4096.).round() as u16).to_le_bytes();
        let j = (2048 * 6144 + 4096 + i) * 4;
        relief[j..j + 4].copy_from_slice(&[lo, hi, byte(m.uptake), byte(m.capillary)]);
        let n = j + 6144 * 4;
        relief[n..n + 4].copy_from_slice(&[
            byte(m.darkening),
            byte(m.roughness_loss),
            byte(m.film * 0.5),
            byte(m.normal_scale * 0.5),
        ]);
    }
}
pub struct AtlasUpdate {
    replacements: Vec<(usize, ManagedImage)>,
    stone: Option<Texture>,
}
fn binding(slot: usize) -> (usize, &'static str) {
    match slot {
        0 => (SOIL, "soil"),
        1 => (SOIL, "soil_n"),
        2 => (SOIL, "gravel"),
        3 => (SOIL, "gravel_n"),
        4 => (SOIL, "relief"),
        5 => (BARK, "rock_n"),
        6 => (ROCK, "rock_n"),
        7 => (ROCK, "rock"),
        8 => (SHRUB, "leaves"),
        9 => (BARK, "rock"),
        10 => (TWIGS, "leaves"),
        11 => (SOIL, "sward"),
        12 => (SOIL, "sward_relief"),
        _ => unreachable!(),
    }
}
fn bind_atlas_image(
    m: &mut Materials,
    handles: [MaterialHandle; 5],
    outcrop: Option<MaterialHandle>,
    slot: usize,
    image: &ManagedImage,
) -> Result<()> {
    let (kind, key) = binding(slot);
    m.set_image(handles[kind], key, fixed(image)?)?;
    if let Some(rock) = outcrop
        && matches!(slot, 2..=4)
    {
        m.set_image(rock, key, fixed(image)?)?;
    }
    Ok(())
}
impl AtlasUpdate {
    pub fn bind(
        &self,
        m: &mut Materials,
        handles: [MaterialHandle; 5],
        outcrop: Option<MaterialHandle>,
    ) -> Result<()> {
        for (slot, image) in &self.replacements {
            bind_atlas_image(m, handles, outcrop, *slot, image)?;
        }
        Ok(())
    }
}
impl Maps {
    pub fn prepare_atlas(
        renderer: &mut WindowRenderer,
        root: &Path,
        ground: &Ground,
        base: bool,
        cover: bool,
        plants: bool,
    ) -> Result<AtlasUpdate> {
        let mut replacements = Vec::new();
        let mut load = |dir: &Path, name: &str, i| -> Result<()> {
            let mut texture =
                Texture::parse(name, std::fs::read(dir.join(format!("{name}.rgba")))?)?;
            if i == 12 {
                stamp_response(&mut texture.data, ground);
            }
            replacements.push((i, upload(renderer, texture.desc, &texture.data)?));
            Ok(())
        };
        if cover {
            let palette: crate::terrain::GroundPalette =
                serde_json::from_slice(&std::fs::read(root.join("palette.json"))?)?;
            if palette != ground.habitat.palette {
                return Err("recook the selected palette".into());
            }
            load(root, "sward", 11)?;
            load(root, "sward_relief", 12)?;
        }
        if plants {
            let names = crate::asset::terrain::plant_files(&ground.scene);
            for (i, name) in [(5, "wood_n"), (8, "leaves"), (9, "bark"), (10, "twigs")] {
                if names.contains(&format!("{name}.rgba")) {
                    load(&root.join("plants"), name, i)?;
                }
            }
        }
        let stone = if base {
            for (i, name) in [
                (0, "soil"),
                (1, "soil_n"),
                (2, "gravel"),
                (3, "gravel_n"),
                (4, "relief"),
                (6, "stone_n"),
                (7, "stone"),
            ] {
                load(root, name, i)?;
            }
            Some(Texture::parse(
                "stone",
                std::fs::read(root.join("stone.rgba"))?,
            )?)
        } else {
            None
        };
        Ok(AtlasUpdate {
            replacements,
            stone,
        })
    }
    pub fn restore_atlas(
        &self,
        m: &mut Materials,
        handles: [MaterialHandle; 5],
        outcrop: Option<MaterialHandle>,
    ) -> Result<()> {
        for i in 0..13 {
            bind_atlas_image(m, handles, outcrop, i, &self.fixed[i])?;
        }
        Ok(())
    }
    pub fn commit_atlas(&mut self, atlas: AtlasUpdate) {
        for (i, image) in atlas.replacements {
            self.fixed[i] = image
        }
        if let Some(stone) = atlas.stone {
            self.stone = stone;
        }
    }
    pub(super) fn load(
        renderer: &mut WindowRenderer,
        source: MaterialSource<'_>,
        ground: &Ground,
        materials: &mut Materials,
        (handles, outcrop, scenery): (&[MaterialHandle; 5], Option<MaterialHandle>, Scenery),
        (interactive, moonlit, plan): (bool, bool, Option<super::ground_pages::Plan>),
        (grass, woodland): (&meadow::Grass, Option<&WoodlandSource>),
    ) -> Result<Self> {
        let sky = ravine_sky(moonlit)?;
        let [w, h] = Atlas::EXTENT;
        let stars = ImageDesc::rgba8(w, h);
        let [w, h] = crate::rain::Rain::ATLAS;
        let drops = ImageDesc::rgba8(w, h);
        let lut = ImageDesc::rgba16_float(128, 128);
        let reflection = ImageDesc::rgba16_float(256, 128).with_mip_levels(5);
        let diffuse = ImageDesc::rgba16_float(64, 32);
        let package = source.maps.is_some() || !source.root.join("rock.rgba").exists();
        let read = |name: &str| -> Result<Texture> {
            let bytes = source.read(&format!("{name}.rgba"))?;
            Texture::parse(name, bytes)
        };
        let stone = read("stone")?;
        let mut baked = Baked::for_ground(ground, &stone)?;
        if scenery.fixed_tracks {
            baked.tracks(ground)?;
        }
        // Woodland scenes use immutable terrain. Keep the residency,
        // dimensions and all brush editing of the base level unchanged.
        if let (Some(area), Some(source)) = (ground.scene.stream, woodland) {
            baked.reflection_window =
                Some(source.reflectors(area, ground, baked.cells, &mut baked.horizon));
        }
        let names = [
            "soil",
            "soil_n",
            "gravel",
            "gravel_n",
            "relief",
            "wood_n",
            "stone_n",
            "rock",
            "leaves",
            "bark",
            "twigs",
            "sward",
            "sward_relief",
        ];
        let plant_keys = crate::asset::terrain::plant_files(&ground.scene);
        let mut sources = names
            .map(|name| {
                if package && name == "rock" {
                    read("stone")
                } else if package
                    && !plant_keys.contains(&format!("{name}.rgba"))
                    && !crate::asset::terrain::GROUND_MAPS
                        .contains(&format!("{name}.rgba").as_str())
                {
                    Ok(Texture {
                        desc: if name.ends_with("_n") {
                            ImageDesc::rgba8(1, 1)
                        } else {
                            ImageDesc::rgba8_srgb(1, 1)
                        },
                        data: vec![128, 128, 255, 255],
                    })
                } else {
                    read(name)
                }
            })
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        debug_assert!(names.ends_with(&["sward", "sward_relief"]));
        stamp_response(&mut sources.last_mut().unwrap().data, ground);
        // The final two maps are immutable generation inputs in the VT
        // variant. Upload both in strips and retain their usual indices,
        // without reserving a second pair for edits in the working set.
        let hybrid = plan.as_ref().is_some_and(|p| p.hybrid);
        let mut paged = plan.map(|plan| {
            let relief = sources.pop().unwrap();
            let color = sources.pop().unwrap();
            (plan, [color, relief])
        });
        let mut descs = vec![stars, drops, diffuse, reflection, lut];
        let decal_atlas = scenery.decals.map(|atlas| {
            let [w, h] = atlas.extent;
            let desc = ImageDesc::rgba8(w, h).with_mip_levels(atlas.levels);
            descs.push(desc);
            (desc, atlas.pixels)
        });
        let hills = scenery
            .surround
            .zip(ground.scene.surround.as_ref())
            .map(|(h, r)| {
                let desc = surround::desc();
                descs.push(desc);
                (h, desc, r.tint)
            });
        let stones = scenery.bed.map(|h| {
            let colour = swatches::gravel_desc();
            descs.push(colour);
            (h, colour)
        });
        let litter = scenery.litter.map(|h| {
            let pair = trail::descs();
            descs.extend(pair);
            (h, pair)
        });
        let swatches = scenery.structures.map(|h| {
            let [colour, normal] = joinery::descs(&ground.scene.blocks);
            descs.extend([colour, normal]);
            (h, colour, normal)
        });
        // Streamed masks have their own fixed pool. Do not also reserve the
        // full-world pair, or an edit replacement for an immutable terrain.
        let compact = paged
            .as_ref()
            .is_some_and(|(plan, _)| plan.streams_inputs());
        if compact {
            if let Some(atlas) = &ground.atlas {
                baked.apron_width = super::ground_pages::apron_width(atlas.source());
            }
            descs.extend([
                baked.tint(),
                baked.mask(),
                baked.horizon_desc(),
                baked.reflected(),
            ]);
        } else {
            for _ in 0..2 {
                descs.extend([
                    baked.tint(),
                    baked.mask(),
                    baked.mask(),
                    baked.mask(),
                    baked.horizon_desc(),
                    baked.reflected(),
                ]);
            }
        }
        if hybrid {
            descs.push(baked.site_layout(2).0);
            if ground.scene.meadow.is_some() {
                descs.push(baked.site_layout(3).0);
            }
        } else if interactive || ground.scene.meadow.is_some() {
            descs.extend([baked.site_layout(2).0; 2]);
        }
        if interactive {
            descs.extend([ImageDesc::rgba8(1024, 1024); 2]);
        }
        descs.extend(sources.iter().map(|s| s.desc));
        if interactive {
            descs.extend(
                Minerals::descriptions(crate::terrain::RockMaterial::GRANITE_EDGE).repeat(2),
            );
        } else if let Some(field) = ground.rocks.as_deref().filter(|r| r.mineral_surface) {
            descs.extend(Minerals::descriptions(field.library.material.edge));
        }
        if interactive {
            descs.extend(sources.iter().map(|s| s.desc));
            for (name, side) in [
                ("bark", 512),
                ("twigs", 1024),
                ("leaves", 1024),
                ("wood_n", 1024),
            ] {
                if !plant_keys.contains(&format!("{name}.rgba")) {
                    let desc = if name == "wood_n" {
                        ImageDesc::rgba8(side, side)
                    } else {
                        ImageDesc::rgba8_srgb(side, side)
                    };
                    descs.extend([desc.with_mip_levels(side.ilog2() + 1); 2]);
                }
            }
        }
        if renderer
            .replace_asset_reservations("terrain", &[], &descs, &[Default::default()])?
            .is_pending()
        {
            return Err("terrain requires an idle renderer".into());
        }
        let atlas = upload(renderer, stars, &sky.atlas().0)?;
        let drops = upload(renderer, drops, &crate::rain::Rain::atlas())?;
        let mut images = Vec::new();
        // Reuse the stand's CPU bark scan for unsawn timber. A package
        // with no trees can have just the 1x1 fallback at this slot.
        let mut bark = None;
        for (name, src) in names.into_iter().zip(sources) {
            images.push(upload(renderer, src.desc, &src.data)?);
            if name == "bark" && src.desc.width > 1 {
                bark = Some(src);
            }
        }
        let mut field = meadow::Field::default();
        field.update(
            ground.surface(),
            &baked,
            grass,
            meadow::PlacementUpdate::Full,
        )?;
        field.upload(renderer, ground.surface(), &descs)?;
        if compact {
            baked.pack_static_site();
        }
        let tiled = if let Some((plan, _)) = &mut paged {
            plan.prepare_inputs(ground, &mut baked)?
        } else {
            None
        };
        let mut surface = baked.upload(renderer, field, hybrid, tiled)?;
        if paged.is_some() {
            // The immutable path has no staging edits. Retain only the
            // overview weights and dimensions needed by the swatches.
            let b = &mut surface.baked;
            b.apron = Vec::new();
            b.color = Vec::new();
            b.cover = Vec::new();
            b.chart = Vec::new();
            b.horizon = Vec::new();
            b.bank = Vec::new();
            b.sites = Vec::new();
            b.variation = Default::default();
        }

        let pages = if let Some((plan, inputs)) = paged {
            let (pages, registered) =
                plan.load(renderer, inputs, &surface.images[2], &surface.images[3])?;
            images.extend(registered);
            Some(pages)
        } else {
            None
        };
        let tex = |name: &str| {
            let i = names
                .iter()
                .position(|&key| key == name)
                .expect("lab texture");
            fixed(&images[i])
        };
        let mut soil = vec![
            ("soil", tex("soil")?),
            ("soil_n", tex("soil_n")?),
            ("gravel", tex("gravel")?),
            ("gravel_n", tex("gravel_n")?),
            ("relief", tex("relief")?),
            ("tint", fixed(&surface.images[0])?),
            ("cover", fixed(&surface.images[1])?),
            (
                "water",
                MaterialTexture::frame_rgba8(ground.pools.map().dimensions().map(|n| n as u32))?,
            ),
        ];
        if hybrid {
            soil.push(("habitat_extra_packed", fixed(&surface.images[3])?));
        } else if !compact {
            soil.extend([
                ("habitat", fixed(&surface.images[2])?),
                ("habitat_extra", fixed(&surface.images[3])?),
            ]);
        }
        if let Some(pages) = &pages {
            soil.push(("habitat_pages", pages.material()?));
        }
        if hybrid || pages.is_none() {
            soil.extend([
                ("sward", tex("sward")?),
                ("sward_relief", tex("sward_relief")?),
            ]);
        }
        let projection = decal_atlas
            .map(|(desc, pixels)| upload(renderer, desc, &pixels))
            .transpose()?;
        let mut bind = |handle, mask: u8, maps: &mut Vec<(&str, MaterialTexture)>| -> Result<()> {
            if let Some(atlas) = &projection {
                maps.push((ir::decal::ATLAS, fixed(atlas)?));
            }
            materials.bind_pbr(handle, maps)?;
            if projection.is_some() {
                materials.set_parameter(
                    handle,
                    ir::Scope::Instance,
                    ir::decal::RECEIVER,
                    &[f32::from(mask)],
                )?;
            }
            Ok(())
        };
        bind(handles[SOIL], decals::SOIL, &mut soil)?;
        let minerals = Minerals::prepare(renderer, ground)?;
        if let Some(handle) = outcrop {
            let layers = minerals.images(&images);
            bind(
                handle,
                decals::ROCK,
                &mut vec![
                    ("mineral", fixed(&layers[0])?),
                    ("fracture", fixed(&layers[1])?),
                    ("stain", fixed(&layers[2])?),
                    ("gravel", tex("gravel")?),
                    ("gravel_n", tex("gravel_n")?),
                    ("relief", tex("relief")?),
                ],
            )?;
        }
        let boards = if let Some((handle, colour, normal)) = swatches {
            let blocks = &ground.scene.blocks;
            let scan = blocks
                .iter()
                .any(|b| b.finish.timber_profile().is_some())
                .then(|| read("woodgrain"))
                .transpose()?;
            let [texels, relief] = joinery::texels(blocks, scan.as_ref(), bark.as_ref(), &stone);
            let rgb = upload(renderer, colour, &texels)?;
            let grain = upload(renderer, normal, &relief)?;
            bind(
                handle,
                decals::STRUCTURES,
                &mut vec![("timber", fixed(&rgb)?), ("fibre", fixed(&grain)?)],
            )?;
            Some([rgb, grain])
        } else {
            None
        };
        materials.bind_pbr(
            handles[ROCK],
            &[("rock", tex("rock")?), ("rock_n", tex("stone_n")?)],
        )?;
        materials.bind_pbr(handles[SHRUB], &[("leaves", tex("leaves")?)])?;
        materials.bind_pbr(
            handles[BARK],
            &[("rock", tex("bark")?), ("rock_n", tex("wood_n")?)],
        )?;
        materials.bind_pbr(handles[TWIGS], &[("leaves", tex("twigs")?)])?;
        let pebble_normal = tex("stone_n")?;
        if let Some((handle, desc, tint)) = hills {
            let rgb = upload(renderer, desc, &surround::cover(tint))?;
            materials.bind_pbr(
                handle,
                &[("rock", fixed(&rgb)?), ("rock_n", tex("stone_n")?)],
            )?;
            images.push(rgb);
        }
        if let Some((handle, colour)) = stones {
            let rgb = upload(renderer, colour, &swatches::gravel())?;
            materials.bind_pbr(handle, &[("rock", fixed(&rgb)?), ("rock_n", pebble_normal)])?;
            images.push(rgb);
        }
        if let Some((handle, [colour, relief])) = litter {
            let [skin, bumps] = trail::atlas();
            let rgb = upload(renderer, colour, &skin)?;
            let grain = upload(renderer, relief, &bumps)?;
            materials.bind_pbr(handle, &[("skin", fixed(&rgb)?), ("grain", fixed(&grain)?)])?;
            images.extend([rgb, grain]);
        }
        images.extend(boards.into_iter().flatten());
        images.extend(projection);
        let mut hdr = |name, desc| -> Result<_> {
            let tex = upload(renderer, desc, &source.read(&format!("{name}.hdr16"))?)?;
            let image = tex.snapshot().clone();
            images.push(tex);
            Ok(image)
        };
        let ibl = EnvironmentMaps {
            irradiance: hdr("irradiance", diffuse)?,
            reflection: hdr("specular", reflection)?,
            brdf_lut: hdr("brdf", lut)?,
            nits_per_unit: 1.,
            yaw_radians: 0.,
            max_prefilter_lod: 4,
        };
        Ok(Self {
            pages,
            sky,
            grid: ground.detail.base().grid(),
            atlas,
            drops,
            ibl,
            fixed: images,
            minerals,
            reservations: descs,
            stone,
            surface,
        })
    }
    /// Copy the immutable versions on the GPU and transfer just the dirty
    /// rows. Retain the old registrations through the durable edit.
    pub fn repaint(
        &mut self,
        renderer: &mut WindowRenderer,
        (old, ground, grass): (&Ground, &Ground, &meadow::Grass),
        delta: &TerrainChangeSet,
        materials: &mut Materials,
        handles: &[MaterialHandle; 5],
        publish: impl FnOnce(&mut WindowRenderer) -> Result<()>,
    ) -> Result<()> {
        if self.pages.is_some() {
            return Err("ground VT requires an immutable terrain window".into());
        }
        // Only the CPU staging pixels are writable during preparation.
        // The old registrations remain owned and bound until all uploads finish.
        let result = (|| -> Result<_> {
            let b = &mut self.surface.baked;
            let [w, h] = b.cells;
            // Each changed vertex participates in the cells above and below
            // it. Reflection rows increase with Z, material rows decrease.
            let cells = changed_rows(&b.sites, &ground.habitat.sites, w + 1)
                .map(|r| r.start.saturating_sub(1)..r.end.min(h));
            b.fill_cells(
                &ground.habitat,
                &ground.detail,
                &self.stone,
                Some(delta),
                Update::Cover,
                ground.pools.river(),
            )?;
            let mut field = self.surface.field.clone();
            field.update(
                ground.surface(),
                b,
                grass,
                meadow::PlacementUpdate::Cover(old),
            )?;
            field.repaint(renderer, ground, &self.surface.field, &self.reservations)?;
            let [cw, ch] = [w, h].map(|n| n * COVER_RATE);
            let mut patches = Vec::with_capacity(2);
            let cover = if let Some(r) = cells {
                let rows = (h - r.end) * COVER_RATE..(h - r.start) * COVER_RATE;
                let habitat = strip(&b.habitat, cw, 4, rows.clone(), [0; 2]);
                let mask = transfer(renderer, |r| {
                    r.patch_texture("terrain", &self.surface.images[2], &[habitat])
                })?;
                let reflected = strip(
                    b.horizon.as_flattened(),
                    2 * w,
                    8,
                    2 * r.start..2 * r.end,
                    [0; 2],
                );
                let horizon = transfer(renderer, |r| {
                    r.patch_texture("terrain", &self.surface.horizon, &[reflected])
                })?;
                patches.push(strip(&b.extra, cw, 4, rows, [0; 2]));
                materials.set_image(handles[SOIL], "habitat", fixed(&mask)?)?;
                Some((mask, horizon))
            } else {
                None
            };
            if let Some(rows) = changed_rows(&self.surface.field.far, &field.far, cw * 4) {
                let offset = if ch <= 8192 {
                    [0, ch as u32]
                } else {
                    [cw as u32, 0]
                };
                patches.push(strip(&field.far, cw, 4, rows, offset));
            }
            let extra = if patches.is_empty() {
                None
            } else {
                let tex = transfer(renderer, |r| {
                    r.patch_texture("terrain", &self.surface.images[3], &patches)
                })?;
                materials.set_image(handles[SOIL], "habitat_extra", fixed(&tex)?)?;
                Some(tex)
            };
            publish(renderer)?;
            Ok((cover, extra, field))
        })();
        match result {
            Ok((cover, extra, field)) => {
                self.surface.field = field;
                if let Some((mask, horizon)) = cover {
                    self.surface.images[2] = Arc::new(mask);
                    self.surface.horizon = Arc::new(horizon);
                }
                if let Some(extra) = extra {
                    self.surface.images[3] = Arc::new(extra);
                }
                Ok(())
            }
            Err(e) => {
                self.surface.bind(materials, handles)?;
                self.surface
                    .baked
                    .fill(&old.habitat, &old.detail, &self.stone, Some(delta))?;
                Err(e)
            }
        }
    }
    /// Expensive offline diagnostic. Compare incremental placement, including
    /// the distant footprint, to a full rebuild without the camera history.
    pub fn verify_meadow(&self, ground: &Ground, grass: &meadow::Grass) -> Result<()> {
        let baseline;
        let baked = if self.pages.is_some() {
            baseline = Baked::for_ground(ground, &self.stone)?;
            &baseline
        } else {
            &self.surface.baked
        };
        let mut fresh = meadow::Field::default();
        fresh.update(
            ground.surface(),
            baked,
            grass,
            meadow::PlacementUpdate::Full,
        )?;
        self.surface.field.compare(&fresh)
    }
    pub fn swatches(&self) -> &ManagedImage {
        &self.fixed[11]
    }
    pub fn composition(&self, p: [f32; 2]) -> [u8; 5] {
        // Streamed terrain retains only the overview for CPU swatches.
        let full = self.surface.baked.cells.map(|n| n * COVER_RATE);
        let step = (full[0] * full[1] * 4 / self.surface.baked.habitat.len()).isqrt();
        let [cw, ch] = full.map(|n| n / step);
        let [x, z] = self
            .grid
            .lattice(p)
            .map(|v| (v * COVER_RATE as f32) as usize / step);
        let (x, z) = (x.min(cw - 1), z.min(ch - 1));
        let i = ((ch - 1 - z) * cw + x) * 4;
        std::array::from_fn(|k| {
            let w = if k == 4 {
                self.surface.baked.extra[i]
            } else {
                self.surface.baked.habitat[i + k]
            };
            ((w as u16 * 100 + 127) / 255) as u8
        })
    }
    pub(super) fn reflection_window(&self) -> Option<[f32; 3]> {
        self.surface.baked.reflection_window
    }
    pub fn bank(&self) -> sashiko_renderer_pbr::passes::water::WaterBank<'_> {
        sashiko_renderer_pbr::passes::water::WaterBank {
            chart: self.surface.chart.snapshot(),
            relief: self.fixed[4].snapshot(),
            uv_scale: [1.25, -1.25],
            amplitude_m: 0.014,
        }
    }
    /// Keep both the CPU source for incremental bakes and the GPU images
    /// unchanged until the complete incoming scene is ready.
    pub fn prepare(
        &self,
        renderer: &mut WindowRenderer,
        surfaces: (&Ground, TerrainSurface<'_>),
        changes: &TerrainChangeSet,
        atlas: Option<&AtlasUpdate>,
        grass: &meadow::Grass,
        refresh: bool,
    ) -> Result<SurfaceMaps> {
        if self.pages.is_some() {
            return Err("ground VT requires an immutable terrain window".into());
        }
        let (before, surface) = surfaces;
        // The packed bed depends only on the detail triangles. Build it
        // alongside the chart when an existing meadow will need it again.
        let (baked, mut field, table) = std::thread::scope(|scope| -> Result<_> {
            let table = if !refresh && !self.surface.field.is_empty() {
                Some(
                    std::thread::Builder::new()
                        .name("terrain-bed-table".into())
                        .spawn_scoped(scope, move || {
                            meadow::Field::bed_table(surface).map_err(|e| e.to_string())
                        })?,
                )
            } else {
                None
            };
            let mut baked = self.surface.baked.clone();
            let mask;
            let update = if atlas.is_none() && !refresh {
                mask = baked.update_surface(&before.detail, surface, &self.stone, changes)?;
                meadow::PlacementUpdate::Cells(&mask)
            } else {
                let before = baked.prepare_apron(surface);
                baked.fill_cells(
                    surface.habitat,
                    surface.detail,
                    atlas.and_then(|a| a.stone.as_ref()).unwrap_or(&self.stone),
                    (before == baked.apron).then_some(changes),
                    Update::Tiles,
                    surface.river,
                )?;
                meadow::PlacementUpdate::Full
            };
            let mut field = self.surface.field.clone();
            field.update(surface, &baked, grass, update)?;
            let table = match table {
                Some(t) => Some(
                    t.join()
                        .map_err(|_| "terrain bed table worker panicked")??,
                ),
                None => None,
            };
            Ok((baked, field, table))
        })?;
        if let Some(t) = table.filter(|_| !field.is_empty()) {
            field.upload_table(renderer, t, &self.reservations)?;
        } else {
            field.upload(renderer, surface, &self.reservations)?;
        }
        baked.replace(renderer, field, &self.surface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::GridSpec;

    #[test]
    fn mineral_contrast_is_continuous_across_negative_and_positive_cells() {
        for edge in -8..=8 {
            let x = edge as f32;
            for step in [-0.001, 0.001] {
                assert!((noise(x, -1.25) - noise(x + step, -1.25)).abs() < 0.0001);
                assert!((noise(-2.75, x) - noise(-2.75, x + step)).abs() < 0.0001);
            }
        }
        // A repeated photograph must not also repeat the site's tint.
        let t = mineral_tint(-8., -4., 0.);
        assert_ne!(t, mineral_tint(-8., -3.2, 0.));
        assert_ne!(t, mineral_tint(-7.2, -4., 0.));
    }

    #[test]
    fn packed_ground_planes_follow_the_sampling_axis() -> Result<()> {
        for height in [2, 2300] {
            let mut baked = Baked::new(
                GridSpec {
                    origin: [0, 0],
                    spacing_mm: 250,
                    tile_cells: 1,
                    tiles: [1, height],
                }
                .try_into()?,
            )?;
            baked.extra.fill(1);
            baked.habitat.fill(2);
            let grass = vec![3; baked.extra.len()];
            for (hybrid, far, expected) in [
                (true, &[][..], &[1, 2][..]),
                (true, &grass[..], &[1, 2, 3][..]),
                (false, &grass[..], &[1, 3][..]),
            ] {
                let (desc, pitch) = baked.site_layout(expected.len());
                let pixels = baked.pack_site(pitch, hybrid, far);
                let w = COVER_RATE;
                let h = usize::from(height) * COVER_RATE;
                let stride = desc.width as usize;
                assert_eq!(pixels.len(), stride * desc.height as usize * 4);
                assert_eq!(stride == w, height == 2);
                for (i, &value) in expected.iter().enumerate() {
                    let offset = if stride == w { i * h * w } else { i * w };
                    for y in 0..h {
                        let start = 4 * (offset + y * stride);
                        assert!(pixels[start..start + 4 * w].iter().all(|&x| x == value));
                    }
                }
            }
        }
        Ok(())
    }
}
