#[path = "support/project.rs"]
#[allow(dead_code)]
mod project;
use project::{Project, Result};
use sashiko_renderer::pbr::{BakedLighting, ProbeShOrder};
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

fn middle_irradiance(dir: &Path, scene: &Value) -> Result<f32> {
    let objects = dir.join("objects");
    let index = sashiko_renderer::pbr::SurfaceLightmapIndex::from_bytes(&fs::read(
        objects.join(scene["baked"]["index"]["hash"].as_str().unwrap()),
    )?)?;
    let maps = index.load([0], None, |hash| {
        Ok(fs::read(objects.join(
            sashiko_asset::Digest::from_sha256(*hash).to_string(),
        ))?)
    })?;
    let bytes = maps.pages()[0].rgba32f();
    let number = |texel: usize, component: usize| {
        let at = texel * 16 + component * 4;
        f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    };
    let data = number(0, 2) as usize;
    let origin = number(1, 0) as usize;
    let pitch = number(1, 1) as usize;
    let x = number(2, 0) as usize / 2;
    let y = number(2, 1) as usize / 2;
    Ok(number(data + origin + y * pitch + x, 0))
}

fn check_probe_reuse(d: &Path, input: &Value) -> Result {
    let mut recipe = input.clone();
    let run = |recipe: &Value, irradiance: &str, reflection: &str| -> Result<Value> {
        fs::write(d.join("probe-test.json"), serde_json::to_vec(recipe)?)?;
        let out = cook(d, &["bake-lighting", "out", "probe-test.json"])?;
        let log = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{log}");
        assert!(
            log.contains(&format!("irradiance probes: {irradiance}")),
            "{log}"
        );
        assert!(
            log.contains(&format!("reflection probes: {reflection}")),
            "{log}"
        );
        Ok(serde_json::from_slice(&fs::read(
            d.join("out/scene.json"),
        )?)?)
    };
    recipe["lighting_bake"]["rays_per_texel"] = json!(1024);
    let first = run(&recipe, "reused", "reused")?;
    // Repacking the receiver does not change the triangles used by transport.
    recipe["lighting_bake"]["texels_per_metre"] = json!(8);
    recipe["lighting_bake"]["tile_metres"] = json!(1);
    let repacked = run(&recipe, "reused", "reused")?;
    assert_ne!(
        first["placements"].as_array().unwrap().len(),
        repacked["placements"].as_array().unwrap().len()
    );
    recipe["lighting_bake"]["irradiance_probes"]["sh_order"] = json!("l2");
    let second = run(&recipe, "baked", "reused")?;
    assert_ne!(first["baked"]["diffuse"], second["baked"]["diffuse"]);
    assert_eq!(
        first["baked"]["reflections"],
        second["baked"]["reflections"]
    );
    recipe["lighting_bake"]["reflection_probes"]["spacing_metres"] = json!(2.5);
    let third = run(&recipe, "reused", "baked")?;
    // Corrupt a referenced capture and an independent cook record.
    let capture = third["baked"]["reflections"]["captures"][0]["radiance_depth"]["hash"]
        .as_str()
        .unwrap();
    fs::write(d.join("out/objects").join(capture), b"invalid")?;
    let record = d.join("out/lighting-inputs/probe-cache/irradiance.json");
    fs::write(record, b"truncated")?;
    assert_eq!(third, run(&recipe, "baked", "baked")?);
    recipe["sun_lux"] = json!(12);
    run(&recipe, "baked", "baked")?;
    Ok(())
}

