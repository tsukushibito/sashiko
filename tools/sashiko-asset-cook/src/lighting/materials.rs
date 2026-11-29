use crate::Error;
use sashiko_asset::{BlobRef, ImageBlobFormat, ObjectStore, scene::ScenePackage};
use sashiko_lighting_bake::{Material, Texture};
use sashiko_renderer::material::AlphaMode;
use std::collections::HashMap;

pub(super) fn materials(
    scene: &ScenePackage,
    store: &ObjectStore,
) -> Result<(Vec<Material>, Vec<Texture>), Error> {
    let mut decoded = HashMap::new();
    let mut textures = Vec::new();
    let mut image = |reference: Option<BlobRef>| -> Result<Option<usize>, Error> {
        let Some(reference) = reference else {
            return Ok(None);
        };
        if let Some(index) = decoded.get(&reference) {
            return Ok(Some(*index));
        }
        let bytes = store.load(&reference)?;
        let img = bytes.image()?;
        let (mut w, mut h, mut offset) = (img.width, img.height, 0);
        for _ in 1..img.mip_levels {
            if w.max(h) <= 256 {
                break;
            }
            offset += img.format.level_bytes(w, h).ok_or("invalid mip extent")? as usize;
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        let size = img.format.level_bytes(w, h).ok_or("invalid image")? as usize;
        let raw = &img.pixels[offset..offset + size];
        let block = match img.format {
            ImageBlobFormat::Bc1 | ImageBlobFormat::Bc1Srgb => Some(texpresso::Format::Bc1),
            ImageBlobFormat::Bc3 | ImageBlobFormat::Bc3Srgb => Some(texpresso::Format::Bc3),
            ImageBlobFormat::Bc5 => Some(texpresso::Format::Bc5),
            _ => None,
        };
        let mut rgba = Vec::new();
        let raw = if let Some(block) = block {
            rgba.resize(w as usize * h as usize * 4, 0);
            block.decompress(raw, w as usize, h as usize, &mut rgba);
            &rgba
        } else {
            raw
        };
        let pixels = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                std::array::from_fn(|i| {
                    let c = f32::from(p[i]) / 255.;
                    if i < 3 && img.format.is_srgb() {
                        if c <= 0.04045 {
                            c / 12.92
                        } else {
                            ((c + 0.055) / 1.055).powf(2.4)
                        }
                    } else {
                        c
                    }
                })
            })
            .collect();
        textures.push(Texture::new(w as usize, h as usize, pixels)?);
        let index = textures.len() - 1;
        decoded.insert(reference, index);
        Ok(Some(index))
    };
    let mut materials = Vec::with_capacity(scene.primitives.len());
    for p in &scene.primitives {
        let mat = store.load(&p.material)?.material()?.parameters()?;
        let f = mat.factors;
        materials.push(Material {
            diffuse: f.base_color[..3].try_into()?,
            opacity: f.base_color[3],
            metallic: f.metallic,
            roughness: f.roughness,
            emissive_nits: f.emissive_nits,
            samplers: mat.samplers,
            base_texture: image(p.images[0])?,
            orm_texture: image(p.images[2])?,
            emission_texture: image(p.images[3])?,
            alpha_cutoff: (f.alpha_mode == AlphaMode::Mask).then_some(f.alpha_cutoff),
        });
    }
    Ok((materials, textures))
}

pub(super) fn sky(
    scene: &ScenePackage,
    store: &ObjectStore,
    world: &mut sashiko_lighting_bake::BakeScene,
) -> Result<sashiko_lighting_bake::Lighting, Error> {
    use sashiko_lighting_bake::{Lighting, Sun};
    let settings = &scene.settings;
    let light = if let Some(env) = &scene.environment {
        let map = &env.maps[1];
        let bytes = store.load(&map.data)?;
        let len = map.width as usize * map.height as usize * 8;
        let pixels = bytes
            .get(..len)
            .ok_or("truncated environment map")?
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| {
                std::array::from_fn(|i| half::f16::from_le_bytes([p[2 * i], p[2 * i + 1]]).to_f32())
            })
            .collect();
        let sky = world.add_sky_map(
            Texture::new(map.width as usize, map.height as usize, pixels)?,
            env.yaw_radians,
        )?;
        Lighting::environment_map(sky, env.nits_per_unit)
    } else {
        Lighting::uniform_sky(settings.sky_color)
    };
    Ok(light.with_sun(Sun::from_lux(
        settings.sun_direction,
        settings.sun_color,
        settings.sun_lux,
    )?))
}
