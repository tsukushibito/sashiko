use super::*;

#[test]
fn required_scene_and_appearance_extensions_are_reported() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let names = [
        "KHR_lights_punctual",
        "KHR_materials_unlit",
        "KHR_materials_transmission",
        "KHR_materials_volume",
        "KHR_materials_dispersion",
        "KHR_materials_iridescence",
        "KHR_materials_anisotropy",
        "KHR_materials_diffuse_transmission",
        "KHR_materials_variants",
        "KHR_animation_pointer",
        "KHR_node_visibility",
        "KHR_xmp_json_ld",
    ];
    let mut m = character();
    let d = &mut m.json;
    d["extensionsRequired"] = json!(names);
    d["extensionsUsed"] = json!(names);
    d["extensions"] =
        json!({"KHR_lights_punctual":{"lights":[{"name":"Sun","type":"directional"}]}});
    d["nodes"][0]["extensions"] = json!({"KHR_lights_punctual":{"light":0}});
    d["materials"] = json!([{"name":"Glass","extensions":{"KHR_materials_transmission":{"transmissionFactor":1}}}]);
    d["meshes"][0]["primitives"][0]["material"] = 0.into();
    d["animations"][0]["samplers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"input":100,"output":101}));
    d["animations"][0]["channels"].as_array_mut().unwrap().push(json!({
        "sampler":3, "target":{"path":"pointer","extensions":{"KHR_animation_pointer":{"pointer":"/materials/0/pbrMetallicRoughness/baseColorFactor"}}}
    }));
    let (asset, report) = m.cook(tmp, true, 1., &[])?;
    assert!(asset.clips.contains_key("Wave"));
    let notes = report["notes"].as_array().unwrap();
    for name in names {
        let messages: Vec<_> = notes
            .iter()
            .map(|n| n["message"].as_str().unwrap())
            .filter(|s| s.contains(name))
            .collect();
        assert_eq!(messages.len(), 1, "{name}: {messages:?}");
        assert!(messages[0].contains("marked required"));
        if name == "KHR_materials_transmission" {
            assert!(messages[0].contains("Glass"));
        }
    }
    assert!(notes.iter().any(|n| n["message"] == "Skipped light Sun."));
    Ok(())
}

#[test]
fn required_decoders_and_unknown_extensions_still_fail() -> Result<()> {
    let mut m = quad();
    for (name, hint) in [
        ("EXT_texture_webp", "Export"),
        ("KHR_texture_basisu", "Export"),
        ("KHR_draco_mesh_compression", "Export"),
        ("EXT_meshopt_compression", "Export"),
        ("KHR_materials_pbrSpecularGlossiness", "metallic-roughness"),
        ("KHR_materials_unknown", "unsupported"),
    ] {
        m.json["extensionsRequired"] = json!([name]);
        let error = document::parse(&m.bytes(true)?, &mut Vec::new())
            .unwrap_err()
            .to_string();
        assert!(error.contains(name) && error.contains(hint), "{error}");
    }
    Ok(())
}

#[test]
fn optional_texture_sources_need_a_core_fallback() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    fs::write(tmp.join("silk.png"), png(4, 42)?)?;
    let baseline = textured().cook(tmp, false, 1., &[])?.0;
    for name in ["EXT_texture_webp", "KHR_texture_basisu"] {
        let mut m = textured();
        m.json["extensionsUsed"] = json!([name]);
        m.json["images"]
            .as_array_mut()
            .unwrap()
            .push(json!({"uri":"unavailable.bin"}));
        m.json["textures"][0] = json!({"name":"Weave","extensions":{(name):{"source":1}}});
        let error = m.cook(tmp, false, 1., &[]).unwrap_err().to_string();
        for text in ["Weave", name, "core source"] {
            assert!(error.contains(text), "{error}");
        }
        m.json["textures"][0]["source"] = 99.into();
        let error = m.cook(tmp, true, 1., &[]).unwrap_err().to_string();
        assert!(error.contains(name) && error.contains("Weave"), "{error}");
        m.json["textures"][0]["source"] = 0.into();
        let (asset, report) = m.cook(tmp, true, 1., &[])?;
        assert_eq!(asset, baseline);
        let notes = report["notes"].to_string();
        assert_eq!(notes.matches(name).count(), 1);
        assert!(
            notes.contains("Weave") && notes.contains("core source"),
            "{notes}"
        );
    }
    Ok(())
}

