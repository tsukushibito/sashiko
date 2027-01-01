#[path = "support/project.rs"]
#[allow(dead_code)]
mod project;

use project::{Project, Result};
use sashiko_asset_renderer::scene::RenderDdgi;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(root: &Path, output: &str, options: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
        .current_dir(root)
        .env("SASHIKO_TEXTURE_ENCODER", "cpu")
        .args(["scene", "source/narrow.gltf", "recipe.json", output])
        .args(options)
        .output()?)
}

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

#[test]
fn unavailable_gpu_uses_cpu_in_auto_mode_and_fails_in_gpu_mode() -> Result {
    let probe = |mode: &str| {
        Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
            .arg("scene-texture-encoder")
            .env("SASHIKO_TEXTURE_ENCODER", mode)
            .env("WGPU_BACKEND", "webgpu")
            .output()
    };
    let result = probe("auto")?;
    assert!(result.status.success());
    assert_eq!(std::str::from_utf8(&result.stdout)?.trim(), "cpu-texpresso");
    assert!(!probe("gpu")?.status.success());
    Ok(())
}

#[test]
fn scene_static_assets_follow_their_inputs_and_survive_failed_recooks() -> Result {
    let Project(ref root) = Project::new()?;
    let mut recipe = json!({"views":{"front":{"position":[0,0,5],"forward":[0,0,-1],"up":[0,1,0],"vertical_fov_degrees":60,"mirror_x":false}}, "sun_direction":[0,1,0], "sun_color":[1,1,1],
        "sun_lux":100000, "sky_color":[1,1,1], "shadow_resolution":16, "shadow_distance":10});
    let recipe_path = root.join("recipe.json");
    fs::write(&recipe_path, serde_json::to_vec(&recipe)?)?;
    let source = root.join("source/narrow.gltf");
    let mut model = read_json(&source)?;
    model["images"]
        .as_array_mut()
        .unwrap()
        .push(json!({"uri":"normal.png"}));
    model["textures"]
        .as_array_mut()
        .unwrap()
        .push(json!({"sampler":0,"source":1}));
    model["materials"][0]["normalTexture"] = json!({"index":1});
    fs::write(&source, serde_json::to_vec(&model)?)?;
    let options = [
        "--image-workers",
        "2",
        "--timings",
        "times.json",
        "--cache",
        "cache",
    ];
    let cached = || -> Result<(Value, Value)> {
        let res = run(root, "out", &options)?;
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        Ok((
            read_json(&root.join("out/scene.json"))?,
            read_json(&root.join("times.json"))?["conversions"].take(),
        ))
    };
    let compare_clean = || -> Result {
        let res = run(root, "reference", &["--image-workers", "1"])?;
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        assert_eq!(
            fs::read(root.join("out/scene.json"))?,
            fs::read(root.join("reference/scene.json"))?
        );
        for entry in fs::read_dir(root.join("reference/objects"))? {
            let entry = entry?;
            assert_eq!(
                fs::read(entry.path())?,
                fs::read(root.join("out/objects").join(entry.file_name()))?
            );
        }
        Ok(())
    };
    let (first, cold) = cached()?;
    assert_eq!(cold["image"]["built"], 2);
    let cold_times = read_json(&root.join("times.json"))?;
    let mesh = &cold_times["serial_cache_s"]["local_mesh"];
    assert!(mesh["prepare_inputs"].is_number());
    assert!(mesh["cache_object_publish"].is_number());
    assert!(mesh["sync_all"].is_number());
    assert!(cold_times["serial_cache_s"].get("image").is_none());
    compare_clean()?;
    let (same, warm) = cached()?;
    let warm_times = read_json(&root.join("times.json"))?;
    let mesh = &warm_times["serial_cache_s"]["local_mesh"];
    assert!(mesh["cache_object_read"].is_number());
    assert!(mesh.get("cache_object_publish").is_none());
    assert!(mesh.get("sync_all").is_none());
    assert_eq!(first, same);
    for stage in ["local_mesh", "material", "image"] {
        assert_eq!(warm[stage]["built"], 0);
    }
    recipe["sun_lux"] = json!(50000);
    fs::write(&recipe_path, serde_json::to_vec(&recipe)?)?;
    let (relit, counts) = cached()?;
    assert_ne!(relit, first);
    assert_eq!(counts, warm);
    compare_clean()?;

    fs::copy(
        root.join("source/cutout.png"),
        root.join("source/paint.png"),
    )?;
    let (repainted, counts) = cached()?;
    assert_ne!(repainted, relit);
    assert_eq!(counts["image"], json!({"built":1,"reused":1}));
    assert_eq!(counts["local_mesh"]["built"], 0);
    // The active normal makes the distant fit depend on cooked texture bytes.
    assert_eq!(counts["material"]["built"], 1);
    compare_clean()?;

    // This fixture has one normal and one emissive map, in template order.
    let maps = repainted["primitives"][0]["images"].as_array().unwrap();
    assert_eq!(maps.len(), 2);
    let hash = maps[1]["hash"].as_str().unwrap();
    fs::write(root.join("cache/objects").join(hash), b"broken")?;
    fs::remove_file(root.join("out/objects").join(hash))?;
    let (repaired, counts) = cached()?;
    assert_eq!(repaired, repainted);
    assert_eq!(counts["image"]["built"], 1);
    compare_clean()?;

    model["nodes"][0]["translation"] = json!([0, 1, 0]);
    fs::write(&source, serde_json::to_vec(&model)?)?;
    let (moved, counts) = cached()?;
    assert_ne!(moved["placements"], repaired["placements"]);
    assert_eq!(counts, warm);
    model["materials"][0]["doubleSided"] = json!(false);
    fs::write(&source, serde_json::to_vec(&model)?)?;
    let mut geometry = fs::read(root.join("source/narrow.bin"))?;
    geometry[160..164].copy_from_slice(&0.125f32.to_le_bytes());
    fs::write(root.join("source/narrow.bin"), geometry)?;
    let (edited, counts) = cached()?;
    assert_ne!(edited["primitives"], moved["primitives"]);
    assert_eq!(counts["local_mesh"]["built"], 1);
    assert_eq!(counts["material"]["built"], 1);
    assert_eq!(counts["image"]["built"], 0);
    compare_clean()?;
    fs::write(root.join("source/paint.png"), b"invalid PNG")?;
    assert!(!run(root, "out", &options)?.status.success());
    assert_eq!(read_json(&root.join("out/scene.json"))?, edited);
    Ok(())
}

