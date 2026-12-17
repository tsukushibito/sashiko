//! Standalone project material cook and the shared glTF mip assessment.
use crate::{Error, lighting::materials::linear_mip, store};
use sashiko_asset::{ImageBlob, ImageBlobFormat, MaterialBlob};
use sashiko_lighting::Texture;
use sashiko_material::{MATERIAL_LOD_PIXELS, MapBinding, MaterialGraph, SampleKind};
use sashiko_renderer::{core::program::SamplerDescriptor, material::graph_sampler};
use std::{fs, path::Path};

type Map = (Texture, SamplerDescriptor);

pub(crate) fn sampled_mip(img: &ImageBlob, binding: &MapBinding) -> Result<Map, Error> {
    img.map_desc(binding)?;
    let mut descriptor = graph_sampler(binding.texture.sampler);
    // Evaluate the filtered footprint of one repeat over the reference size.
    // A base-only sampler must still see the original high frequency data.
    let repeat = binding
        .texture
        .uv
        .scale
        .into_iter()
        .map(f32::abs)
        .fold(0_f32, f32::max);
    let pixels = MATERIAL_LOD_PIXELS as f32 / repeat;
    let side = if binding.texture.sampler.mip.is_none() {
        u32::MAX
    } else {
        (pixels.round() as u32).max(1)
    };
    if img.width.max(img.height) as f32 > pixels {
        descriptor.mag_filter = descriptor.min_filter;
    }
    Ok((linear_mip(img, side)?, descriptor))
}

pub(crate) fn assess(graph: &MaterialGraph, maps: &[Map]) -> Result<MaterialBlob, Error> {
    let plan = graph.clone().plan_lods_with(|index, _, uv| {
        let (pixels, sampler) = maps.get(index)?;
        Some(pixels.sample(uv, *sampler))
    })?;
    Ok(MaterialBlob::from_plan(plan)?)
}

/// The project .rgba interchange has a three-word LE header followed by all
/// RGBA8 mips, largest first. Its color interpretation comes from the port.
fn image(path: &Path, kind: SampleKind) -> Result<ImageBlob, Error> {
    let mut bytes = fs::read(path)?;
    if path.extension().is_none_or(|ext| ext != "rgba") {
        return Ok(ImageBlob::decode(&bytes)?);
    }
    let header = bytes.get(..12).ok_or("truncated .rgba header")?;
    let [width, height, mip_levels] =
        std::array::from_fn(|i| u32::from_le_bytes(header[4 * i..4 * i + 4].try_into().unwrap()));
    let img = ImageBlob {
        width,
        height,
        mip_levels,
        format: if kind == SampleKind::Srgb {
            ImageBlobFormat::Rgba8Srgb
        } else {
            ImageBlobFormat::Rgba8
        },
        pixels: bytes.split_off(12),
    };
    img.validate()?;
    Ok(img)
}

/// Enumerate the actual lowered programs (one row per primitive). Hashes
/// identify shared specializations. Program selection never trusts this report.
pub(super) fn report(directory: &Path) -> Result<(), Error> {
    use sashiko_asset::{ObjectStore, scene::ScenePackage};
    use sashiko_renderer::material::StandardProjection;
    let scene = ScenePackage::open(directory)?;
    let store = ObjectStore::new(directory);
    let mut rows = Vec::new();
    for (index, primitive) in scene.primitives.iter().enumerate() {
        let bytes = store.load(&primitive.material)?;
        let levels = bytes.material_lods()?;
        let programs: Vec<_> = levels
            .templates()
            .map(|t| {
                serde_json::json!({
                    "surface": t.shader_key().to_string(),
                    "coverage": t.coverage_key().to_string(),
                    "standard": StandardProjection::new(t).is_some(),
                })
            })
            .collect();
        rows.push(serde_json::json!({
            "primitive":index,
            "material":primitive.material.hash.to_string(),
            "lod":levels.report(),
            "distant_maps":levels.distant_maps(),
            "programs":programs,
        }));
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

pub(super) fn cook(source: &Path, directory: &Path, out: &Path) -> Result<(), Error> {
    let data = fs::read(source)?;
    let graph = MaterialGraph::from_json(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))?;
    let directory = directory.canonicalize()?;
    let template = graph.compile()?;
    let mut maps = Vec::with_capacity(template.maps().len());
    for binding in template.maps() {
        let path = directory.join(&binding.texture.image).canonicalize()?;
        if !path.starts_with(&directory) {
            return Err("material image escapes its texture directory".into());
        }
        let img = image(&path, binding.kind)?;
        maps.push(sampled_mip(&img, binding)?);
    }
    let material = assess(&graph, &maps)?;
    store::publish(out, &material.encode()?)?;
    println!("{}", serde_json::to_string(&material.lods().report())?);
    Ok(())
}
