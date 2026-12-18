use sashiko_renderer::{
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
                .join("../../crates/sashiko-renderer/standard-shaders"),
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
#[ignore = "requires sashiko-renderer/vulkan, pinned Vulkan SDK shader compiler and Python"]
fn application_imports_freshly_cooked_shader() -> Result<(), Box<dyn Error>> {
    import_packaged(true)
}

#[test]
fn material_plan_shares_reachable_projections_and_rejects_webgpu() -> Result<(), Box<dyn Error>> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/sashiko-renderer/tests/material_graph");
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
    assert!(!plan("webgpu", 1)?.status.success());
    assert!(!plan("vulkan", 0)?.status.success());
    Ok(())
}