#[test]
fn ddgi_geometry_is_optional_and_loads_only_the_selected_path() -> Result {
    use sashiko_asset::{ObjectStore, scene::ScenePackage};
    let Project(ref root) = Project::new()?;
    let recipe = json!({"sun_direction":[0,1,0],"sun_color":[1,1,1],"sun_lux":10,"sky_color":[0,0,0],"shadow_resolution":16,"shadow_distance":10,"ddgi_sdf":{}});
    fs::write(root.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    let res = run(root, "out", &[])?;
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    let dir = root.join("out");
    let package = ScenePackage::open(&dir)?;
    let gi = package.ddgi.unwrap();
    let path = dir.join("objects").join(gi.sdf.hash.to_string());
    let store = ObjectStore::new(&dir);
    let sdf = gi.load_sdf(&store)?;
    assert!(sdf.triangles().eq(gi.load_triangles(&store)?));
    assert_eq!(store.load(&gi.materials)?.len(), sdf.triangles().len() * 32);
    fs::write(path, b"bad")?;
    let store = ObjectStore::new(&dir);
    assert!(gi.load_sdf(&store).is_err());
    assert!(!gi.load_triangles(&store)?.is_empty());
    Ok(())
}

#[test]
fn static_commands_print_source_and_geometry_notes_once_even_on_cache_hits() -> Result {
    let Project(ref root) = Project::new()?;
    fs::write(
        root.join("recipe.json"),
        include_str!("materials/recipe.json"),
    )?;
    let path = root.join("source/narrow.gltf");
    let mut model = read_json(&path)?;
    model["nodes"] = json!([{"mesh":0},{"mesh":0,"translation":[1,0,0]}]);
    model["scenes"][0]["nodes"] = json!([0, 1]);
    model["extensionsRequired"] = json!(["KHR_lights_punctual"]);
    model["extensionsUsed"] = model["extensionsRequired"].clone();
    model["extensions"] =
        json!({"KHR_lights_punctual":{"lights":[{"name":"Lamp","type":"point"}]}});
    let primitives = model["meshes"][0]["primitives"].as_array_mut().unwrap();
    primitives[0]["attributes"] = json!({"POSITION":0, "TANGENT":2});
    primitives[0]["targets"] = json!([{"POSITION":0}]);
    primitives.push(json!({"attributes":{"POSITION":0},"mode":1}));
    fs::write(path, serde_json::to_vec(&model)?)?;

    let scene = || {
        run(
            root,
            "scene",
            &["--cache", "cache", "--timings", "times.json"],
        )
    };
    let tree = Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
        .current_dir(root)
        .args(["tree", "source/narrow.gltf", "mesh.tree"])
        .output()?;
    for output in [scene()?, scene()?, tree] {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        for message in [
            "marked required",
            "Skipped light Lamp",
            "missing TEXCOORD_0 on mesh 0 primitive 0 on node 0",
            "morph targets at rest on mesh 0 primitive 0 on node 1",
            "node 0 (Lines)",
            "tangents without NORMAL",
            "flat normals",
        ] {
            let mut lines = stderr.lines().filter(|line| line.contains(message));
            assert!(
                lines
                    .next()
                    .is_some_and(|line| line.contains("narrow.gltf")),
                "{message}: {stderr}"
            );
            assert!(lines.next().is_none(), "{stderr}");
        }
    }
    let times = read_json(&root.join("times.json"))?;
    assert_eq!(times["conversions"]["local_mesh"]["reused"], 1);
    Ok(())
}
