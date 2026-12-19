use super::*;
use geometry::*;
use sashiko::environment::sky::{Atlas, PreparedSky, Sky};
use sashiko_renderer::{
    core::{graph::ImageDesc, runtime::ManagedImage},
    material::{MaterialHandle, MaterialTexture},
    pipeline::{AssetPreparation, EnvironmentMaps},
};
use std::time::Instant;

const ROCK_SIZE: usize = 1024;
const COVER_RATE: usize = 4;
const COVER_SIZE: usize = 512 * COVER_RATE;
pub(super) const WATER_SIZE: u32 = 128;

struct Texture {
    desc: ImageDesc,
    data: Vec<u8>,
}
impl Texture {
    fn read(root: &Path, name: &str) -> Result<Self> {
        let mut data = std::fs::read(root.join(format!("{name}.rgba")))?;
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
struct Baked {
    color: Vec<u8>,
    cover: Vec<u8>,
    // Preserve the matching offscreen terrain and grain coordinates. A
    // local brush edit need not query every triangle in the watershed.
    horizon: Vec<[u8; 8]>,
    chart: Vec<[u8; 8]>,
    variation: std::sync::Arc<[i8]>,
    bank: Vec<f32>,
    sites: Vec<sashiko::terrain::GroundCover>,
    habitat: Vec<u8>,
    extra: Vec<u8>,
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
impl Baked {
    fn new() -> Self {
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
    fn fill(
        &mut self,
        site: &lab::Habitat,
        detail: &TerrainDetail,
        map: &Texture,
        changes: Option<&TerrainChangeSet>,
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
                            self.landscape(detail, 2 * i + x1, 2 * j + y1)?;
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
    fn landscape(&mut self, ground: &TerrainDetail, i: usize, j: usize) -> Result<()> {
        let p = [i, j].map(|k| (k as f32 + 0.5) * 0.25 - 128.);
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
        let rgb = sashiko::terrain::GroundCover(weights).albedo(rgb);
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

pub(super) struct Maps {
    pub sky: PreparedSky,
    pub atlas: ManagedImage,
    pub drops: ManagedImage,
    pub ibl: EnvironmentMaps,
    fixed: Vec<ManagedImage>,
    stone: Texture,
    pub surface: SurfaceMaps,
}

pub(super) struct SurfaceMaps {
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
pub(super) fn upload(
    renderer: &mut WindowRenderer,
    desc: ImageDesc,
    bytes: &[u8],
) -> Result<ManagedImage> {
    let (ticket, image) = renderer.upload_texture("terrain", desc, bytes)?;
    let start = Instant::now();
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
fn color() -> ImageDesc {
    ImageDesc::rgba8_srgb(ROCK_SIZE as u32, ROCK_SIZE as u32)
}
fn cover() -> ImageDesc {
    ImageDesc::rgba8(COVER_SIZE as u32, COVER_SIZE as u32)
}

fn horizon() -> ImageDesc {
    ImageDesc::rgba16_float(ROCK_SIZE as u32, ROCK_SIZE as u32)
}

fn ravine_sky(moonlit: bool) -> Result<PreparedSky> {
    use sashiko::environment::sky::{Moon, Path, Phase};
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

impl Maps {
    pub fn load(
        renderer: &mut WindowRenderer,
        root: &Path,
        ground: &Ground,
        materials: &mut Materials,
        handles: &[MaterialHandle; 5],
        interactive: bool,
        moonlit: bool,
    ) -> Result<Self> {
        let sky = ravine_sky(moonlit)?;
        let [w, h] = Atlas::EXTENT;
        let stars = ImageDesc::rgba8(w, h);
        let [w, h] = sashiko::rain::Rain::ATLAS;
        let drops = ImageDesc::rgba8(w, h);
        let lut = ImageDesc::rgba16_float(128, 128);
        let reflection = ImageDesc::rgba16_float(256, 128).with_mip_levels(5);
        let diffuse = ImageDesc::rgba16_float(64, 32);
        let stone = Texture::read(root, "stone")?;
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
        let sources = names
            .map(|name| Texture::read(root, name))
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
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
            descs.extend([ImageDesc::rgba8(studio::PAGE, studio::PAGE); 2]);
        }
        descs.extend(sources.iter().map(|s| s.desc));
        if renderer
            .replace_asset_reservations("terrain", &[], &descs, &[Default::default()])?
            .is_pending()
        {
            return Err("terrain requires an idle renderer".into());
        }
        let atlas = upload(renderer, stars, &sky.atlas().0)?;
        let drops = upload(renderer, drops, &sashiko::rain::Rain::atlas())?;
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
            let tex = upload(
                renderer,
                desc,
                &std::fs::read(root.join(format!("{name}.hdr16")))?,
            )?;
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
            atlas,
            drops,
            ibl,
            fixed: images,
            stone,
            surface,
        })
    }
    pub fn swatches(&self) -> &ManagedImage {
        &self.fixed[11]
    }
    pub fn composition(&self, p: [f32; 2]) -> [u8; 5] {
        let [x, z] = p.map(|v| (((v + 128.) * 8.) as usize).min(COVER_SIZE - 1));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moon_lights_the_river_without_raising_camera_exposure() -> Result<()> {
        let sky = ravine_sky(true)?;
        let control = ravine_sky(false)?;
        let env = lab::timeline(false)?;
        let at = |minute| {
            let mut t = lab::instant(0, 0);
            t.solar = minute * 60u64 * sashiko::environment::SECOND;
            env.snapshot(t)
        };
        for minute in [390u64, 585, 720, 990, 1020] {
            let sample = at(minute);
            let a = sky.at(&sample);
            let b = control.at(&sample);
            assert!(a.moons[0].direction.y() < 0.);
            assert_eq!(a.direct_lux, b.direct_lux);
            assert_eq!(a.sky_lux, b.sky_lux);
            assert_eq!(a.light_direction, b.light_direction);
            assert_eq!(capture::survey_ev(&a), capture::survey_ev(&b));
        }
        for minute in [1260u64, 1320] {
            let sample = at(minute);
            let a = sky.at(&sample);
            let b = control.at(&sample);
            assert_eq!(a.moons[0].illuminated, 1.);
            assert_eq!(a.light_direction, a.moons[0].direction);
            assert_eq!(b.direct_lux, 0.);
            assert!(a.sky_lux > b.sky_lux && a.star_gain > 0.);
            assert!((0.05..0.1).contains(&(a.direct_lux * a.light_direction.y())));
            assert_eq!(capture::survey_ev(&a), MAX_EXPOSURE_EV);
            assert_eq!(capture::survey_ev(&b), MAX_EXPOSURE_EV);
        }
        Ok(())
    }

    #[test]
    fn apparent_full_moon_and_terrain_light_have_matching_flux() -> Result<()> {
        let sky = ravine_sky(true)?;
        let moon = &sky.settings().moons[0];
        assert_eq!(moon.angular_diameter_deg, 0.52);
        // Integrate the disc on a perpendicular receiver before atmospheric
        // transfer and filtering. Texture and cosine match the full-phase
        // branch in celestial.hlsli. The projected solid angle is
        // dx dy / (1 + x² + y²)² on the tangent plane.
        let atlas = sky.atlas();
        let radius = (f64::from(moon.angular_diameter_deg).to_radians() * 0.5).tan();
        let side = 512usize;
        let step = 2. / side as f64;
        let mut integral = 0.;
        for y in 0..side {
            for x in 0..side {
                let u = (x as f64 + 0.5) * step - 1.;
                let v = (y as f64 + 0.5) * step - 1.;
                let r2 = u * u + v * v;
                if r2 < 1. {
                    let texel = ((1536 + y) * Atlas::EXTENT[0] as usize + x) * 4;
                    let albedo = f64::from(atlas.0[texel]) / 255.;
                    integral += albedo * (1. - r2).sqrt() / (1. + radius * radius * r2).powi(2);
                }
            }
        }
        let [r, g, b] = moon.color;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let lux = integral * (step * radius).powi(2) * f64::from(y * moon.luminance);
        assert!(
            (lux / f64::from(moon.full_moon_lux) - 1.).abs() < 0.01,
            "{lux} lx"
        );
        Ok(())
    }

    #[test]
    fn incremental_bake_matches_fresh_banks_ruts_and_paint_across_tiles() -> Result<()> {
        let stone = Texture {
            desc: color(),
            data: (0..ROCK_SIZE * ROCK_SIZE * 4)
                .map(|i| (i.wrapping_mul(331) ^ (i >> 11)) as u8)
                .collect(),
        };
        let original = TerrainCook::new(lab::ravine())?;
        let base = original.detail(lab::FACE_BUDGET)?;
        let mut initial = Baked::new();
        initial.fill(&lab::Habitat::new(&base, &original), &base, &stone, None)?;
        // All five communities should actually occur in the unpainted ravine.
        let mut counts = [0; 5];
        let w = base.base().grid().dimensions()[0];
        for (i, site) in initial.sites.iter().enumerate() {
            assert!(site.0.iter().all(|w| *w >= 0.) && site.0.iter().sum::<f32>() <= 1.00001);
            if base.base().vertex([i % w, i / w]).river_depth > 0. {
                assert_eq!(site.0, [0.; 5]);
            }
            for (w, count) in site.0.into_iter().zip(&mut counts) {
                *count += usize::from(w > 0.25);
            }
        }
        assert!(counts.iter().all(|n| *n > 32), "{counts:?}");
        let mut incremental = initial.clone();
        let mut previous = original.detail(lab::FACE_BUDGET)?;
        let mut edited = original.clone();
        for (brush, start, end) in [
            (lab::Brush::Road, [-9., -4.], [-7., 4.]),
            (lab::Brush::River, [-2., -12.], [3., -8.]),
            (lab::Brush::Rock, [-9., -1.5], [-7., 1.5]),
            (lab::Brush::Grass, [-7., -1.5], [-7., 1.5]),
        ] {
            let op = brush.draw(&edited, 3, &[start, end], 1.8, 0.42)?;
            edited = edited.apply(&[op])?.cooked;
            let next = edited.detail(lab::FACE_BUDGET)?;
            let delta = next.changes_from(&previous);
            assert!(delta.shading.len() >= 2);
            if brush == lab::Brush::Rock {
                assert!(delta.collision.is_empty());
            }
            incremental.fill(
                &lab::Habitat::new(&next, &edited),
                &next,
                &stone,
                Some(&delta),
            )?;
            let mut fresh = initial.clone();
            fresh.fill(&lab::Habitat::new(&next, &edited), &next, &stone, None)?;
            assert!(fresh.cover != initial.cover);
            assert!(incremental.cover == fresh.cover);
            assert!(incremental.habitat == fresh.habitat && incremental.extra == fresh.extra);
            assert!(incremental.color == fresh.color);
            assert!(incremental.horizon == fresh.horizon);
            assert!(incremental.chart == fresh.chart);
            assert!(incremental.bank == fresh.bank);
            previous = next;
        }
        incremental.fill(
            &lab::Habitat::new(&base, &original),
            &base,
            &stone,
            Some(&base.changes_from(&previous)),
        )?;
        assert!(incremental.cover == initial.cover);
        assert!(incremental.color == initial.color);
        assert!(incremental.habitat == initial.habitat && incremental.extra == initial.extra);
        assert!(incremental.horizon == initial.horizon);
        assert!(incremental.chart == initial.chart);
        assert!(incremental.bank == initial.bank);
        Ok(())
    }

    #[test]
    fn wet_and_dry_ground_share_the_same_five_grain_samples() {
        let graphs =
            ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json")).unwrap();
        let template = graphs["ground"].compile().unwrap();
        assert_eq!(template.maps().len(), 12);
        for (name, set) in [
            ("sward", 1),
            ("sward_relief", 1),
            ("habitat", 0),
            ("habitat_extra", 0),
            ("water", 0),
        ] {
            assert_eq!(
                template
                    .maps()
                    .iter()
                    .filter(|m| m.texture.image == name && m.texture.uv.set == set)
                    .count(),
                1
            );
        }
        assert!(!graphs.contains_key("grass"));
        let mut grain = Vec::new();
        for binding in template.maps() {
            let m = &binding.texture;
            if matches!(
                m.image.as_str(),
                "soil" | "soil_n" | "gravel" | "gravel_n" | "relief"
            ) {
                assert_eq!(m.uv.set, 1);
                grain.push(m.uv);
            }
        }
        assert_eq!(grain.len(), 5);
        assert!(grain.iter().all(|uv| *uv == grain[0]));
        assert!(!graphs.contains_key("river") && !graphs.contains_key("pool"));
    }
}
