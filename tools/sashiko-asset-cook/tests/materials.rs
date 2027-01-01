//! Imported extensions and authored surfaces use the same ordered map table.
use sashiko_asset_renderer::RenderImage;
#[path = "support/project.rs"]
#[allow(dead_code)]
mod project;
use project::{Project, Result};
use sashiko_asset::{ObjectStore, scene::ScenePackage};
use sashiko_asset_renderer::scene::SceneLoad;
use sashiko_material::{Channel, Operation, SampleKind};
use sashiko_material_cook::ReferenceShading;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cook(root: &Path, doc: &Value, recipe: &Value) -> Result<Output> {
    fs::write(
        root.join("source/comparison.gltf"),
        serde_json::to_vec(doc)?,
    )?;
    fs::write(root.join("recipe.json"), serde_json::to_vec(recipe)?)?;
    Ok(Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
        .current_dir(root)
        .env("SASHIKO_TEXTURE_ENCODER", "cpu")
        .args(["scene", "source/comparison.gltf", "recipe.json", "scene"])
        .output()?)
}

fn inputs(root: &Path) -> Result<(Value, Value)> {
    let mut doc: Value = serde_json::from_slice(&fs::read(root.join("source/comparison.gltf"))?)?;
    doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_1"] = json!(2);
    let extensions: Value = serde_json::from_str(include_str!("materials/extensions.json"))?;
    let mut required: Vec<_> = extensions.as_object().unwrap().keys().cloned().collect();
    required.push("KHR_texture_transform".into());
    doc["extensionsRequired"] = json!(required);
    doc["extensionsUsed"] = json!(required);
    let m = &mut doc["materials"][0];
    m["pbrMetallicRoughness"]["metallicRoughnessTexture"] = json!({"index":1});
    m["occlusionTexture"] = json!({"index":2,"strength":0.4,"extensions":{"KHR_texture_transform":{"texCoord":1,"offset":[0.12,0.2],"scale":[-2,3],"rotation":0.5}}});
    m["extensions"] = extensions;
    Ok((
        doc,
        serde_json::from_str(include_str!("materials/recipe.json"))?,
    ))
}

