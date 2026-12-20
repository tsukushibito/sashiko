use super::*;
use crate::environment::sky::{Atlas, PreparedSky, Sky};
use geometry::*;
use sashiko_renderer::{
    core::{graph::ImageDesc, runtime::ManagedImage},
    material::{MaterialHandle, MaterialTexture},
    pipeline::{AssetPreparation, EnvironmentMaps},
};
use std::time::Instant;

pub const ROCK_SIZE: usize = 1024;
const COVER_RATE: usize = 4;
const COVER_SIZE: usize = 512 * COVER_RATE;
pub const WATER_SIZE: u32 = 128;

pub struct MaterialSource<'a> {
    pub root: &'a Path,
    pub maps: Option<(
        &'a crate::asset::ObjectStore,
        &'a super::super::TerrainAsset,
    )>,
}
impl MaterialSource<'_> {
    fn read(&self, key: &str) -> Result<Vec<u8>> {
        if let Some((store, asset)) = self.maps {
            Ok(store
                .load(asset.maps.get(key).ok_or("missing ground texture")?)?
                .to_vec())
        } else {
            Ok(std::fs::read(self.root.join(key))?)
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
    fn sample(&self, u: f32, v: f32) -> [f32; 3] {
        let at = |a: f32| ((a * (1024. / 6.5)).floor() as i32 & 1023) as usize;
        let i = 4 * (at(u) + 1024 * at(v));
        std::array::from_fn(|k| self.data[i + k] as f32)
    }
}

#[derive(Clone)]
pub struct Baked {
    pub color: Vec<u8>,
    pub cover: Vec<u8>,
    // Preserve the matching offscreen terrain and grain coordinates. A
    // local brush edit need not query every triangle in the watershed.
    pub horizon: Vec<[u8; 8]>,
    pub chart: Vec<[u8; 8]>,
    pub variation: std::sync::Arc<[i8]>,
    pub bank: Vec<f32>,
    pub sites: Vec<crate::terrain::GroundCover>,
    pub habitat: Vec<u8>,
    pub extra: Vec<u8>,
}

// Cache broad and small patches in the fixed lab chart. They never depend
// on the tile or camera, and are shared by every edit and undo.
fn patches() -> Vec<i8> {
    let value = |x: u32, y: u32| {
        let mut n = x.wrapping_mul(0x237b_f2a5) ^ y.wrapping_mul(0x8235_db87);
        n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
        n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
        ((n ^ (n >> 16)) as i32) as f32 / i32::MAX as f32
    };
    let smooth = |x: f32| x * x * (3. - 2. * x);
    let noise = |x: f32, y: f32| {
        let (i, j) = (x as u32, y as u32);
        let (u, v) = (smooth(x.fract()), smooth(y.fract()));
        let row = |j| value(i, j) * (1. - u) + value(i + 1, j) * u;
        row(j) * (1. - v) + row(j + 1) * v
    };
    (0..COVER_SIZE * COVER_SIZE)
        .map(|i| {
            let x = (i % COVER_SIZE) as f32;
            let y = (i / COVER_SIZE) as f32;
            (47. * noise(x / 27., y / 33.)
                + 55. * noise(x / 5.1, y / 7.3)
                + 25. * noise(x / 1.6, y / 1.8)) as i8
        })
        .collect()
}
impl Default for Baked {
    fn default() -> Self {
        Self::new()
    }
}
impl Baked {
    pub fn new() -> Self {
        Self {
            color: vec![0; ROCK_SIZE * ROCK_SIZE * 4],
            cover: vec![0; COVER_SIZE * COVER_SIZE * 4],
            horizon: vec![[0; 8]; ROCK_SIZE * ROCK_SIZE],
            chart: vec![[0; 8]; ROCK_SIZE * ROCK_SIZE],
            variation: patches().into(),
            bank: Vec::new(),
            sites: Vec::new(),
            habitat: vec![0; COVER_SIZE * COVER_SIZE * 4],
            extra: vec![0; COVER_SIZE * COVER_SIZE * 4],
        }
    }
    pub fn fill(
        &mut self,
        site: &super::super::Habitat,
        detail: &TerrainDetail,
        map: &Texture,
        changes: Option<&TerrainChangeSet>,
    ) -> Result<()> {
        self.fill_cells(site, detail, map, changes, false)
    }
    fn fill_cells(
        &mut self,
        site: &super::super::Habitat,
        detail: &TerrainDetail,
        map: &Texture,
        changes: Option<&TerrainChangeSet>,
        cover_only: bool,
    ) -> Result<()> {
        let ground = detail.base();
        let grid = ground.grid();
        let bank = &site.bank;
        let sites = &site.sites;
        let river = detail.river();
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
                    if cover_only {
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
                            let pixel = (COVER_SIZE - 1 - j * COVER_RATE - y1) * COVER_SIZE
                                + i * COVER_RATE
                                + x1;
                            let m = self.variation[pixel] as f32 / 127.;
                            let gravel = weight(3);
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
                            let x = x + u * 0.5;
                            let z = z + v * 0.5;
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
                            let index = 4 * ((ROCK_SIZE - 1 - 2 * j - y1) * ROCK_SIZE + 2 * i + x1);
                            // Low-frequency colour belongs to the site, not the
                            // repeating photo. Leave mineral deposits on the bank.
                            let pixel = (COVER_SIZE - 1 - j * COVER_RATE - 2 * y1) * COVER_SIZE
                                + i * COVER_RATE
                                + 2 * x1;
                            let m = self.variation[pixel] as f32 / 127.;
                            let value = 224. + 36. * m;
                            let rock = (b.material[0] as f32 + c.material[0] as f32) / 510.;
                            for k in 0..3 {
                                let wall = (ax * px[k] + ay * py[k] + az * pz[k]) / (ax + ay + az);
                                let lowland = value;
                                let mineral = (wall * [1.9, 2.0, 2.3][k]).min(255.);
                                self.color[index + k] =
                                    ((1. - rock) * lowland + rock * mineral) as u8;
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
        let g = ground.base().grid();
        let [x, z] = g.world([0, 0]);
        let [u, v] = [i, j].map(|k| (k as f32 + 0.5) * g.spacing() * 0.5);
        let p = [x + u, z + v];
        let y = ground.height(p).ok_or("missing reflected terrain height")?;
        let base = 4 * ((ROCK_SIZE - 1 - j) * ROCK_SIZE + i);
        let pixel = 4 * ((COVER_SIZE - 1 - 2 * j) * COVER_SIZE + 2 * i);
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
        let index = j * ROCK_SIZE + i;
        self.horizon[index] = WaterSurface::land_texel(rgb, y);
        let [u, v] = grain_chart(Vec3::new(p[0], y, p[1]));
        let compaction = self.cover[pixel + 1] as f32 / 255.;
        let retention = 1. - 0.34 * f - 0.09 * compaction;
        self.chart[index] =
            WaterSurface::land_texel([u - p[0] * 1.25, v + p[1] * 1.25, f], retention);
        Ok(())
    }

    fn upload(self, renderer: &mut WindowRenderer) -> Result<SurfaceMaps> {
        Ok(SurfaceMaps {
            images: [
                upload(renderer, color(), &self.color)?,
                upload(renderer, cover(), &self.cover)?,
                upload(renderer, cover(), &self.habitat)?,
                upload(renderer, cover(), &self.extra)?,
            ],
            horizon: upload(renderer, horizon(), self.horizon.as_flattened())?,
            chart: upload(renderer, horizon(), self.chart.as_flattened())?,
            baked: self,
        })
    }
}

pub struct Maps {
    pub sky: PreparedSky,
    grid: crate::terrain::TerrainGrid,
    pub atlas: ManagedImage,
    pub drops: ManagedImage,
    pub ibl: EnvironmentMaps,
    fixed: Vec<ManagedImage>,
    stone: Texture,
    pub surface: SurfaceMaps,
}

pub struct SurfaceMaps {
    baked: Baked,
    images: [ManagedImage; 4],
    pub horizon: ManagedImage,
    pub chart: ManagedImage,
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
    let start = Instant::now();
    // A paint can arrive with both presentation slots still occupied.
    // Poll only a retryable submission. Never resubmit an accepted upload.
    let (ticket, image) = loop {
        match renderer.upload_texture("terrain", desc, bytes) {
            Ok(v) => break v,
            Err(e)
                if start.elapsed() < WAIT
                    && e.capacity().is_some_and(|c| {
                        c.recovery() == sashiko_renderer::CapacityRecovery::Poll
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

fn fixed(owner: &ManagedImage) -> Result<MaterialTexture> {
    Ok(MaterialTexture::new(
        owner.snapshot().clone(),
        0..owner.snapshot().desc().mip_levels,
    )?)
}
pub fn color() -> ImageDesc {
    ImageDesc::rgba8_srgb(ROCK_SIZE as u32, ROCK_SIZE as u32)
}
fn cover() -> ImageDesc {
    ImageDesc::rgba8(COVER_SIZE as u32, COVER_SIZE as u32)
}

fn horizon() -> ImageDesc {
    ImageDesc::rgba16_float(ROCK_SIZE as u32, ROCK_SIZE as u32)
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
pub struct AtlasUpdate([ManagedImage; 2]);
impl AtlasUpdate {
    pub fn bind(&self, m: &mut Materials, h: MaterialHandle) -> Result<()> {
        m.set_image(h, "sward", fixed(&self.0[0])?)?;
        m.set_image(h, "sward_relief", fixed(&self.0[1])?)?;
        Ok(())
    }
}
impl Maps {
    pub fn prepare_atlas(
        renderer: &mut WindowRenderer,
        root: &Path,
        ground: &Ground,
    ) -> Result<AtlasUpdate> {
        let palette: crate::terrain::GroundPalette =
            serde_json::from_slice(&std::fs::read(root.join("palette.json"))?)?;
        if palette != ground.habitat.palette {
            return Err("recook the selected palette before loading its atlas".into());
        }
        let read =
            |name: &str| Texture::parse(name, std::fs::read(root.join(format!("{name}.rgba")))?);
        let c = read("sward")?;
        let mut h = read("sward_relief")?;
        stamp_response(&mut h.data, ground);
        Ok(AtlasUpdate([
            upload(renderer, c.desc, &c.data)?,
            upload(renderer, h.desc, &h.data)?,
        ]))
    }
    pub fn restore_atlas(&self, m: &mut Materials, h: MaterialHandle) -> Result<()> {
        m.set_image(h, "sward", fixed(&self.fixed[11])?)?;
        m.set_image(h, "sward_relief", fixed(&self.fixed[12])?)?;
        Ok(())
    }
    pub fn commit_atlas(&mut self, atlas: AtlasUpdate) {
        [self.fixed[11], self.fixed[12]] = atlas.0;
    }

    pub fn load(
        renderer: &mut WindowRenderer,
        source: MaterialSource<'_>,
        ground: &Ground,
        materials: &mut Materials,
        handles: &[MaterialHandle; 5],
        interactive: bool,
        moonlit: bool,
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
        let mut baked = Baked::new();
        baked.fill(&ground.habitat, &ground.detail, &stone, None)?;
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
        let mut sources = names
            .map(|name| {
                if package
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
        let relief = &mut sources[names.iter().position(|&n| n == "sward_relief").unwrap()].data;
        stamp_response(relief, ground);
        // Both the active and one incoming version of the four baked maps.
        let mut descs = vec![
            stars,
            drops,
            diffuse,
            reflection,
            lut,
            color(),
            cover(),
            cover(),
            cover(),
            horizon(),
            horizon(),
            color(),
            cover(),
            cover(),
            cover(),
            horizon(),
            horizon(),
        ];
        if interactive {
            descs.extend([ImageDesc::rgba8(1024, 1024); 2]);
        }
        descs.extend(sources.iter().map(|s| s.desc));
        if interactive {
            descs.extend([sources[11].desc, sources[12].desc]);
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
        for src in sources {
            images.push(upload(renderer, src.desc, &src.data)?);
        }
        let surface = baked.upload(renderer)?;
        let frame = |n| MaterialTexture::frame_rgba8([n; 2]);
        let tex = |name: &str| {
            let i = names
                .iter()
                .position(|&key| key == name)
                .expect("lab texture");
            fixed(&images[i])
        };
        materials.bind_pbr(
            handles[SOIL],
            &[
                ("soil", tex("soil")?),
                ("soil_n", tex("soil_n")?),
                ("gravel", tex("gravel")?),
                ("gravel_n", tex("gravel_n")?),
                ("relief", tex("relief")?),
                ("tint", fixed(&surface.images[0])?),
                ("cover", fixed(&surface.images[1])?),
                ("water", frame(WATER_SIZE)?),
                ("habitat", fixed(&surface.images[2])?),
                ("habitat_extra", fixed(&surface.images[3])?),
                ("sward", tex("sward")?),
                ("sward_relief", tex("sward_relief")?),
            ],
        )?;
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
            sky,
            grid: ground.detail.base().grid(),
            atlas,
            drops,
            ibl,
            fixed: images,
            stone,
            surface,
        })
    }
    /// Only the two distribution maps and offscreen diffuse response
    /// change. Retain the old registrations through the durable edit.
    pub fn repaint(
        &mut self,
        renderer: &mut WindowRenderer,
        (old, ground): (&Ground, &Ground),
        delta: &TerrainChangeSet,
        materials: &mut Materials,
        handles: &[MaterialHandle; 5],
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        // Only the CPU staging pixels are writable during preparation.
        // The old registrations remain owned and bound until all uploads finish.
        let result = (|| -> Result<_> {
            let b = &mut self.surface.baked;
            b.fill_cells(
                &ground.habitat,
                &ground.detail,
                &self.stone,
                Some(delta),
                true,
            )?;
            let mask = upload(renderer, cover(), &b.habitat)?;
            let extra = upload(renderer, cover(), &b.extra)?;
            let horizon = upload(renderer, horizon(), b.horizon.as_flattened())?;
            materials.set_image(handles[SOIL], "habitat", fixed(&mask)?)?;
            materials.set_image(handles[SOIL], "habitat_extra", fixed(&extra)?)?;
            publish()?;
            Ok((mask, extra, horizon))
        })();
        match result {
            Ok((mask, extra, horizon)) => {
                self.surface.images[2] = mask;
                self.surface.images[3] = extra;
                self.surface.horizon = horizon;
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
    pub fn swatches(&self) -> &ManagedImage {
        &self.fixed[11]
    }
    pub fn composition(&self, p: [f32; 2]) -> [u8; 5] {
        let [x, z] = self
            .grid
            .lattice(p)
            .map(|v| ((v * COVER_RATE as f32) as usize).min(COVER_SIZE - 1));
        let i = ((COVER_SIZE - 1 - z) * COVER_SIZE + x) * 4;
        std::array::from_fn(|k| {
            let w = if k == 4 {
                self.surface.baked.extra[i]
            } else {
                self.surface.baked.habitat[i + k]
            };
            ((w as u16 * 100 + 127) / 255) as u8
        })
    }
    pub fn bank(&self) -> sashiko_renderer::passes::water::WaterBank<'_> {
        sashiko_renderer::passes::water::WaterBank {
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
        surface: &Ground,
        changes: &TerrainChangeSet,
    ) -> Result<SurfaceMaps> {
        let mut baked = self.surface.baked.clone();
        baked.fill(
            &surface.habitat,
            &surface.detail,
            &self.stone,
            Some(changes),
        )?;
        baked.upload(renderer)
    }
}
