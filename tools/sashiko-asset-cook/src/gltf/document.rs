use super::Result;
use gltf::{
    Document,
    json::{self, validation::Validate},
};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

fn supported(name: &str) -> bool {
    matches!(
        name,
        "KHR_materials_emissive_strength"
            | "KHR_materials_ior"
            | "KHR_materials_specular"
            | "KHR_materials_clearcoat"
            | "KHR_materials_sheen"
            | "KHR_texture_transform"
            | "KHR_mesh_quantization"
    )
}
fn label(item: &Value, i: usize) -> String {
    item["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| i.to_string(), str::to_owned)
}
fn items<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = (usize, &'a Value)> {
    v[key].as_array().into_iter().flatten().enumerate()
}

fn check_extensions(json: &Value, notes: &mut Vec<String>) -> Result<()> {
    let mut required = BTreeSet::new();
    for (_, name) in items(json, "extensionsRequired") {
        let name = name.as_str().ok_or("invalid required extension")?;
        match name {
            name if supported(name) => continue,
            "KHR_lights_punctual"
            | "KHR_materials_unlit"
            | "KHR_materials_transmission"
            | "KHR_materials_volume"
            | "KHR_materials_dispersion"
            | "KHR_materials_iridescence"
            | "KHR_materials_anisotropy"
            | "KHR_materials_diffuse_transmission"
            | "KHR_materials_variants"
            | "KHR_animation_pointer"
            | "KHR_node_visibility"
            | "KHR_xmp_json_ld" => {
                required.insert(name);
            }
            _ => {
                let hint = match name {
                    "KHR_draco_mesh_compression"
                    | "EXT_meshopt_compression"
                    | "KHR_meshopt_compression"
                    | "KHR_texture_basisu"
                    | "EXT_texture_webp" => ". Export the file without this extension.",
                    "KHR_materials_pbrSpecularGlossiness" => {
                        ". Convert the material to metallic-roughness."
                    }
                    _ => "",
                };
                return Err(format!("unsupported required extension {name}{hint}").into());
            }
        }
    }
    let mut reported = BTreeSet::new();
    for (i, texture) in items(json, "textures") {
        for name in ["EXT_texture_webp", "KHR_texture_basisu"] {
            if texture["extensions"].get(name).is_none() {
                continue;
            }
            let texture_name = label(texture, i);
            let source = texture["source"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok());
            if source.and_then(|i| json["images"].get(i)).is_none() {
                return Err(format!(
                    "texture {texture_name} uses {name} without a usable core source. Export a PNG or JPEG fallback."
                ).into());
            }
            notes.push(format!(
                "Used the core source for texture {texture_name} instead of {name}."
            ));
            reported.insert(name);
        }
    }
    for (i, m) in items(json, "materials") {
        for name in m["extensions"]
            .as_object()
            .into_iter()
            .flat_map(|ext| ext.keys())
        {
            if !supported(name) {
                let suffix = if required.contains(name.as_str()) {
                    " (marked required)"
                } else {
                    ""
                };
                notes.push(format!(
                    "Ignored {name}{suffix} on material {}.",
                    label(m, i)
                ));
                reported.insert(name.as_str());
            }
        }
    }
    for name in required {
        if reported.insert(name) {
            notes.push(format!("Ignored extension {name} marked required."));
        }
    }
    for (_, ext) in items(json, "extensionsUsed") {
        if let Some(name) = ext.as_str()
            && !supported(name)
            && reported.insert(name)
        {
            notes.push(format!("Ignored optional extension {name}."));
        }
    }
    Ok(())
}

pub(super) fn parse(bytes: &[u8], notes: &mut Vec<String>) -> Result<gltf::Gltf> {
    let (mut json, blob): (Value, _) = if bytes.starts_with(b"glTF") {
        let length =
            u32::from_le_bytes(bytes.get(8..12).ok_or("invalid GLB length")?.try_into()?) as usize;
        if !(12..=bytes.len()).contains(&length) {
            return Err("invalid GLB length".into());
        }
        let glb = gltf::binary::Glb::from_slice(&bytes[..length])?;
        (
            serde_json::from_slice(&glb.json)?,
            glb.bin.map(|v| v.into_owned()),
        )
    } else {
        (serde_json::from_slice(bytes)?, None)
    };
    check_extensions(&json, notes)?;
    for (i, camera) in items(&json, "cameras") {
        notes.push(format!("Skipped camera {}.", label(camera, i)));
    }
    for (i, light) in items(&json["extensions"]["KHR_lights_punctual"], "lights") {
        notes.push(format!("Skipped light {}.", label(light, i)));
    }
    // Animation extensions can omit the node required by gltf-json.
    if let Some(animations) = json.get_mut("animations").and_then(Value::as_array_mut) {
        for (i, a) in animations.iter_mut().enumerate() {
            let name = label(a, i);
            if let Some(channels) = a.get_mut("channels").and_then(Value::as_array_mut) {
                channels.retain(|c| {
                    let path = c["target"]["path"].as_str().unwrap_or("");
                    if matches!(path, "translation" | "rotation" | "scale" | "weights") {
                        return true;
                    }
                    notes.push(format!("Skipped {path} channel in animation {name}."));
                    false
                });
            }
        }
    }
    let mut root = referenced_accessors(json)?;
    root.extensions_required.clear();
    // gltf-json doesn't validate channel targets.
    for a in &root.animations {
        if a.channels
            .iter()
            .any(|c| c.target.node.value() >= root.nodes.len())
        {
            return Err("invalid animation target node".into());
        }
    }
    for (i, image) in root.images.iter().enumerate() {
        if image.buffer_view.is_some() && image.mime_type.is_none()
            || image.buffer_view.is_none() && image.uri.is_none()
        {
            return Err(format!("missing source or MIME type for image {i}").into());
        }
    }
    // Byte copies need no alignment. Rows checks the actual width against each stride.
    let short_strides: BTreeSet<_> = root
        .buffer_views
        .iter()
        .enumerate()
        .filter(|(_, view)| view.byte_stride.is_some_and(|s| (1..4).contains(&s.0)))
        .map(|(i, _)| format!("bufferViews[{i}].byteStride"))
        .collect();
    let mut errors = Vec::new();
    root.validate(&root, json::Path::new, &mut |path, error| {
        let path = path();
        let field = path.as_str();
        if error == json::validation::Error::Invalid && short_strides.contains(field) {
            return;
        }
        // Missing storage reads as zeros. Bounds come from the cooked vertices.
        if error == json::validation::Error::Missing
            && ((field.starts_with("accessors[") && field.ends_with("].bufferView"))
                || field.ends_with(r#"attributes["POSITION"].min"#)
                || field.ends_with(r#"attributes["POSITION"].max"#))
        {
            return;
        }
        errors.push((path, error));
    });
    if !errors.is_empty() {
        return Err(gltf::Error::Validation(errors).into());
    }
    Ok(gltf::Gltf {
        document: Document::from_json_without_validation(root),
        blob,
    })
}

// Some exporters leave incomplete accessor declarations behind. Only deserialize
// referenced entries, checking their indices before gltf-json follows POSITION.
fn referenced_accessors(mut json: Value) -> Result<json::Root> {
    let mut raw = match json.as_object_mut().and_then(|o| o.remove("accessors")) {
        Some(Value::Array(items)) => items,
        None => Vec::new(),
        _ => return Err("invalid accessors array".into()),
    };
    let mut root: json::Root = serde_json::from_value(json)?;
    let mut indices = HashMap::new();
    let mut include = |index: &mut json::Index<json::Accessor>| -> Result<()> {
        let old = index.value();
        if let Some(&new) = indices.get(&old) {
            *index = new;
            return Ok(());
        }
        let value = raw
            .get_mut(old)
            .ok_or_else(|| format!("invalid accessor index {old}"))?;
        let new = json::Index::new(u32::try_from(root.accessors.len())?);
        root.accessors.push(serde_json::from_value(value.take())?);
        indices.insert(old, new);
        *index = new;
        Ok(())
    };
    for p in root.meshes.iter_mut().flat_map(|m| &mut m.primitives) {
        for index in p.attributes.values_mut().chain(&mut p.indices) {
            include(index)?;
        }
        for target in p.targets.iter_mut().flatten() {
            for index in [
                &mut target.positions,
                &mut target.normals,
                &mut target.tangents,
            ]
            .into_iter()
            .flatten()
            {
                include(index)?;
            }
        }
    }
    for index in root
        .skins
        .iter_mut()
        .filter_map(|s| s.inverse_bind_matrices.as_mut())
    {
        include(index)?;
    }
    // A skipped animation pointer can leave its sampler and both accessors unused.
    for animation in &mut root.animations {
        let samplers = std::mem::take(&mut animation.samplers);
        let mut mapped = HashMap::new();
        for channel in &mut animation.channels {
            let index = channel.sampler.value();
            if let Some(&new) = mapped.get(&index) {
                channel.sampler = new;
                continue;
            }
            let mut sampler = samplers
                .get(index)
                .ok_or("invalid animation sampler")?
                .clone();
            include(&mut sampler.input)?;
            include(&mut sampler.output)?;
            channel.sampler = json::Index::new(u32::try_from(animation.samplers.len())?);
            mapped.insert(index, channel.sampler);
            animation.samplers.push(sampler);
        }
    }
    Ok(root)
}