#[test]
fn gltf_layers_channel_selection_and_uv_layout_reach_shader_planning() -> Result {
    let Project(ref root) = Project::new()?;
    let (doc, recipe) = inputs(root)?;
    let cooked = cook(root, &doc, &recipe)?;
    assert!(
        cooked.status.success(),
        "{}",
        String::from_utf8_lossy(&cooked.stderr)
    );
    let dir = root.join("scene");
    let package = ScenePackage::open(&dir)?;
    let store = ObjectStore::new(&dir);
    let p = &package.primitives[0];
    let mesh = store.load(&p.mesh)?;
    assert!(mesh.mesh()?.vertices.iter().all(|v| v.uv1 == Some(v.uv)));
    let bytes = store.load(&p.material)?;
    assert!(bytes.starts_with(b"RMATL003"));
    let t = bytes.material()?;
    assert!(t.uses_uv1());
    assert!(p.images.len() > 4);
    assert_eq!(p.images.len(), t.maps().len());
    assert_eq!(t.coverage().maps, 1);
    let [
        Operation::Surface(s),
        Operation::Sheen { roughness, .. },
        Operation::Coat {
            base,
            weight,
            roughness: coat,
            normal: Some(_),
        },
    ] = t.operations()
    else {
        panic!("expected coated fabric")
    };
    assert_eq!(*base, 1);
    assert_eq!(s.roughness.sample.unwrap().1, Channel::G);
    assert_eq!(s.metallic.sample.unwrap().1, Channel::B);
    assert_eq!(s.specular.sample.unwrap().1, Channel::A);
    assert_eq!(s.specular.sample, roughness.sample);
    assert_eq!(weight.sample.unwrap().1, Channel::R);
    assert_eq!(coat.sample.unwrap().1, Channel::G);
    assert_eq!(weight.sample.unwrap().0, coat.sample.unwrap().0);
    let ao = s.ao.sample.unwrap().0;
    assert_ne!(ao, s.metallic.sample.unwrap().0);
    let uv = t.maps()[ao].texture.uv;
    assert_eq!(uv.set, 1);
    assert_eq!(uv.scale, [-2., 3.]);
    assert_eq!(uv.offset, [0.12, 0.2]);
    assert_eq!(uv.rotation, 0.5);
    assert_eq!(
        t.maps()[s.specular_color.sample.unwrap().0].kind,
        SampleKind::Srgb
    );
    for (map, image) in t.maps().iter().zip(&p.images) {
        store.load(image)?.image()?.map_desc(map)?;
    }
    let surface = t
        .reference()
        .evaluate(
            &t.instantiate(),
            [[0.; 2]; 2],
            Default::default(),
            |binding, _| {
                if binding.texture.uv.set == 1 {
                    [0.5; 4]
                } else {
                    [1.; 4]
                }
            },
        )?
        .unwrap();
    assert!((surface.ao - 0.8).abs() < 1e-6);
    assert!((surface.emission_nits[0] - 3. * (1. - 0.3 * 0.04)).abs() < 0.02);
    let load = SceneLoad::open(&dir, "front", [640, 360])?;
    assert_eq!(load.material_templates().count(), 1);
    let plan = Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
        .args([
            "shader",
            "material-plan",
            "--backend",
            "vulkan",
            "--profile",
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/materials/profile.json"))
        .arg("--scene")
        .arg(dir)
        .output()?;
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let jobs: Value = serde_json::from_slice(&plan.stdout)?;
    assert!(
        jobs.as_object()
            .unwrap()
            .keys()
            .any(|name| name.contains(&t.shader_key().to_string()))
    );
    Ok(())
}

#[test]
fn sampled_fit_survives_distribution_and_enumerates_both_runtime_programs() -> Result {
    let Project(ref root) = Project::new()?;
    let (doc, mut recipe) = inputs(root)?;
    recipe["material_overrides"] = json!({"0":"source/detail.material.json"});
    let authored = json!({"version":1,"nodes":[{"op":"surface","material":{
        "base_color":{"texture":{"image":"paint.png"},"factor":[1,1,1]},
        "ior":1.68, "roughness":0.87,
        "detail_normal":{"texture":{"image":"cutout.png","uv":{"set":1}},
          "scale":1.0,"encoding":"xy"}, "detail_weight":0.002
    }}],"output":0});
    fs::write(
        root.join("source/detail.material.json"),
        serde_json::to_vec(&authored)?,
    )?;
    let cooked = cook(root, &doc, &recipe)?;
    assert!(
        cooked.status.success(),
        "{}",
        String::from_utf8_lossy(&cooked.stderr)
    );
    let dir = root.join("scene");
    let package = ScenePackage::open(&dir)?;
    let store = ObjectStore::new(&dir);
    let part = &package.primitives[0];
    let object = store.load(&part.material)?;
    let levels = object.material_lods()?;
    let report = levels.report();
    assert_eq!(
        report.decision,
        sashiko_material::LodDecision::Automatic,
        "{report:?}"
    );
    assert!(report.error.unwrap().within_budget());
    assert_eq!(part.images.len(), 2);
    assert_eq!(levels.distant_maps(), &[0]);
    assert!(!levels.distant().unwrap().uses_uv1());
    let load = SceneLoad::open(&dir, "front", [640, 360])?;
    assert_eq!(load.material_templates().count(), 2);
    let plan = Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
        .args([
            "shader",
            "material-plan",
            "--backend",
            "vulkan",
            "--profile",
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/materials/profile.json"))
        .arg("--scene")
        .arg(dir)
        .output()?;
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let jobs: Value = serde_json::from_slice(&plan.stdout)?;
    for t in levels.templates() {
        assert!(
            jobs.as_object()
                .unwrap()
                .keys()
                .any(|s| s.contains(&t.shader_key().to_string()))
        );
    }
    Ok(())
}

#[test]
fn standalone_material_cook_assesses_actual_mips_and_preserves_publication_on_failure() -> Result {
    let Project(ref root) = Project::new()?;
    let source = root.join("source");
    let graph = root.join("sample.material.json");
    let path = source.join("height.rgba");
    let cooked = root.join("sample.rmat");
    let mut material = json!({"version":1, "nodes":[{"op":"surface","material":{
        "normal":{"texture":{"image":"height.rgba"}},"roughness":0.85
    }}],"output":0});
    fs::write(&graph, serde_json::to_vec(&material)?)?;
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
            .arg("material")
            .arg(&graph)
            .arg(&source)
            .arg(&cooked)
            .output()
    };
    let mut mip = [128u32, 128, 2]
        .map(u32::to_le_bytes)
        .as_flattened()
        .to_vec();
    mip.extend([230, 180, 200, 255].repeat(128 * 128));
    mip.extend([128, 128, 255, 255].repeat(64 * 64));
    fs::write(&path, &mip)?;
    let fit = run()?;
    assert!(
        fit.status.success(),
        "{}",
        String::from_utf8_lossy(&fit.stderr)
    );
    let report: Value = serde_json::from_slice(&fit.stdout)?;
    assert_eq!(report["decision"], "automatic");
    let blob = sashiko_asset::MaterialBlob::decode(&fs::read(&cooked)?)?;
    assert!(blob.lods().distant().unwrap().maps().is_empty());
    material["nodes"][0]["material"]["normal"]["texture"]["sampler"] = json!({"mip":null});
    fs::write(&graph, serde_json::to_vec(&material)?)?;
    let base_only = run()?;
    let report: Value = serde_json::from_slice(&base_only.stdout)?;
    assert_eq!(report["decision"], "error_limit");
    let previous = fs::read(&cooked)?;
    fs::write(path, &mip[..mip.len() - 1])?;
    assert!(!run()?.status.success());
    assert_eq!(fs::read(&cooked)?, previous);
    Ok(())
}

#[test]
fn authored_override_recooks_and_validation_rejects_bad_bindings() -> Result {
    let Project(ref root) = Project::new()?;
    let (mut doc, mut recipe) = inputs(root)?;
    let mut bad = doc.clone();
    bad["extensionsRequired"] = json!(["KHR_materials_pbrSpecularGlossiness"]);
    let output = cook(root, &bad, &recipe)?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("metallic-roughness"));
    bad = doc.clone();
    bad["materials"][0]["extensions"]["KHR_materials_specular"]["specularTexture"]["index"] =
        json!(99);
    assert!(!cook(root, &bad, &recipe)?.status.success());
    bad = doc.clone();
    bad["materials"][0]["normalTexture"]["index"] = json!(99);
    assert!(!cook(root, &bad, &recipe)?.status.success());
    doc["meshes"][0]["primitives"][0]["attributes"]
        .as_object_mut()
        .unwrap()
        .remove("TEXCOORD_1");
    assert!(cook(root, &doc, &recipe)?.status.success());
    let scene = root.join("scene");
    let package = ScenePackage::open(&scene)?;
    let mesh = ObjectStore::new(&scene).load(&package.primitives[0].mesh)?;
    assert!(mesh.mesh()?.vertices.iter().all(|v| v.uv1 == Some([0.; 2])));
    recipe["material_overrides"] = json!({"0":"source/stripe.material.json"});
    let path = root.join("source/stripe.material.json");
    let mut authored = json!({"version":1,"nodes":[{"op":"surface","material":{
        "ao":{"texture":{"image":"paint.png"},"factor":1.0},
        "ior":{"scope":"material","parameter":"resin","default":1.45}
    }}],"output":0});
    fs::write(&path, serde_json::to_vec(&authored)?)?;
    let cooked = cook(root, &doc, &recipe)?;
    assert!(
        cooked.status.success(),
        "{}",
        String::from_utf8_lossy(&cooked.stderr)
    );
    let dir = root.join("scene");
    let scene = ScenePackage::open(&dir)?;
    let p = &scene.primitives[0];
    assert_eq!(p.images.len(), 1);
    let store = ObjectStore::new(&dir);
    let bytes = store.load(&p.material)?;
    let t = bytes.material()?;
    assert_eq!(t.parameters()[0].name, "resin");
    assert!(!t.uses_uv1());
    assert!(store.load(&p.mesh)?.mesh()?.vertices[0].uv1.is_none());
    authored["nodes"][0]["material"]["ao"]["texture"]["image"] = json!("../recipe.json");
    fs::write(path, serde_json::to_vec(&authored)?)?;
    assert!(!cook(root, &doc, &recipe)?.status.success());
    Ok(())
}