// Check the physical footprint of a real baked edge, including mesh/LOD UV
// lookup and the receiver rectangle used by the shader.
#[test]
fn baked_metric_edges_follow_each_placements_world_size() -> Result {
    use glam::{Mat4, Vec2, Vec3};
    use sashiko_asset::{MeshBlob, scene::ScenePackage};

    let Project(ref d) = Project::new()?;
    let (mut source, mut recipe) = floor_fixture(d)?;
    let mut data = fs::read(d.join("geometry.bin"))?;
    for (i, [x, y]) in [[-2f32, -2.], [-2., 2.], [2., 2.], [2., -2.]]
        .into_iter()
        .enumerate()
    {
        for (offset, attr) in [(0, [x, y, 0.]), (48, [0., 0., -1.])] {
            for (j, v) in attr.into_iter().enumerate() {
                let at = offset + 12 * i + 4 * j;
                data[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    fs::write(d.join("wall.bin"), data)?;
    source["buffers"][0]["uri"] = json!("wall.bin");
    source["accessors"][0]["min"] = json!([-2, -2, 0]);
    source["accessors"][0]["max"] = json!([2, 2, 0]);
    source["nodes"] = json!([
        {"mesh":0,"scale":[0.25,0.25,0.25]},
        {"mesh":0,"scale":[0.375,0.375,0.375],"translation":[3,0,0]},
        {"mesh":0,"translation":[8,0,0]},
        {"mesh":0,"matrix":[-0.5,0,0,0,0.25,1,0,0,0,0,1,0,14,0,0,1]}
    ]);
    source["scenes"][0]["nodes"] = json!([0, 1, 2, 3]);
    fs::write(d.join("wall.gltf"), serde_json::to_vec(&source)?)?;
    recipe["lighting_bake"] =
        json!({"adaptive_surface_density":false,"metric_charts":true,"rays_per_texel":1});
    fs::write(d.join("metric.json"), serde_json::to_vec(&recipe)?)?;
    success(cook(d, &["scene", "wall.gltf", "metric.json", "metric"])?);
    let preview: Value = serde_json::from_slice(&success(cook(
        d,
        &["preview-lighting", "metric", "metric.json"],
    )?))?;
    let scene: ScenePackage = serde_json::from_slice(&fs::read(d.join("metric/scene.json"))?)?;
    let baked = scene.baked.as_ref().unwrap();
    let load = |blob: &sashiko_asset::BlobRef| {
        fs::read(d.join("metric/objects").join(blob.hash.to_string()))
    };
    assert_eq!(scene.placements.len(), 4);
    let mut widths = Vec::new();
    for (i, p) in scene.placements.iter().enumerate() {
        let r = scene.primitives[p.primitive].mesh;
        let m = MeshBlob::decode(&load(&r)?)?;
        let bytes = load(&baked.mesh_uvs[&r.hash])?;
        let extent = &preview["entries"][i]["extent"];
        let size = Vec2::new(
            extent[0].as_f64().unwrap() as f32,
            extent[1].as_f64().unwrap() as f32,
        );
        widths.push(size.x);
        let transform = Mat4::from_cols_array_2d(&p.transform);
        for tri in m.indices.as_chunks::<3>().0 {
            let world = tri
                .map(|v| transform.transform_point3(Vec3::from(m.vertices[v as usize].position)));
            let uv = tri.map(|v| {
                let at = v as usize * 8;
                Vec2::new(
                    f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()),
                    f32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()),
                ) * size
            });
            for k in 0..3 {
                let j = (k + 1) % 3;
                let texels = uv[k].distance(uv[j]);
                let wanted = 16. * world[k].distance(world[j]);
                // A strict area floor may add a whole row or column when
                // normalized f32 coordinates round just under the target.
                // One extra texel on each rectangle axis bounds the length
                // increase by the normalized edge length.
                let quantization = ((uv[k] - uv[j]) / size).length();
                assert!(
                    texels + 0.001 >= wanted && texels <= wanted + quantization + 0.001,
                    "placement {i}: measured {texels} texels for {wanted}, allowance {quantization}"
                );
            }
        }
    }
    assert!(widths[0] < widths[1] && widths[1] < widths[2]);
    assert_eq!(preview["entries"][3]["min"], json!([12.5, -2., 0.]));
    assert_eq!(preview["entries"][3]["max"], json!([15.5, 2., 0.]));
    Ok(())
}

#[test]
fn oversized_wall_keeps_original_lod_bounds_across_its_pages() -> Result {
    let Project(ref d) = Project::new()?;
    let (mut gltf, mut recipe) = floor_fixture(d)?;
    let mut data = fs::read(d.join("geometry.bin"))?;
    for (i, [x, y]) in [[-40f32, 0.], [-40., 0.25], [40., 0.25], [40., 0.]]
        .into_iter()
        .enumerate()
    {
        for (offset, attr) in [(0, [x, y, 0.]), (48, [0., 0., -1.])] {
            for (j, v) in attr.into_iter().enumerate() {
                let at = offset + 12 * i + 4 * j;
                data[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    fs::write(d.join("geometry.bin"), data)?;
    gltf["accessors"][0]["min"] = json!([-40, 0, 0]);
    gltf["accessors"][0]["max"] = json!([40, 0.25, 0]);
    fs::write(d.join("high.gltf"), serde_json::to_vec(&gltf)?)?;
    gltf["accessors"][2]["count"] = json!(3);
    fs::write(d.join("low.gltf"), serde_json::to_vec(&gltf)?)?;
    recipe["reduced_gltf"] = json!({"path":"low.gltf","min_pixels":256});
    recipe["lighting_bake"] = json!({"adaptive_surface_density":false,"metric_charts":true,"texels_per_metre":32,"rays_per_texel":1,
        "irradiance_probes":{"spacing_metres":8,"max_depth":1},
        "reflection_probes":{"spacing_metres":20,"max_probes":1}});
    fs::write(d.join("metric.json"), serde_json::to_vec(&recipe)?)?;
    success(cook(d, &["scene", "high.gltf", "metric.json", "out"])?);
    let scene = sashiko_asset::scene::ScenePackage::open(&d.join("out"))?;
    assert!(scene.placements.len() > 1);
    let bounds = scene.placements[0].lod_world_bounds.unwrap();
    assert!(bounds[0][0] <= -40. && bounds[1][0] >= 40.);
    assert!(
        scene
            .placements
            .iter()
            .all(|p| p.lod_world_bounds == Some(bounds) && p.lightmap.is_some())
    );
    Ok(())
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
fn lighting_volume_does_not_clip_receivers_and_failed_recook_preserves_scene() -> Result {
    let Project(ref d) = Project::new()?;
    let (gltf, mut recipe) = floor_fixture(d)?;
    fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    success(cook(d, &["scene", "floor.gltf", "recipe.json", "out"])?);
    let estimate = |d: &Path| -> Result<Value> {
        Ok(serde_json::from_slice(&success(cook(
            d,
            &["preview-lighting", "out", "recipe.json"],
        )?))?)
    };
    let before = estimate(d)?;
    assert_eq!(before["rays_per_texel"], 1024);
    assert!(
        before["adaptive_surface_density"]["pilot_points"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(before["entries"][0]["method"], "lightmap");
    assert_eq!(
        before["irradiance_probes"],
        json!({"spacing_metres":0.75, "max_depth":5, "sh_order":"l2"})
    );
    recipe["lighting_bake"] = json!({"adaptive_surface_density":false,"tile_metres":2,"texels_per_metre":4,"rays_per_texel":128,
        "irradiance_probes":{"sh_order":"l1","spacing_metres":1.5},
        "reflection_probes":{"method":"supported","spacing_metres":2,"max_probes":1,"repair":true},
        "volumes":[{"name":"near","min":[-2,-1,-2],"max":[0,1,0],"multiplier":2},
                   {"name":"detail","min":[-1.4,-1,-1.4],"max":[-0.6,1,-0.6],"multiplier":3}]});
    fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    let quality = estimate(d)?;
    assert_eq!(quality["rays_per_texel"], 128);
    assert!(quality["adaptive_surface_density"].is_null());
    assert_eq!(quality["reflection_probes"]["max_probes"], 1);
    let entries = quality["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().all(|v| v["method"] == "lightmap"));
    assert_eq!(entries.iter().filter(|v| v["multiplier"] == 3.).count(), 1);
    assert_eq!(entries.iter().filter(|v| v["multiplier"] == 1.).count(), 3);
    success(cook(d, &["scene", "floor.gltf", "recipe.json", "out"])?);
    let output = d.join("out/scene.json");
    let original = fs::read(&output)?;
    let scene: Value = serde_json::from_slice(&original)?;
    let probe_order = |scene: &Value| -> Result<ProbeShOrder> {
        let hash = scene["baked"]["diffuse"]["hash"].as_str().unwrap();
        Ok(BakedLighting::from_bytes(&fs::read(d.join("out/objects").join(hash))?)?.sh_order())
    };
    let catalog = &scene["baked"]["reflections"];
    let captures = catalog["captures"].as_array().unwrap();
    assert_eq!(captures.len(), 1);
    assert_eq!(captures[0]["position"][1], 1.5);
    let blob = &captures[0]["radiance_depth"];
    let bytes = fs::read(d.join("out/objects").join(blob["hash"].as_str().unwrap()))?;
    assert_eq!(bytes.len() as u64, blob["size"].as_u64().unwrap());
    use sashiko_renderer::pbr::ReflectionProbes;
    assert_eq!(bytes.len(), ReflectionProbes::CAPTURE_BYTES);
    let pixels = ReflectionProbes::decode_capture(&bytes)?;
    assert!(
        pixels[..128 * 64 * 16]
            .as_chunks::<16>()
            .0
            .iter()
            .any(|p| f32::from_le_bytes(p[12..].try_into().unwrap()) > 1.)
    );
    assert_eq!(probe_order(&scene)?, ProbeShOrder::L1);
    assert_eq!(quality["irradiance_probes"]["max_depth"], 5);
    let open_sky = middle_irradiance(&d.join("out"), &scene)?;
    assert!(open_sky > 0.);
    assert_eq!(scene["placements"].as_array().unwrap().len(), 4);
    assert!(
        scene["placements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["lightmap"].is_u64())
    );
    assert_eq!(quality, estimate(d)?);
    let original_recipe = recipe.clone();
    for (key, invalid) in [("resident_probes", 33), ("blended_probes", 5)] {
        let mut bad = recipe.clone();
        bad["lighting_bake"]["reflection_probes"][key] = json!(invalid);
        fs::write(d.join("recipe.json"), serde_json::to_vec(&bad)?)?;
        assert!(
            !cook(d, &["preview-lighting", "out", "recipe.json"])?
                .status
                .success()
        );
        assert_eq!(fs::read(&output)?, original);
    }
    recipe["lighting_bake"]["surface_budget_bytes"] = json!(1);
    fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    let fail = cook(d, &["bake-lighting", "out", "recipe.json"])?;
    assert!(!fail.status.success());
    assert!(String::from_utf8_lossy(&fail.stderr).contains("budget"));
    assert_eq!(fs::read(&output)?, original);
    for invalid_policy in [
        json!({"irradiance_probes":{"spacing_metres":0}}),
        json!({"irradiance_probes":{"max_depth":11}}),
        json!({"irradiance_probes":{"sh_order":"l3"}}),
        json!({"rays_per_texel":0}),
    ] {
        recipe["lighting_bake"] = invalid_policy;
        fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
        assert!(
            !cook(d, &["preview-lighting", "out", "recipe.json"])?
                .status
                .success()
        );
        assert!(
            !cook(d, &["bake-lighting", "out", "recipe.json"])?
                .status
                .success()
        );
        assert_eq!(fs::read(&output)?, original);
    }
    // Start from the original combined scene cook, then use the rebake CLI.
    check_probe_reuse(d, &original_recipe)?;
    recipe["lighting_bake"] = json!({});
    fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    success(cook(d, &["bake-lighting", "out", "recipe.json"])?);
    assert_eq!(estimate(d)?, before);
    let final_scene: Value = serde_json::from_slice(&fs::read(output)?)?;
    assert_eq!(probe_order(&final_scene)?, ProbeShOrder::L2);
    assert_eq!(final_scene["placements"].as_array().unwrap().len(), 1);

    // A black ceiling above the quality volume still participates in transport.
    let mut blocked = gltf.clone();
    blocked["materials"].as_array_mut().unwrap().push(json!({"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[0,0,0,1],"metallicFactor":0}}));
    let mut ceiling = gltf["meshes"][0].clone();
    ceiling["primitives"][0]["material"] = json!(1);
    blocked["meshes"].as_array_mut().unwrap().push(ceiling);
    blocked["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"mesh":1,"translation":[0,0.25,0],"scale":[2,-1,-2]}));
    blocked["scenes"][0]["nodes"] = json!([0, 1]);
    fs::write(d.join("blocked.gltf"), serde_json::to_vec(&blocked)?)?;
    recipe["lighting_bake"] = json!({"adaptive_surface_density":false,"tile_metres":2,"texels_per_metre":4,"probe_primitives":[1],
        "volumes":[{"name":"near","min":[-1.8,-0.1,-1.8],"max":[-0.2,0.1,-0.2],"multiplier":3}]});
    fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    success(cook(
        d,
        &["scene", "blocked.gltf", "recipe.json", "blocked"],
    )?);
    let shaded = serde_json::from_slice(&fs::read(d.join("blocked/scene.json"))?)?;
    assert!(middle_irradiance(&d.join("blocked"), &shaded)? < open_sky * 0.5);
    blocked["nodes"][1]["translation"] = json!([0, 0.75, 0]);
    fs::write(d.join("blocked.gltf"), serde_json::to_vec(&blocked)?)?;
    let changed = cook(d, &["scene", "blocked.gltf", "recipe.json", "blocked"])?;
    let log = String::from_utf8_lossy(&changed.stderr);
    assert!(changed.status.success(), "{log}");
    assert!(log.contains("joint probes: baked"), "{log}");
    let placed: Value = serde_json::from_slice(&fs::read(d.join("blocked/scene.json"))?)?;
    recipe.as_object_mut().unwrap().remove("views");
    fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    let no_views = cook(d, &["scene", "blocked.gltf", "recipe.json", "blocked"])?;
    let log = String::from_utf8_lossy(&no_views.stderr);
    assert!(
        no_views.status.success() && log.contains("joint probes: reused"),
        "{log}"
    );
    let scene_file = d.join("blocked/scene.json");
    let committed = fs::read(&scene_file)?;
    let no_views: Value = serde_json::from_slice(&committed)?;
    assert_eq!(placed["baked"], no_views["baked"]);
    recipe["lighting_bake"]["probe_budget"] = json!({"resident_bytes":4096});
    fs::write(d.join("recipe.json"), serde_json::to_vec(&recipe)?)?;
    let rejected = cook(d, &["bake-probes", "blocked", "recipe.json"])?;
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("minimum probe layout"));
    assert_eq!(fs::read(&scene_file)?, committed);
    Ok(())
}
#[test]
fn adaptive_receiver_splits_under_a_canopy_and_repeats_from_source() -> Result {
    let Project(ref d) = Project::new()?;
    let (mut gltf, mut recipe) = floor_fixture(d)?;
    // Two copies of the same large receiver, only the first one has a canopy.
    gltf["nodes"] = json!([
        {"mesh":0,"scale":[4,1,1]},
        {"mesh":0,"scale":[4,1,1],"translation":[0,0,30]},
        {"mesh":0,"translation":[4.1,0.45,0]}
    ]);
    gltf["materials"][0]["doubleSided"] = json!(true);
    gltf["scenes"][0]["nodes"] = json!([0, 1, 2]);
    fs::write(d.join("adaptive.gltf"), serde_json::to_vec(&gltf)?)?;
    fs::write(d.join("unlit.json"), serde_json::to_vec(&recipe)?)?;
    success(cook(d, &["scene", "adaptive.gltf", "unlit.json", "out"])?);
    recipe["lighting_bake"] = json!({"rays_per_texel":1,"irradiance_probes":{"max_depth":1},
        "reflection_probes":{"max_probes":1,"spacing_metres":16}
    });
    // An override in a preview must feed the pilot without publishing sky objects.
    fs::write(d.join("sky.rgba16f"), [0x00, 0x3c].repeat(2 * 2 * 4))?;
    recipe["lighting_sky"] =
        json!({"width":2,"height":2,"mip_levels":1,"data":"sky.rgba16f","scale":2});
    fs::write(d.join("adaptive.json"), serde_json::to_vec(&recipe)?)?;
    let manifest = d.join("out/scene.json");
    let original = fs::read(&manifest)?;
    let objects = || fs::read_dir(d.join("out/objects")).map(Iterator::count);
    let original_objects = objects()?;
    let report: Value = serde_json::from_slice(&success(cook(
        d,
        &["preview-lighting", "out", "adaptive.json"],
    )?))?;
    assert_eq!(fs::read(&manifest)?, original);
    assert_eq!(objects()?, original_objects);
    let entries = report["entries"].as_array().unwrap();
    let tiers = |id: u64| {
        entries
            .iter()
            .filter(move |e| e["source_placement"] == id)
            .map(|e| e["multiplier"].as_f64().unwrap())
            .collect::<Vec<_>>()
    };
    let covered = tiers(0);
    assert!(
        covered.contains(&0.25) && covered.iter().any(|&x| x > 0.25),
        "{covered:?}"
    );
    assert_eq!(tiers(1), vec![0.25]);
    assert!(entries.iter().all(|e| e["back_lightmap"] == true));
    let footprints = report["surface_audit"]["placements"].as_array().unwrap();
    for footprint in footprints {
        let id = footprint["placement"].as_u64().unwrap() as usize;
        assert_eq!(
            footprint["target_texels_per_metre"],
            32. * entries[id]["multiplier"].as_f64().unwrap()
        );
    }
    assert!(
        footprints
            .iter()
            .all(|f| f["high"]["below_target_faces"] == 0
                && f["first_overlapping_faces"]["high"].is_null())
    );
    success(cook(d, &["bake-lighting", "out", "adaptive.json"])?);
    let baked = fs::read(&manifest)?;
    let scene: Value = serde_json::from_slice(&baked)?;
    assert_eq!(scene["placements"].as_array().unwrap().len(), entries.len());
    success(cook(d, &["bake-lighting", "out", "adaptive.json"])?);
    assert_eq!(fs::read(&manifest)?, baked);
    // An independently simplified canopy changes the pilot signal. All
    // subdivided placements must still switch using the original LOD bounds.
    gltf["accessors"][2]["count"] = json!(3);
    fs::write(d.join("reduced.gltf"), serde_json::to_vec(&gltf)?)?;
    recipe["reduced_gltf"] = json!({"path":"reduced.gltf","min_pixels":256});
    fs::write(d.join("lod.json"), serde_json::to_vec(&recipe)?)?;
    success(cook(d, &["scene", "adaptive.gltf", "lod.json", "lod"])?);
    let low: Value = serde_json::from_slice(&fs::read(d.join("lod/scene.json"))?)?;
    let preview: Value =
        serde_json::from_slice(&success(cook(d, &["preview-lighting", "lod", "lod.json"])?))?;
    let mut cuts = 0;
    for entry in preview["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["source_placement"] == 0)
    {
        let id = entry["placement"].as_u64().unwrap() as usize;
        let bounds = &low["placements"][id]["lod_world_bounds"];
        assert!(bounds[0][0].as_f64().unwrap() <= -8.);
        assert!(bounds[1][0].as_f64().unwrap() >= 8.);
        assert_eq!(bounds, &low["placements"][0]["lod_world_bounds"]);
        cuts += 1;
    }
    assert!(cuts > 1);
    Ok(())
}
