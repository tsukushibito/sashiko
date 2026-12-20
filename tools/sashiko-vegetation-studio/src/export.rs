mod scan;
use crate::{Result, texture::Maps};
use sashiko_vegetation_cook::Recipe;
use sashiko_vegetation_cook::cook::{TreeSource, cook_tree};
use sashiko_vegetation_cook::{
    Mesh, cooked,
    herb::{self, HerbAsset, HerbDesign},
    tree::{Design, GENERATOR_VERSION, Preset, TreeAsset, build_asset_with_shadow, grow},
};
use serde_json::json;
use std::{fs, path::Path};

const WIND_FORMAT: &str = "float32x2-le, primitive order";

pub(crate) fn foliage(name: &str, first: usize) -> serde_json::Value {
    json!({
        "name":name, "doubleSided":true, "normalTexture":{"index":first+1},
        "occlusionTexture":{"index":first+2}, "alphaMode":"MASK",
        "alphaCutoff":cooked::ALPHA_CUTOFF,
        "pbrMetallicRoughness":{
            "baseColorTexture":{"index":first}, "metallicRoughnessTexture":{"index":first+2},
            "metallicFactor":0.0, "roughnessFactor":0.84
        }
    })
}

fn floats(bytes: &mut Vec<u8>, values: impl IntoIterator<Item = f32>) {
    bytes.extend(values.into_iter().flat_map(f32::to_le_bytes));
}

fn json_file(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    fs::write(path, bytes)?;
    Ok(())
}

