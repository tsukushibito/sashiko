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
pub(super) const WAVE_SIZE: u32 = 512;
pub(super) const FLOW_SIZE: u32 = 128;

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
        if (w, h, m) != (side, side, side.ilog2() + 1) {
            return Err("incomplete lab mip chain".into());
        }
        data.drain(..12);
        let desc = if name.ends_with("_n") || name == "relief" {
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
    variation: std::sync::Arc<[i8]>,
    bank: Vec<f32>,
}

// Influence falls away with both distance and height above the channel.
// Bake across tile boundaries so moving a river clears its old banks.
fn banks(surface: &TerrainDetail) -> Vec<f32> {
    let bed = surface.base();
    let g = bed.grid();
    let [w, h] = g.dimensions();
    let mut bank = vec![0f32; w * h];
    for j in 0..h {
        for i in 0..w {
            let q = bed.vertex([i, j]);
            if q.river_depth <= 0. {
                continue;
            }
            let level = q.elevation + q.river_depth;
            for z in j.saturating_sub(5)..=(j + 5).min(h - 1) {
                for x in i.saturating_sub(5)..=(i + 5).min(w - 1) {
                    let d = (x.abs_diff(i) as f32).hypot(z.abs_diff(j) as f32) * g.spacing();
                    let y = (bed.vertex([x, z]).elevation - level).max(0.);
                    let factor = (1. - d / 2.6).max(0.) * (1. - y / 1.2).max(0.);
                    bank[z * w + x] = bank[z * w + x].max(factor);
                }
            }
        }
    }
    bank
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
            variation: patches().into(),
            bank: Vec::new(),
        }
    }
    fn fill(&mut self, detail: &TerrainDetail, map: &Texture, changes: Option<&TerrainChangeSet>) {
        let ground = detail.base();
        let grid = ground.grid();
        let bank = banks(detail);
        let [w, _] = grid.dimensions();
        for id in grid.tiles() {
            let [ox, oz] = grid.tile_origin(id);
            if changes.is_some_and(|c| !c.shading.contains(&id) && !c.samples.contains(&id))
                && (oz..=oz + grid.cells()).all(|j| {
                    let r = (j * w + ox)..=(j * w + ox + grid.cells());
                    self.bank[r.clone()] == bank[r]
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
                            let forest = weight(2);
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
                            // R shades damp margins. BA interpolate from
                            // fine soil via the height test to continuous gravel.
                            let fraction =
                                (gravel + 0.69 * gravel.min(1. - gravel) + 0.20 * forest
                                    - 0.35 * rut
                                    + 0.91 * bank
                                    + 0.5 * m)
                                    .clamp(0., 1.);
                            let weights = [
                                (bank * 1.85 - 0.56 + 0.21 * m).clamp(0., 1.) * 0.82,
                                0.,
                                fraction * 2.,
                                fraction * 2. - 1.,
                            ];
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
                            let forest = (b.material[2] as f32 + c.material[2] as f32) / 510.
                                * (1. - margin(u, v) * 1.85).max(0.);
                            let value = 224. + 36. * m;
                            let rock = (b.material[0] as f32 + c.material[0] as f32) / 510.;
                            for (k, falloff) in [81., 46., 79.].into_iter().enumerate() {
                                let wall = (ax * px[k] + ay * py[k] + az * pz[k]) / (ax + ay + az);
                                let lowland = value - forest * falloff;
                                let mineral = (wall * [1.9, 2.0, 2.3][k]).min(255.);
                                self.color[index + k] =
                                    ((1. - rock) * lowland + rock * mineral) as u8;
                            }
                            self.color[index + 3] = 255;
                        }
                    }
                }
            }
        }
        self.bank = bank;
    }
}

pub(super) struct Maps {
    pub sky: PreparedSky,
    pub atlas: ManagedImage,
    pub drops: ManagedImage,
    pub ibl: EnvironmentMaps,
    _fixed: Vec<ManagedImage>,
    stone: Texture,
    pub surface: SurfaceMaps,
}

