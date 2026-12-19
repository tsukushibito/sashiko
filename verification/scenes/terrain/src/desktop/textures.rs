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
const COVER_SIZE: usize = 512;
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
        let side = if name == "bark" { 512u32 } else { 1024 };
        if (w, h, m) != (side, side, side.ilog2() + 1) {
            return Err("incomplete lab mip chain".into());
        }
        data.drain(..12);
        let desc = if name.ends_with("_n") {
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

struct Baked {
    color: Vec<u8>,
    cover: Vec<u8>,
}
impl Baked {
    fn new() -> Self {
        Self {
            color: vec![0; ROCK_SIZE * ROCK_SIZE * 4],
            cover: vec![0; COVER_SIZE * COVER_SIZE * 4],
        }
    }
    fn fill(
        &mut self,
        ground: &TerrainSnapshot,
        map: &Texture,
        changes: Option<&TerrainChangeSet>,
    ) {
        let grid = ground.grid();
        for id in grid.tiles() {
            if changes.is_some_and(|c| !c.shading.contains(&id) && !c.samples.contains(&id)) {
                continue;
            }
            let [ox, oz] = grid.tile_origin(id);
            for j in oz..oz + grid.cells() {
                for i in ox..ox + grid.cells() {
                    let a = ground.vertex([i, j]);
                    let b = ground.vertex([i + 1, j]);
                    let c = ground.vertex([i, j + 1]);
                    let d = ground.vertex([i + 1, j + 1]);
                    let weight = |k: usize| {
                        (u16::from(b.material[k]) + u16::from(c.material[k])) as f32 / 510.
                    };
                    let rgb = [
                        (weight(2) * 370.).min(255.) as u8,
                        (weight(0) * 255.) as u8,
                        0,
                        255,
                    ];
                    let index = ((COVER_SIZE - 1 - j) * COVER_SIZE + i) * 4;
                    self.cover[index..index + 4].copy_from_slice(&rgb);
                    let [x, z] = grid.world([i, j]);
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
                            for k in 0..3 {
                                self.color[index + k] =
                                    ((ax * px[k] + ay * py[k] + az * pz[k]) / (ax + ay + az) + 0.5)
                                        as u8;
                            }
                            self.color[index + 3] = 255;
                        }
                    }
                }
            }
        }
    }
}

pub(super) struct Maps {
    pub sky: PreparedSky,
    pub atlas: ManagedImage,
    pub drops: ManagedImage,
    pub ibl: EnvironmentMaps,
    _fixed: Vec<ManagedImage>,
    stone: Texture,
    baked: Baked,
    surface: [ManagedImage; 2],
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
        ground: &TerrainSnapshot,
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
            "trail", "trail_n", "wood", "wood_n", "stone_n", "rock", "leaves", "bark", "twigs",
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
            stone.desc,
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
        images.push(upload(renderer, stone.desc, &stone.data)?);
        let surface = [
            upload(renderer, color(), &baked.color)?,
            upload(renderer, cover(), &baked.cover)?,
        ];
        let frame = |n| MaterialTexture::frame_rgba8([n; 2]);
        materials.bind_pbr(
            handles[SOIL],
            &[
                ("trail", fixed(&images[0])?),
                ("trail_n", fixed(&images[1])?),
                ("wood", fixed(&images[2])?),
                ("wood_n", fixed(&images[3])?),
                ("stone_n", fixed(&images[4])?),
                ("triplanar", fixed(&surface[0])?),
                ("stone", fixed(&images[9])?),
                ("cover", fixed(&surface[1])?),
                ("water", frame(WATER_SIZE)?),
            ],
        )?;
        materials.bind_pbr(
            handles[RIVER],
            &[("trail", fixed(&images[0])?), ("flow", frame(FLOW_SIZE)?)],
        )?;
        materials.bind_pbr(
            handles[ROCK],
            &[("rock", fixed(&images[5])?), ("rock_n", fixed(&images[4])?)],
        )?;
        materials.bind_pbr(handles[SHRUB], &[("leaves", fixed(&images[6])?)])?;
        materials.bind_pbr(handles[GRASS], &[])?;
        materials.bind_pbr(
            handles[POOL],
            &[("trail", fixed(&images[0])?), ("waves", frame(WAVE_SIZE)?)],
        )?;
        materials.bind_pbr(
            handles[BARK],
            &[("rock", fixed(&images[7])?), ("rock_n", fixed(&images[3])?)],
        )?;
        materials.bind_pbr(handles[TWIGS], &[("leaves", fixed(&images[8])?)])?;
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
            baked,
            surface,
        })
    }
    pub fn refresh(
        &mut self,
        renderer: &mut WindowRenderer,
        surface: &TerrainSnapshot,
        changes: &TerrainChangeSet,
        materials: &mut Materials,
        handle: MaterialHandle,
    ) -> Result<()> {
        self.baked.fill(surface, &self.stone, Some(changes));
        let pair = [
            upload(renderer, color(), &self.baked.color)?,
            upload(renderer, cover(), &self.baked.cover)?,
        ];
        materials.set_image(handle, "triplanar", fixed(&pair[0])?)?;
        materials.set_image(handle, "cover", fixed(&pair[1])?)?;
        self.surface = pair;
        Ok(())
    }
}