/// All three files describe a single independently importable static mesh.
/// Extra streams stay in sidecars so strict glTF importers see standard attributes.
pub fn gltf(out: &Path, d: &Design, asset: &TreeAsset, maps: &Maps) -> Result<()> {
    fs::create_dir_all(out)?;
    let textures = [
        "bark.png",
        "normal.png",
        "orm.png",
        "twigs.png",
        "twigs-normal.png",
        "twigs-orm.png",
    ];
    let normal = maps.detail.leaf_normal();
    let occlusion = maps.detail.leaf_orm();
    for (name, image) in textures.iter().zip([
        &maps.bark,
        &maps.normal,
        &maps.orm,
        &maps.twigs,
        &normal,
        &occlusion,
    ]) {
        image.save_png(&out.join(name))?;
    }
    let materials = json!([
      {"name":"Bark","pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0.0,"metallicRoughnessTexture":{"index":2}},"normalTexture":{"index":1,"scale":cooked::BARK_NORMAL_SCALE}},
      foliage("Twigs",3)
    ]);
    let levels = write_levels(
        out,
        "tree",
        asset
            .lods
            .each_ref()
            .map(|l| [l.wood.as_ref(), l.foliage.as_ref()]),
        &textures,
        &materials,
    )?;
    let cooked = cook_tree(TreeSource::Generated(asset, maps.surfaces()))?;
    fs::write(out.join("model.tree"), cooked.encode())?;
    json_file(&out.join("preset.json"), d)?;
    json_file(
        &out.join("tree.json"),
        &json!({"generator":GENERATOR_VERSION,"cooked":"model.tree","height_m":asset.height,
        "collider":asset.collider,"wind_format":WIND_FORMAT,"levels":levels}),
    )
}

fn write_levels<const N: usize>(
    out: &Path,
    name: &str,
    lods: [[&Mesh; N]; 3],
    textures: &[&str],
    materials: &serde_json::Value,
) -> Result<Vec<serde_json::Value>> {
    lods.into_iter()
        .enumerate()
        .map(|(i, parts)| write_level(out, &format!("{name}-{i}"), &parts, textures, materials))
        .collect()
}

pub(crate) fn write_level(
    out: &Path,
    basename: &str,
    level: &[&Mesh],
    textures: &[&str],
    materials: &serde_json::Value,
) -> Result<serde_json::Value> {
    let mut buffer = Vec::new();
    let mut wind = Vec::new();
    let mut primitives = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut counts = Vec::new();
    for (material, m) in level.iter().copied().enumerate() {
        if m.indices.is_empty() {
            continue;
        }
        counts.push(m.vertices.len());
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for vertex in &m.vertices {
            for i in 0..3 {
                lo[i] = lo[i].min(vertex.position[i]);
                hi[i] = hi[i].max(vertex.position[i]);
            }
            floats(&mut wind, vertex.wind);
        }
        let vertex_start = buffer.len();
        for vertex in &m.vertices {
            floats(&mut buffer, vertex.position.to_array());
            floats(&mut buffer, vertex.normal.to_array());
            floats(&mut buffer, vertex.uv);
            floats(&mut buffer, vertex.tangent);
        }
        let view = views.len();
        views.push(json!({"buffer":0,"byteOffset":vertex_start,"byteLength":buffer.len()-vertex_start,"byteStride":48,"target":34962}));
        let index_start = buffer.len();
        for index in &m.indices {
            buffer.extend(index.to_le_bytes());
        }
        views.push(json!({"buffer":0,"byteOffset":index_start,"byteLength":buffer.len()-index_start,"target":34963}));
        let attr = accessors.len();
        for (offset, format) in [(0, "VEC3"), (12, "VEC3"), (24, "VEC2"), (32, "VEC4")] {
            let mut a = json!({"bufferView":view,"byteOffset":offset,"componentType":5126,"count":m.vertices.len(),"type":format});
            if offset == 0 {
                a["min"] = json!(lo);
                a["max"] = json!(hi);
            }
            accessors.push(a);
        }
        accessors.push(json!({"bufferView":view+1,"componentType":5125,"count":m.indices.len(),"type":"SCALAR"}));
        primitives.push(json!({"attributes":{"POSITION":attr,"NORMAL":attr+1,"TEXCOORD_0":attr+2,"TANGENT":attr+3},"indices":attr+4,"material":material,"mode":4}));
    }
    let file = format!("{basename}.gltf");
    let data = format!("{basename}.bin");
    let weights = format!("{basename}.wind");
    let mut doc = json!({
        "asset":{"version":"2.0","generator":"Sashiko Vegetation"},
        "scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
        "meshes":[{"primitives":primitives}],
        "buffers":[{"uri":data,"byteLength":buffer.len()}],
        "bufferViews":views,"accessors":accessors,
        "materials":materials,
    });
    if !textures.is_empty() {
        doc["textures"] = json!(
            (0..textures.len())
                .map(|i| json!({"source":i}))
                .collect::<Vec<_>>()
        );
        doc["images"] = json!(
            textures
                .iter()
                .map(|uri| json!({"uri":uri}))
                .collect::<Vec<_>>()
        );
    }
    fs::write(out.join(&data), buffer)?;
    fs::write(out.join(&weights), wind)?;
    json_file(&out.join(&file), &doc)?;
    Ok(json!({"file":file,"weights":weights,"vertices":counts}))
}

pub fn herb_gltf(
    out: &Path,
    d: &HerbDesign,
    asset: &HerbAsset,
    maps: &crate::texture::herb::HerbMaps,
) -> Result<()> {
    fs::create_dir_all(out)?;
    let textures = ["herb.png", "herb-normal.png", "herb-orm.png"];
    maps.color.save_png(&out.join(textures[0]))?;
    maps.detail.leaf_normal().save_png(&out.join(textures[1]))?;
    maps.detail.leaf_orm().save_png(&out.join(textures[2]))?;
    let materials = json!([foliage(d.herb.name(), 0)]);
    let levels = write_levels(
        out,
        "herb",
        asset.lods.each_ref().map(|m| [m.as_ref()]),
        &textures,
        &materials,
    )?;
    json_file(&out.join("preset.json"), d)?;
    let shadow = asset
        .shadow
        .as_deref()
        .map(|mesh| {
            write_level(
                out,
                "herb-shadow",
                &[mesh],
                &[],
                &json!([{"name":"Shadow","doubleSided":true,"alphaMode":"OPAQUE"}]),
            )
        })
        .transpose()?;
    json_file(
        &out.join("herb.json"),
        &json!({
            "generator": herb::GENERATOR_VERSION,
            "height_m":asset.height,"radius_m":asset.radius,"levels":levels,
            "shadow":shadow,"wind_format":WIND_FORMAT,"sway":d.herb.sway()
        }),
    )
}

pub(crate) fn valley_mesh(path: &Path, mesh: &Mesh, scale: f32) -> Result<()> {
    let mut bytes =
        Vec::with_capacity(8 + mesh.vertices.len() * cooked::STRIDE + mesh.indices.len() * 4);
    bytes.extend((mesh.vertices.len() as u32).to_le_bytes());
    bytes.extend((mesh.indices.len() as u32).to_le_bytes());
    for v in &mesh.vertices {
        bytes.extend(cooked::encode(v, scale));
    }
    for index in &mesh.indices {
        bytes.extend(index.to_le_bytes());
    }
    fs::write(path, bytes)?;
    Ok(())
}

/// Preserve catalog order even when multiple growth forms share a material.
pub fn valley(materials: &Path, out: &Path) -> Result<()> {
    fs::create_dir_all(out)?;
    let mut prototypes = Vec::with_capacity(cooked::tree::COUNT);
    let mut coverage = [[0.; 4]; Preset::ALL.len()];
    let mut surfaces = Vec::new();
    for preset in Preset::ALL {
        let maps = Maps::load(materials, &preset.design()?.species.material)?;
        coverage[preset as usize] = maps.shadow_coverage();
        surfaces.push(maps.surfaces());
        maps.valley(out, preset.name())?;
    }
    for id in cooked::tree::PrototypeId::all() {
        let tree = grow(&id.design()?)?;
        let (a, shadow) = build_asset_with_shadow(&tree, coverage[id.species() as usize])?;
        let key = id.key();
        // Isolated ornamental trees retain their authored dimensions.
        // Stand trees retain both between-seed and between-site variation.
        let scale = if id.stand().is_some() {
            cooked::tree::STAND_SCALE.recip()
        } else {
            2.85 / a.height
        };
        for (lod, l) in a.lods.iter().enumerate() {
            for (kind, mesh) in cooked::tree::PARTS.into_iter().zip([&l.wood, &l.foliage]) {
                if mesh.indices.is_empty() {
                    return Err(format!("empty {kind} in {key}").into());
                }
                valley_mesh(&out.join(format!("{key}-{lod}-{kind}.mesh")), mesh, scale)?;
            }
        }
        let mut cooked = cook_tree(TreeSource::Generated(
            &a,
            surfaces[id.species() as usize].clone(),
        ))?;
        cooked.canopy.rescale(scale)?;
        fs::write(out.join(format!("{key}.canopy")), cooked.canopy.encode())?;
        let triangles = a.lods.each_ref().map(|l| l.triangles());
        let shadow_triangles = shadow.indices.len() / 3;
        valley_mesh(&out.join(format!("{key}-shadow.mesh")), &shadow, scale)?;
        println!("{key} {triangles:?} shadow {shadow_triangles}");
        prototypes.push(cooked::tree::Entry {
            key,
            seed: tree.config().seed,
            radius: a.collider.radius * scale,
            triangles,
            shadow_triangles,
        });
    }
    if out.join("quiver-0-trunk.mesh").try_exists()? {
        scan::valley(out)?;
    }
    let catalog = cooked::tree::Catalog {
        version: GENERATOR_VERSION,
        prototypes,
    };
    catalog.radii()?;
    json_file(&out.join("trees.json"), &catalog)?;
    Ok(())
}