pub(super) struct SurfaceMaps {
    baked: Baked,
    images: [ManagedImage; 2],
}
impl SurfaceMaps {
    pub fn bind(&self, materials: &mut Materials, handles: &[MaterialHandle; 8]) -> Result<()> {
        for handle in [handles[SOIL], handles[POOL]] {
            for (key, tex) in ["tint", "cover"].into_iter().zip(&self.images) {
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

impl Maps {
    pub fn load(
        renderer: &mut WindowRenderer,
        root: &Path,
        ground: &TerrainDetail,
        materials: &mut Materials,
        handles: &[MaterialHandle; 8],
        interactive: bool,
    ) -> Result<Self> {
        let mut sky = Sky::default();
        sky.sun.color = [1., 0.938, 0.855];
        let sky = sky.prepare()?;
        let [w, h] = Atlas::EXTENT;
        let stars = ImageDesc::rgba8(w, h);
        let [w, h] = sashiko::rain::Rain::ATLAS;
        let drops = ImageDesc::rgba8(w, h);
        let lut = ImageDesc::rgba16_float(128, 128);
        let reflection = ImageDesc::rgba16_float(256, 128).with_mip_levels(5);
        let diffuse = ImageDesc::rgba16_float(64, 32);
        let stone = Texture::read(root, "stone")?;
        let mut baked = Baked::new();
        baked.fill(ground, &stone, None);
        let names = [
            "trail", "soil", "soil_n", "gravel", "gravel_n", "relief", "wood_n", "stone_n", "rock",
            "leaves", "bark", "twigs",
        ];
        let sources = names
            .map(|name| Texture::read(root, name))
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        // Both the active and one incoming version of the two baked maps.
        let mut descs = vec![
            stars,
            drops,
            diffuse,
            reflection,
            lut,
            color(),
            cover(),
            color(),
            cover(),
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
        let surface = [
            upload(renderer, color(), &baked.color)?,
            upload(renderer, cover(), &baked.cover)?,
        ];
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
                ("tint", fixed(&surface[0])?),
                ("cover", fixed(&surface[1])?),
                ("water", frame(WATER_SIZE)?),
            ],
        )?;
        materials.bind_pbr(
            handles[RIVER],
            &[("trail", tex("trail")?), ("flow", frame(FLOW_SIZE)?)],
        )?;
        materials.bind_pbr(
            handles[ROCK],
            &[("rock", tex("rock")?), ("rock_n", tex("stone_n")?)],
        )?;
        materials.bind_pbr(handles[SHRUB], &[("leaves", tex("leaves")?)])?;
        materials.bind_pbr(handles[GRASS], &[])?;
        materials.bind_pbr(
            handles[POOL],
            &[
                ("soil", tex("soil")?),
                ("gravel", tex("gravel")?),
                ("relief", tex("relief")?),
                ("tint", fixed(&surface[0])?),
                ("cover", fixed(&surface[1])?),
                ("waves", frame(WAVE_SIZE)?),
            ],
        )?;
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
            _fixed: images,
            stone,
            surface: SurfaceMaps {
                baked,
                images: surface,
            },
        })
    }
    /// Keep both the CPU source for incremental bakes and the GPU images
    /// unchanged until the complete incoming scene is ready.
    pub fn prepare(
        &self,
        renderer: &mut WindowRenderer,
        surface: &TerrainDetail,
        changes: &TerrainChangeSet,
    ) -> Result<SurfaceMaps> {
        let mut baked = self.surface.baked.clone();
        baked.fill(surface, &self.stone, Some(changes));
        let images = [
            upload(renderer, color(), &baked.color)?,
            upload(renderer, cover(), &baked.cover)?,
        ];
        Ok(SurfaceMaps { baked, images })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        initial.fill(&base, &stone, None);
        let mut incremental = initial.clone();
        let mut previous = original.detail(lab::FACE_BUDGET)?;
        let mut edited = original.clone();
        for (brush, start, end) in [
            (lab::Brush::Road, [-9., -4.], [-7., 4.]),
            (lab::Brush::River, [-2., -12.], [3., -8.]),
            (lab::Brush::Rock, [-9., -1.5], [-7., 1.5]),
        ] {
            let op = brush.draw(&edited, 3, &[start, end], 1.8, 0.42)?;
            edited = edited.apply(&[op])?.cooked;
            let next = edited.detail(lab::FACE_BUDGET)?;
            let delta = next.changes_from(&previous);
            assert!(delta.shading.len() >= 2);
            if brush == lab::Brush::Rock {
                assert!(delta.collision.is_empty());
            }
            incremental.fill(&next, &stone, Some(&delta));
            let mut fresh = initial.clone();
            fresh.fill(&next, &stone, None);
            assert!(fresh.cover != initial.cover);
            assert!(incremental.cover == fresh.cover);
            assert!(incremental.color == fresh.color);
            assert!(incremental.bank == fresh.bank);
            previous = next;
        }
        incremental.fill(&base, &stone, Some(&base.changes_from(&previous)));
        assert!(incremental.cover == initial.cover);
        assert!(incremental.color == initial.color);
        assert!(incremental.bank == initial.bank);
        Ok(())
    }

    #[test]
    fn wet_and_dry_ground_share_the_same_five_grain_samples() {
        let graphs =
            ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json")).unwrap();
        let template = graphs["ground"].compile().unwrap();
        assert_eq!(template.maps().len(), 8);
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
        let pool = graphs["pool"].compile().unwrap();
        assert_eq!(pool.maps().len(), 6);
        for binding in pool.maps() {
            let m = &binding.texture;
            if m.image == "waves" {
                assert_eq!(m.uv.set, 0);
                assert_eq!(m.uv.scale, [16.; 2]);
            } else {
                assert!(template.maps().iter().any(|g| g.texture == *m));
            }
        }
    }
}
