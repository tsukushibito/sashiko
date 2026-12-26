use sashiko_renderer_pbr::{
    passes::output::OutputFragment,
    shader_assets::{ShaderFormat, asset_path, module},
};
use std::{collections::BTreeMap, error::Error, fs, path::Path, process::Command};
fn tool() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sashiko-asset-cook"));
    command.arg("shader");
    command
}

fn import_packaged(cook: bool) -> Result<(), Box<dyn Error>> {
    let project = std::env::temp_dir().join(format!(
        "shader-import-{:016x}",
        getrandom::u64().map_err(std::io::Error::other)?
    ));
    fs::create_dir(&project)?;
    let profile = project.join("profile.json");
    fs::write(
        &profile,
        r#"{"targets":[{"backends":["vulkan"],"settings":{"neutral_tone_map":true}}]}"#,
    )?;
    let output = project.join("shaders");
    let mut command = tool();
    if cook {
        command.arg("cook");
    } else {
        command.args(["package", "--source"]).arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/sashiko-renderer-pbr/standard-shaders"),
        );
    }
    let result = command
        .args(["--backend", "vulkan", "--profile"])
        .arg(profile)
        .arg("--output")
        .arg(&output)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read_dir(&output)?.count(), 1);
    let root = output.join("vulkan");
    let manifest: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    assert_eq!(manifest.len(), 1);
    let fragment = OutputFragment::ToneNeutral;
    let path = asset_path(&manifest, ShaderFormat::SpirV, fragment.module())?;
    let bytes = fs::read(root.join(path))?;
    module(ShaderFormat::SpirV, fragment.module(), &bytes, &[])?;
    if cook {
        fragment.import(ShaderFormat::SpirV, &bytes)?;
    }
    fs::remove_dir_all(project)?;
    Ok(())
}

#[test]
#[ignore = "requires cargo xtask shaders cook"]
fn cooked_shader_application_imports_verified_package() -> Result<(), Box<dyn Error>> {
    import_packaged(false)
}

#[test]
#[ignore = "requires sashiko-renderer-pbr/vulkan, pinned Vulkan SDK shader compiler and Python"]
fn application_imports_freshly_cooked_shader() -> Result<(), Box<dyn Error>> {
    import_packaged(true)
}

#[test]
fn material_plan_shares_reachable_projections_on_all_backends() -> Result<(), Box<dyn Error>> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/sashiko-renderer-pbr/tests/material_graph");
    let plan = |api: &str, copies: usize| {
        let mut cmd = tool();
        cmd.args(["material-plan", "--backend", api, "--profile"])
            .arg(fixture.join("profile.json"));
        for _ in 0..copies {
            cmd.arg("--material")
                .arg(fixture.join("plain.material.json"));
            cmd.arg("--material")
                .arg(fixture.join("paint.material.json"));
        }
        cmd.output()
    };
    let a = plan("vulkan", 1)?;
    assert!(a.status.success(), "{}", String::from_utf8_lossy(&a.stderr));
    let modules: BTreeMap<String, String> = serde_json::from_slice(&a.stdout)?;
    let review = fs::read_to_string(fixture.join("materials-vulkan.review"))?;
    assert_eq!(
        modules.keys().map(String::as_str).collect::<Vec<_>>(),
        review
            .lines()
            .skip(1)
            .map(|row| row.split_ascii_whitespace().nth(1).unwrap())
            .collect::<Vec<_>>()
    );
    assert_eq!(a.stdout, plan("d3d12", 2)?.stdout);
    assert!(modules.values().all(|m| !m.starts_with("gbuffer")));
    assert!(
        modules
            .values()
            .any(|m| m == "shadow_transformed_small.vert")
    );
    let web = plan("webgpu", 1)?;
    assert!(
        web.status.success(),
        "{}",
        String::from_utf8_lossy(&web.stderr)
    );
    assert_eq!(web.stdout, plan("webgpu", 2)?.stdout);
    let web_modules: BTreeMap<String, String> = serde_json::from_slice(&web.stdout)?;
    let review = fs::read_to_string(fixture.join("materials-webgpu.review"))?;
    assert!(
        web_modules.keys().map(String::as_str).eq(review
            .lines()
            .skip(1)
            .map(|line| line.split_ascii_whitespace().nth(1).unwrap()))
    );
    assert!(web_modules.len() < modules.len());
    assert!(!plan("vulkan", 0)?.status.success());
    Ok(())
}

#[test]
fn webgpu_plan_reports_the_material_and_whole_fragment_budget() -> Result<(), Box<dyn Error>> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/sashiko-renderer-pbr/tests/material_graph");
    let profile = std::env::temp_dir().join(format!(
        "material-budget-{:016x}.json",
        getrandom::u64().map_err(std::io::Error::other)?
    ));
    fs::write(
        &profile,
        r#"{"targets":[{"backends":["webgpu"],"settings":{"geometry":[{"techniques":["forward_plus"],"local_lights":true}]}}]}"#,
    )?;
    let result = tool()
        .args(["material-plan", "--backend", "webgpu", "--profile"])
        .arg(&profile)
        .arg("--material")
        .arg(fixture.join("paint.material.json"))
        .output()?;
    // The combined project cook must fail at the same boundary, before
    // starting a toolchain or publishing a partial standard package.
    let output = profile.with_extension("output");
    let combined = tool()
        .args(["cook", "--backend", "webgpu", "--profile"])
        .arg(&profile)
        .arg("--output")
        .arg(&output)
        .arg("--material")
        .arg(fixture.join("paint.material.json"))
        .output()?;
    fs::remove_file(profile)?;
    assert!(!output.exists());
    assert!(!combined.status.success());
    assert_eq!(combined.stderr, result.stderr);
    assert!(!result.status.success());
    let message = String::from_utf8_lossy(&result.stderr);
    for part in [
        "paint.material.json LOD 0",
        "material 6",
        "lighting/lightmaps/fog 4",
        "shadows and lookup tables 5",
        "light tiles 2",
        "total 17, limit 16",
        "5 or fewer",
    ] {
        assert!(message.contains(part), "{message}");
    }
    Ok(())
}
