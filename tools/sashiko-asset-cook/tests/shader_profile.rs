use sashiko_renderer::{
    passes::{
        froxel::{FroxelPrograms, FroxelSettings},
        output::OutputFragment,
    },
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
    let mut settings = serde_json::json!({"neutral_tone_map":true});
    if !cook {
        settings["froxel"] = serde_json::json!({"page_budget":0});
    }
    fs::write(
        &profile,
        serde_json::to_vec(
            &serde_json::json!({"targets":[{"backends":["vulkan"],"settings":settings}]}),
        )?,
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
    let format = ShaderFormat::SpirV;
    let read = |name: &str| -> Result<_, Box<dyn Error>> {
        Ok(fs::read(root.join(asset_path(&manifest, format, name)?))?)
    };
    let fragment = OutputFragment::ToneNeutral;
    let bytes = read(fragment.module())?;
    if cook {
        fragment.import(format, &bytes)?;
    } else {
        module(format, fragment.module(), &bytes, &[])?;
        let fog = FroxelSettings::default();
        FroxelPrograms::import(fog.with_capacity(1, 0)?, format, read)?;
        // A package for zero additional pages cannot service a nonzero budget.
        assert!(FroxelPrograms::import(fog.with_capacity(1, 1)?, format, read).is_err());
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
