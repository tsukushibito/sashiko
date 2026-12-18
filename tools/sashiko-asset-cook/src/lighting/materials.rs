use crate::Error;
use sashiko_asset::{BlobRef, ImageBlobFormat, ObjectStore, scene::ScenePackage};
use sashiko_asset_renderer::RenderImage;
use sashiko_lighting::{BakeMaterial, Texture};
use sashiko_material::{MapBinding, SampleKind};
use std::collections::HashMap;

/// Decode one stored level for the offline lighting and material references.
pub(crate) fn linear_mip(img: &sashiko_asset::ImageBlob, max_side: u32) -> Result<Texture, Error> {
    let (mut w, mut h, mut offset) = (img.width, img.height, 0);
    for _ in 1..img.mip_levels {
        if w.max(h) <= max_side {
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
    Ok(Texture::new(w as usize, h as usize, pixels)?)
}

pub(crate) fn materials(
    scene: &ScenePackage,
    store: &ObjectStore,
) -> Result<(Vec<BakeMaterial>, Vec<Texture>), Error> {
    let mut decoded = HashMap::new();
    let mut textures = Vec::new();
    let mut image = |reference: BlobRef, binding: &MapBinding| -> Result<Option<usize>, Error> {
        let kind = binding.kind;
        if kind == SampleKind::Normal {
            return Ok(None);
        }
        if let Some(index) = decoded.get(&(reference, kind as u8)) {
            return Ok(Some(*index));
        }
        let bytes = store.load(&reference)?;
        let img = bytes.image()?;
        img.map_desc(binding)?;
        textures.push(linear_mip(img, 256)?);
        let index = textures.len() - 1;
        decoded.insert((reference, kind as u8), index);
        Ok(Some(index))
    };
    let mut materials = Vec::with_capacity(scene.primitives.len());
    for p in &scene.primitives {
        let bytes = store.load(&p.material)?;
        let t = bytes.material()?;
        if t.maps().len() != p.images.len() {
            return Err("bake material map count differs from template".into());
        }
        let images = t
            .maps()
            .iter()
            .zip(&p.images)
            .map(|(map, &id)| image(id, map))
            .collect::<Result<_, _>>()?;
        materials.push(BakeMaterial::from_template(t, images)?);
    }
    Ok((materials, textures))
}

pub(super) fn sky(
    scene: &ScenePackage,
    store: &ObjectStore,
    world: &mut sashiko_lighting::BakeScene,
) -> Result<sashiko_lighting::Lighting, Error> {
    use sashiko_lighting::{Lighting, Sun};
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
