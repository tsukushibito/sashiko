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
fn application_imports_verified_package() -> Result<(), Box<dyn Error>> {
    import_packaged(false)
}

#[test]
#[ignore = "requires sashiko-renderer/vulkan, pinned Vulkan SDK shader compiler and Python"]
fn application_imports_freshly_cooked_shader() -> Result<(), Box<dyn Error>> {
    import_packaged(true)
}
