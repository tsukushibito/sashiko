pub mod game;
mod scan;
#[cfg(test)]
mod tests;
use crate::{Result, texture::Maps};
use sashiko_vegetation_cook::cook::{TreeSource, cook_tree};
use sashiko_vegetation_cook::{
    Mesh, cooked,
    herb::{self, HerbAsset, HerbDesign},
    tree::{GENERATOR_VERSION, Preset, TreeAsset, build_asset_with_shadow, grow},
};
use sashiko_vegetation_cook::{Recipe, tree::woodland::Specimen};
use serde_json::json;
use std::{fs, path::Path};

const WIND_FORMAT: &str = "float32x2-le, primitive order";

/// Export only the botanical specimen. Split primitives share the PBR
/// materials and texture sets. There is no game LOD or collision derivative.
pub fn pine(
    out: &Path,
    design: &sashiko_vegetation_cook::tree::pine::Design,
    model: &sashiko_vegetation_cook::tree::pine::Model,
    bank: &crate::texture::pine::Bank,
) -> Result<()> {
    use sashiko_vegetation_cook::tree::pine::Surface;
    fs::create_dir_all(out)?;
    let mut names = Vec::new();
    let mut materials = Vec::new();
    for kind in Surface::ALL.into_iter().filter(|s| !s.is_site()) {
        let m = &bank.0[kind as usize];
        let name = format!("{kind:?}").to_ascii_lowercase();
        let first = names.len();
        for (suffix, image) in [("color", &m.color), ("normal", &m.normal), ("orm", &m.orm)] {
            let file = format!("{name}-{suffix}.png");
            image.save_png(&out.join(&file))?;
            names.push(file);
        }
        materials.push(json!({
            "name": name, "doubleSided": true,
            "normalTexture": {"index": first+1},
            "occlusionTexture": {"index": first+2},
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": first}, "metallicFactor": 0.0,
                "metallicRoughnessTexture": {"index": first+2}
            }
        }));
    }
    let parts = model.surfaces().map(|(p, _)| (p.surface as usize, &p.mesh));
    let textures: Vec<_> = names.iter().map(String::as_str).collect();
    let asset = write_primitives(
        out,
        "akamatsu",
        parts,
        &textures,
        &json!(materials),
        Instances::Pine(&model.shoots),
    )?;
    let expanded_bytes = model
        .surfaces()
        .map(|(p, n)| (p.mesh.vertices.len() * 48 + p.mesh.indices.len() * 4) * n)
        .sum::<usize>();
    json_file(&out.join("preset.json"), design)?;
    json_file(
        &out.join("master.json"),
        &json!({
            "model": asset, "height_m": model.height(), "bounds_m": [model.min,model.max],
            "counts": model.counts, "triangles": model.triangles(),
            "unique_triangles":model.surfaces().map(|(p,_)|p.mesh.indices.len()/3).sum::<usize>(),
            "expanded_f32_u32_bytes": expanded_bytes,
            "geometry_bytes":fs::metadata(out.join("akamatsu.bin"))?.len(),
            "scene_bytes":fs::metadata(out.join("akamatsu.gltf"))?.len(),
            "cone_variants":model.shoots.iter().filter(|s|s.pairs==0).count(),
            "shoot_variants":model.shoots.iter().filter(|s|s.pairs>0).count(), "bud_m": model.bud, "cone_m": model.cone,
            "bark_m": model.bark, "bark_patch_m": model.bark_patch,
            "bark_axis": model.bark_axis, "roots_m": model.roots
        }),
    )
}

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
pub fn gltf(
    out: &Path,
    d: &impl serde::Serialize,
    asset: &TreeAsset,
    maps: &Maps,
    specimen: Option<&Specimen>,
) -> Result<()> {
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
    let mut levels = write_levels(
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
    let bytes = match specimen {
        Some(s) => cooked.encode_woodland(&s.library)?,
        None => cooked.encode(),
    };
    fs::write(out.join("model.tree"), bytes)?;
    let mut triangles = asset.lods.each_ref().map(|l| l.triangles()).to_vec();
    let woodland = if let Some(s) = specimen {
        let parts = std::iter::once((0, asset.lods[0].wood.as_ref()))
            .chain(s.detail.iter().map(|m| (1, m)));
        write_primitives(
            out,
            "master",
            parts,
            &textures,
            &materials,
            Instances::Woodland(s),
        )?;
        let mut keys = b"SBL1".to_vec();
        keys.extend((s.leaf_controls.len() as u32).to_le_bytes());
        for form in &s.leaf_controls {
            keys.extend((form.len() as u32).to_le_bytes());
            for leaf in form {
                floats(&mut keys, *leaf);
            }
        }
        fs::write(out.join("tree-0.blades"), keys)?;
        let l = &asset.lods[2];
        let lobes = cooked::woodland::volume::build(
            &cooked.canopy,
            &l.wood,
            &l.foliage,
            s.library.shoot_count(),
        )?;
        let middle = [(0, &lobes.wood), (1, &lobes.leaves)];
        let far = [(1, &lobes.distant)];
        let skyline = [(1, &lobes.skyline)];
        for parts in [middle.as_slice(), far.as_slice(), skyline.as_slice()] {
            let label = format!("tree-{}", levels.len());
            levels.push(write_primitives(
                out,
                &label,
                parts.iter().copied(),
                &textures,
                &materials,
                Instances::Single,
            )?);
        }
        triangles.extend(lobes.triangles());
        let mut file = std::io::BufWriter::new(fs::File::create(out.join("model.foliage"))?);
        for layer in maps.layers() {
            std::io::Write::write_all(&mut file, &layer.mips())?;
        }
        std::io::Write::flush(&mut file)?;
        Some(json!({
            "materials":"model.foliage",
            "maps":cooked::TreeMap::ALL.map(|m|json!({"role":m.suffix(),"side":m.side(),"bytes":m.mip_bytes()})),
            "original_leaves":s.leaves,
            "original":"master.gltf",
            "leaf_controls":"tree-0.blades",
            "original_triangles":s.triangles()+asset.lods[0].wood.indices.len()/3,
            "branchlets":s.library.shoot_count(),
            "forms":s.library.branches.len(),
            "coverage":"hashed",
            "representations":["individual","thinned","reduced leaves","branch tips","crown lobes","skyline"],
            "triangles":triangles,
            "shadow_views":sashiko_vegetation_cook::cook::VIEW_COUNT,
            "shadow_crown_triangles":cooked::woodland::facets::TRIANGLES,
            "errors_m":lobes.errors,
        }))
    } else {
        None
    };
    json_file(&out.join("preset.json"), d)?;
    let mut metadata = json!({"generator":GENERATOR_VERSION,"cooked":"model.tree","height_m":asset.height,
        "collider":asset.collider,"wind_format":WIND_FORMAT,"levels":levels});
    if let Some(woodland) = woodland {
        metadata["generator"] = json!(cooked::woodland::GENERATOR_VERSION);
        metadata["woodland"] = woodland;
    }
    json_file(&out.join("tree.json"), &metadata)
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
    write_primitives(
        out,
        basename,
        level.iter().copied().enumerate(),
        textures,
        materials,
        Instances::Single,
    )
}

enum Instances<'a> {
    Single,
    Pine(&'a [sashiko_vegetation_cook::tree::pine::Shoot]),
    Woodland(&'a Specimen),
}

fn write_primitives<'a>(
    out: &Path,
    basename: &str,
    parts: impl Iterator<Item = (usize, &'a Mesh)>,
    textures: &[&str],
    materials: &serde_json::Value,
    layout: Instances<'_>,
) -> Result<serde_json::Value> {
    let mut buffer = Vec::new();
    let single = matches!(layout, Instances::Single);
    let mut wind = Vec::new();
    let mut primitives = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut counts = Vec::new();
    for (material, m) in parts {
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
            if single {
                floats(&mut wind, vertex.wind);
            }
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
        // The all-ones index is reserved by glTF. Keep existing game
        // exports in their native u32 format and retain f32 attributes.
        let component = if !single && m.vertices.len() <= u16::MAX as usize {
            buffer.extend(m.indices.iter().flat_map(|&i| (i as u16).to_le_bytes()));
            5123
        } else {
            buffer.extend(m.indices.iter().flat_map(|i| i.to_le_bytes()));
            5125
        };
        views.push(json!({"buffer":0,"byteOffset":index_start,"byteLength":buffer.len()-index_start,"target":34963}));
        buffer.resize(buffer.len().next_multiple_of(4), 0);
        let attr = accessors.len();
        for (offset, format) in [(0, "VEC3"), (12, "VEC3"), (24, "VEC2"), (32, "VEC4")] {
            let mut a = json!({"bufferView":view,"byteOffset":offset,"componentType":5126,"count":m.vertices.len(),"type":format});
            if offset == 0 {
                a["min"] = json!(lo);
                a["max"] = json!(hi);
            }
            accessors.push(a);
        }
        accessors.push(json!({"bufferView":view+1,"componentType":component,"count":m.indices.len(),"type":"SCALAR"}));
        primitives.push(json!({"attributes":{"POSITION":attr,"NORMAL":attr+1,"TEXCOORD_0":attr+2,"TANGENT":attr+3},"indices":attr+4,"material":material,"mode":4}));
    }
    let file = format!("{basename}.gltf");
    let data = format!("{basename}.bin");
    let weights = format!("{basename}.wind");
    // Repeated glTF nodes reference one mesh each. Plain glTF 2.0 readers
    // can load every needle without needing a vendor instancing extension.
    let extra = match layout {
        Instances::Single => 0,
        Instances::Pine(shoots) => shoots.iter().map(|s| s.parts.len()).sum::<usize>(),
        Instances::Woodland(s) => s.detail.len(),
    };
    let main = primitives.len() - extra;
    let mut parts = primitives.into_iter();
    let mut nodes = vec![json!({"mesh":0})];
    let mut meshes = vec![json!({"primitives":parts.by_ref().take(main).collect::<Vec<_>>()})];
    let mut roots = vec![0];
    match layout {
        Instances::Single => {}
        Instances::Pine(shoots) => {
            for shoot in shoots {
                let mesh = meshes.len();
                meshes.push(json!({"primitives":parts.by_ref().take(shoot.parts.len()).collect::<Vec<_>>()}));
                for p in &shoot.placements {
                    roots.push(nodes.len());
                    nodes.push(json!({"mesh":mesh,"matrix":p.columns().as_flattened()}));
                }
            }
        }
        Instances::Woodland(s) => {
            // The common height adjustment belongs on a parent node. All
            // branchlet matrices remain ordinary glTF TRS transforms.
            for (primitive, b) in parts.zip(&s.library.branches) {
                let mesh = meshes.len();
                meshes.push(json!({"primitives":[primitive]}));
                for p in &b.placements {
                    nodes.push(json!({"mesh":mesh,"matrix":p.columns().as_flattened()}));
                }
            }
            roots.push(nodes.len());
            nodes.push(json!({"scale":[1.,s.library.scale_y,1.],"children":(1..nodes.len()).collect::<Vec<_>>()}));
        }
    }
    let mut doc = json!({
        "asset":{"version":"2.0","generator":"Sashiko Vegetation"},
        "scene":0,"scenes":[{"nodes":roots}],"nodes":nodes,
        "meshes":meshes,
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
    if single {
        fs::write(out.join(&weights), wind)?;
        json_file(&out.join(&file), &doc)?;
    } else {
        fs::write(out.join(&file), serde_json::to_vec(&doc)?)?;
    }
    let mut result = json!({"file":file,"vertices":counts});
    if single {
        result["weights"] = json!(weights);
    }
    Ok(result)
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