#[test]
fn glb_uses_only_the_declared_length() -> Result<()> {
    let mut bytes = quad().bytes(true)?;
    let original = document::parse(&bytes, &mut Vec::new())?.blob;
    let len = bytes.len();
    assert!(document::parse(&bytes[..len - 1], &mut Vec::new()).is_err());
    bytes.extend_from_slice(b"trailing file data");
    assert_eq!(document::parse(&bytes, &mut Vec::new())?.blob, original);
    bytes[8..12].copy_from_slice(&11u32.to_le_bytes());
    assert!(document::parse(&bytes, &mut Vec::new()).is_err());
    Ok(())
}

#[test]
fn only_referenced_accessors_need_valid_storage() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = quad();
    let baseline = m.cook(tmp, false, 1., &[])?.0;
    let accessors = m.json["accessors"].as_array_mut().unwrap();
    accessors.insert(0, json!({"bufferView":999}));
    accessors.push(json!({"bufferView":1,"count":99,"type":"VEC3","componentType":5126}));
    m.json["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = 1.into();
    assert_eq!(m.cook(tmp, false, 1., &[])?.0, baseline);
    for bad in [0, 2] {
        m.json["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = bad.into();
        assert!(m.cook(tmp, false, 1., &[]).is_err());
    }
    Ok(())
}

#[test]
fn unaligned_positions_without_bounds_and_sparse_overrides_are_checked() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = Model::new();
    let mut bytes = vec![0];
    for row in [[0f32, 0., 0.], [2., 0., 0.], [0., 0., 0.]] {
        bytes.extend(row.into_iter().flat_map(f32::to_le_bytes));
        bytes.push(0);
    }
    let pos = m.add("VEC3", 5126, 3, &bytes);
    let indices = m.view(&[0, 2, 0]);
    let mut values = vec![0];
    values.extend([0f32, 2., 0.].into_iter().flat_map(f32::to_le_bytes));
    let values = m.view(&values);
    let normals = m.add("VEC3", 5120, 3, &[0, 0, 127].repeat(3));
    let d = &mut m.json;
    d["bufferViews"][0]["byteStride"] = 13.into();
    d["accessors"][pos]["byteOffset"] = 1.into();
    d["accessors"][pos]["sparse"] = json!({"count":1,
        "indices":{"bufferView":indices,"byteOffset":1,"componentType":5123},
        "values":{"bufferView":values,"byteOffset":1}});
    d["bufferViews"][3]["byteStride"] = 3.into();
    d["accessors"][normals]["normalized"] = true.into();
    d["meshes"][0]["primitives"][0]["attributes"]["NORMAL"] = normals.into();
    let (asset, _) = m.cook(tmp, true, 1., &[])?;
    let mesh = MeshBlob::decode(&load(tmp, asset.primitives[0].mesh)?)?;
    assert_eq!(mesh.vertices[1].position, [2., 0., 0.]);
    assert_eq!(mesh.vertices[2].position, [0., 2., 0.]);
    for (path, bad) in [
        ("/bufferViews/0/byteStride", 11),
        ("/bufferViews/3/byteStride", 2),
        ("/bufferViews/3/byteStride", 0),
        ("/accessors/0/byteOffset", 3),
        ("/accessors/0/sparse/indices/byteOffset", 2),
        ("/accessors/0/sparse/values/byteOffset", 2),
    ] {
        let previous = m.json.pointer(path).unwrap().clone();
        *m.json.pointer_mut(path).unwrap() = bad.into();
        assert!(m.cook(tmp, true, 1., &[]).is_err(), "{path}");
        *m.json.pointer_mut(path).unwrap() = previous;
    }
    Ok(())
}

#[test]
fn equal_key_times_take_the_later_value_but_decreasing_times_fail() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = quad();
    let times = m.floats("SCALAR", &[[0.], [0.25], [0.25], [0.5]]);
    let output = m.floats("VEC3", &[[0.; 3], [1.; 3], [2.; 3], [3.; 3]]);
    m.json["animations"] = json!([{"name":"Jump","samplers":[{"input":times,"output":output}],
        "channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}]}]);
    let (asset, _) = m.cook(tmp, true, 1., &[])?;
    let rest = RestSkeleton::decode(&load(tmp, asset.rig.unwrap())?)?;
    let mut poses = vec![rest.joints[0].local; 31];
    LocalTracks::decode(&load(tmp, asset.clips["Jump"])?)?.expand(
        &rest.joints,
        &mut poses,
        |p| p,
    )?;
    assert!(poses[14].translation[0] < 1.);
    assert_eq!(poses[15].translation, [2.; 3]);
    assert!(poses[16].translation[0] > 2.);
    let decreasing = m.floats("SCALAR", &[[0.], [0.25], [0.125], [0.5]]);
    m.json["animations"][0]["samplers"][0]["input"] = decreasing.into();
    let error = m.cook(tmp, true, 1., &[]).unwrap_err().to_string();
    assert!(error.contains("nondecreasing"), "{error}");
    Ok(())
}
