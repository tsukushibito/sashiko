use super::*;
use sashiko_renderer_pbr::{
    core::{graph::ImageDesc, runtime::ManagedImage},
    pipeline::{AssetPreparation, EnvironmentMaps},
};
use sky::{Atlas, PreparedSky, Sky};
use std::io::BufReader;
use std::time::Instant;
mod reflection;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    sky: Sky,
}
pub(super) struct Maps {
    pub rain: Option<ManagedImage>,
    pub sky: PreparedSky,
    pub atlas: ManagedImage,
    pub ibl: EnvironmentMaps,
    _textures: [ManagedImage; 3],
}

fn read(file: &Path, count: Option<usize>) -> Result<(PreparedSky, Atlas)> {
    let mut recipe: Recipe = toml::from_str(&std::fs::read_to_string(file)?)?;
    if let Some(count) = count {
        recipe.sky.stars.count = count;
        recipe.sky.stars.clusters.clear();
        recipe.sky.star.clear();
        recipe.sky.milky_way.clear();
    }
    let sky = recipe.sky.prepare()?;
    let mut atlas = sky.atlas();
    for (i, moon) in sky.settings().moons.iter().enumerate() {
        if let Some(path) = &moon.texture {
            let path = file.parent().unwrap_or(Path::new(".")).join(path);
            let mut decoder = png::Decoder::new(BufReader::new(std::fs::File::open(path)?));
            decoder.set_transformations(png::Transformations::normalize_to_color8());
            let mut reader = decoder.read_info()?;
            let info = reader.info();
            if (info.width, info.height) != (512, 512) {
                return Err("expected 512x512 moon PNG".into());
            }
            let mut bytes = vec![0; 512 * 512 * 4];
            let frame = reader.next_frame(&mut bytes)?;
            let channels = frame.color_type.samples();
            let mut rgb = Vec::with_capacity(512 * 512 * 3);
            for pixel in bytes[..frame.buffer_size()].chunks_exact(channels) {
                if channels < 3 {
                    rgb.extend([pixel[0]; 3])
                } else {
                    rgb.extend_from_slice(&pixel[..3])
                }
            }
            atlas.set_moon(i, &rgb)?;
        }
    }
    Ok((sky, atlas))
}
fn upload(renderer: &mut WindowRenderer, desc: ImageDesc, bytes: &[u8]) -> Result<ManagedImage> {
    let (ticket, owner) = renderer.upload_texture("sky lab", desc, bytes)?;
    let start = Instant::now();
    while !renderer.poll_texture_upload(ticket)? {
        if start.elapsed() > WAIT {
            return Err("sky upload timeout".into());
        }
        std::thread::yield_now();
    }
    Ok(owner)
}
fn atlas_desc() -> ImageDesc {
    let [w, h] = Atlas::EXTENT;
    ImageDesc::rgba8(w, h)
}
impl Maps {
    pub fn new(
        renderer: &mut WindowRenderer,
        file: &Path,
        count: Option<usize>,
        geo: &geometry::Geometry,
    ) -> Result<Self> {
        let (sky, pixels) = read(file, count)?;
        let map = ImageDesc::rgba16_float(4, 4);
        let [w, h] = sashiko::rain::Rain::ATLAS;
        let drops = ImageDesc::rgba8(w, h);
        let rain = geo.puddles.is_some();
        let (probe, brdf) = if rain {
            (reflection::PROBE, reflection::LUT)
        } else {
            (map, map)
        };
        let mut textures = vec![atlas_desc(), atlas_desc(), map, probe, brdf];
        if rain {
            textures.push(drops);
        }
        if renderer
            .replace_asset_reservations("sky lab", &[], &textures, &[Default::default()])?
            .is_pending()
        {
            return Err("sky preparation requires idle window".into());
        }
        let atlas = upload(renderer, atlas_desc(), &pixels.0)?;
        // A horizontal white receiver gets the specified sky illuminance.
        // Linear irradiance from a uniform upper hemisphere: (1 + n.y)/2.
        let texture = |renderer: &mut WindowRenderer, rows: [f32; 4], lut: bool| {
            let mut bytes = Vec::new();
            for value in rows {
                for _ in 0..4 {
                    let rgb = if lut {
                        [1., 0., 0., 1.]
                    } else {
                        [value, value, value, 1.]
                    };
                    bytes.extend(
                        rgb.into_iter()
                            .flat_map(|c| half::f16::from_f32(c).to_le_bytes()),
                    );
                }
            }
            upload(renderer, map, &bytes)
        };
        let diffuse = texture(renderer, [1., 0.72, 0.28, 0.], false)?;
        let (spec, lut) = if rain {
            (
                upload(renderer, probe, &reflection::scene(geo))?,
                upload(renderer, brdf, &reflection::brdf())?,
            )
        } else {
            (
                texture(renderer, [0.32, 0.32, 0.035, 0.035], false)?,
                texture(renderer, [0.; 4], true)?,
            )
        };
        let ibl = EnvironmentMaps {
            irradiance: diffuse.snapshot().clone(),
            reflection: spec.snapshot().clone(),
            brdf_lut: lut.snapshot().clone(),
            nits_per_unit: 1.,
            yaw_radians: 0.,
            max_prefilter_lod: probe.mip_levels - 1,
        };
        Ok(Self {
            rain: rain
                .then(|| upload(renderer, drops, &sashiko::rain::Rain::atlas()))
                .transpose()?,
            sky,
            atlas,
            ibl,
            _textures: [diffuse, spec, lut],
        })
    }
    pub fn reload(&mut self, renderer: &mut WindowRenderer, file: &Path) -> Result<()> {
        let (sky, pixels) = read(file, None)?;
        if !renderer.wait_idle(WAIT)? {
            return Err("waiting for the last sky frame".into());
        }
        let atlas = upload(renderer, atlas_desc(), &pixels.0)?;
        self.atlas = atlas;
        self.sky = sky;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_skies_support_reload_and_profile_counts() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("sky");
        for (name, count, moons) in [
            ("earth.toml", 6000, 1),
            ("twins.toml", 12000, 2),
            ("giant.toml", 65536, 1),
        ] {
            let recipe: Recipe =
                toml::from_str(&std::fs::read_to_string(path.join(name)).unwrap()).unwrap();
            let sky = recipe.sky.prepare().unwrap();
            assert_eq!(sky.settings().stars.count, count);
            assert_eq!(sky.settings().moons.len(), moons);
        }
        assert!(read(&path.join("giant.toml"), Some(65537)).is_err());
        assert!(read(&path.join("missing.toml"), None).is_err());
    }
}
