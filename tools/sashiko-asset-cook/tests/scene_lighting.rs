#[path = "support/project.rs"]
#[allow(dead_code)]
mod project;
use project::{Project, Result};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cook(cwd: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
        .current_dir(cwd)
        .env("SASHIKO_BAKE_BACKEND", "cpu")
        .args(args)
        .output()?)
}
fn success(o: Output) -> Vec<u8> {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}

fn floor_fixture(d: &Path) -> Result<(Value, Value)> {
    let pos = [[-2f32, 0., -2.], [-2., 0., 2.], [2., 0., 2.], [2., 0., -2.]];
    let mut buffer = Vec::new();
    for p in pos {
        buffer.extend(p.into_iter().flat_map(f32::to_le_bytes));
    }
    for _ in 0..4 {
        buffer.extend([0f32, 1., 0.].into_iter().flat_map(f32::to_le_bytes));
    }
    buffer.extend([0u16, 1, 2, 0, 2, 3].into_iter().flat_map(u16::to_le_bytes));
    fs::write(d.join("geometry.bin"), &buffer)?;
    let gltf = json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
       "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":2,"material":0}]}],
       "materials":[{"pbrMetallicRoughness":{"metallicFactor":0.0}}],
       "buffers":[{"uri":"geometry.bin","byteLength":108}],
       "bufferViews":[{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":48},{"buffer":0,"byteOffset":96,"byteLength":12}],
       "accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[-2,0,-2],"max":[2,0,2]},
       {"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"},{"bufferView":2,"componentType":5123,"count":6,"type":"SCALAR"}]});
    fs::write(d.join("floor.gltf"), serde_json::to_vec(&gltf)?)?;
    let recipe = json!({"views":{"top":{"position":[0,5,0],"forward":[0,-1,0],"up":[0,0,-1],"vertical_fov_degrees":60,"mirror_x":false}},
       "sun_direction":[0,1,0],"sun_color":[1,1,1],"sun_lux":6,"sky_color":[1,1,1],"shadow_resolution":16,"shadow_distance":10});
    Ok((gltf, recipe))
}

#[test]
fn surface_baking_never_falls_back_or_publishes_an_unlit_recook() -> Result {
    let Project(ref d) = Project::new()?;
    let (_, mut recipe) = floor_fixture(d)?;
    let write = |name: &str, value: &Value| -> Result {
        fs::write(d.join(name), serde_json::to_vec(value)?)?;
        Ok(())
    };
    write("scene.json", &recipe)?;
    let args = ["scene", "floor.gltf", "scene.json", "out"];
    success(cook(d, &args)?);
    let path = d.join("out/scene.json");
    let before = fs::read(&path)?;
    recipe["lighting_bake"] = json!({"samples":8});
    write("scene.json", &recipe)?;
    write("policy.json", &recipe["lighting_bake"])?;
    for args in [
        args.as_slice(),
        &["bake-lighting", "out", "policy.json"],
        &["bake-budget", "out", "policy.json", "atlas"],
    ] {
        let rejected = cook(d, args)?;
        let log = String::from_utf8_lossy(&rejected.stderr);
        assert!(
            !rejected.status.success() && log.contains("Vulkan Ray Query"),
            "{log}"
        );
        assert_eq!(fs::read(&path)?, before);
        assert!(!d.join("atlas").exists());
    }
    assert!(
        !cook(d, &["preview-lighting", "out", "scene.json"])?
            .status
            .success()
    );
    #[cfg(feature = "bake-vulkan")]
    for key in [
        "metric_charts",
        "rays_per_texel",
        "volumes",
        "adaptive_surface_density",
        "tile_metres",
        "terrain_primitives",
        "surface_budget_bytes",
    ] {
        recipe["lighting_bake"] = json!({(key):1});
        write("scene.json", &recipe)?;
        write(
            "wrapper.json",
            &json!({"lighting_bake":recipe["lighting_bake"]}),
        )?;
        for args in [args.as_slice(), &["bake-lighting", "out", "wrapper.json"]] {
            let result = cook(d, args)?;
            let log = String::from_utf8_lossy(&result.stderr);
            assert!(!result.status.success() && log.contains(key), "{log}");
            assert_eq!(fs::read(&path)?, before);
        }
    }
    Ok(())
}

#[cfg(feature = "bake-vulkan")]
#[test]
#[ignore = "requires a real Vulkan Ray Query device"]
fn scene_and_both_rebake_commands_use_the_same_immutable_source() -> Result {
    let Project(ref d) = Project::new()?;
    let (_, mut recipe) = floor_fixture(d)?;
    let policy =
        json!({"samples":16,"texels_per_metre":4,"adaptive":false,"denoise":false,"bc6h":false});
    let run = |args: &[&str]| -> Result {
        success(
            Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
                .current_dir(d)
                .env("SASHIKO_BAKE_BACKEND", "vulkan-rt")
                .args(args)
                .output()?,
        );
        Ok(())
    };
    recipe["lighting_bake"] = policy.clone();
    fs::write(d.join("scene.json"), serde_json::to_vec(&recipe)?)?;
    run(&["scene", "floor.gltf", "scene.json", "out"])?;
    let path = d.join("out/scene.json");
    let first: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert!(!first["baked"]["pages"].as_array().unwrap().is_empty());
    assert!(!first["baked"]["diffuse"].is_null());
    assert!(!first["baked"]["reflections"].is_null());
    fs::write(
        d.join("wrap.json"),
        serde_json::to_vec(&json!({"lighting_bake":policy}))?,
    )?;
    run(&["bake-lighting", "out", "wrap.json"])?;
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(&path)?)?, first);
    fs::write(d.join("policy.json"), serde_json::to_vec(&policy)?)?;
    run(&["bake-budget", "out", "policy.json", "atlas"])?;
    run(&["attach-budget", "out", "atlas"])?;
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(&path)?)?, first);
    let before = fs::read(&path)?;
    fs::write(
        d.join("bad.json"),
        br#"{"lighting_bake":{"probe_budget":{"resident_bytes":4096}}}"#,
    )?;
    assert!(
        !cook(d, &["bake-probes", "out", "bad.json"])?
            .status
            .success()
    );
    assert_eq!(fs::read(&path)?, before);
    // A deployed manifest without its original scene must never be used as
    // a new transport input. The generated draw meshes may already be split.
    fs::create_dir(d.join("deployed"))?;
    fs::write(d.join("deployed/scene.json"), &before)?;
    let missing = cook(d, &["bake-lighting", "deployed", "policy.json"])?;
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("missing original lighting inputs"));
    assert_eq!(fs::read(d.join("deployed/scene.json"))?, before);
    Ok(())
}
