use super::ModuleMap;
use sashiko_renderer_pbr::shader_assets::{ShaderFormat, asset_path, verify};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, error::Error, fs, io, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn inventory(path: &Path, format: ShaderFormat) -> Result<ModuleMap> {
    match fs::read(path) {
        Ok(bytes) => {
            let records: ModuleMap = serde_json::from_slice(&bytes)?;
            for name in records.keys() {
                asset_path(&records, format, name)?;
            }
            Ok(records)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(ModuleMap::new()),
        Err(e) => Err(e.into()),
    }
}

// All files are published on the destination filesystem under the per-package lock.
fn publish(root: &Path, relative: &str, bytes: &[u8]) -> Result<()> {
    let destination = root.join(relative);
    let parent = destination.parent().unwrap();
    fs::create_dir_all(parent)?;
    if !parent.canonicalize()?.starts_with(root) {
        return Err("shader destination escapes the package".into());
    }
    Ok(crate::store::publish(&destination, bytes)?)
}

pub(super) fn write(
    format: ShaderFormat,
    selected: &ModuleMap,
    source: &Path,
    output: &Path,
) -> Result<()> {
    let backend = format.asset_directory();
    let directory = source.join(backend);
    let source = directory.canonicalize().map_err(|error| {
        format!("shader source {}: {error}. Prepare it with shader cook or cargo xtask shaders cook --backend {backend}", directory.display())
    })?;
    let root = output.join(backend);
    fs::create_dir_all(&root)?;
    let root = root.canonicalize()?;
    if source == root {
        return Err("select a package directory separate from the shader source".into());
    }
    let mut modules = Vec::with_capacity(selected.len());
    let mut digests = BTreeMap::new();
    for (name, relative) in selected {
        let path = source.join(relative);
        let data = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let digest = verify(format, name, &data).map_err(|e| format!("{name}: {e}"))?;
        digests.insert(relative, sashiko_asset::Digest::from_sha256(digest));
        modules.push((relative, data));
    }

    let lock_name = Sha256::digest(root.as_os_str().as_encoded_bytes());
    let _lock = crate::store::lock(
        &std::env::temp_dir().join(format!("sashiko-shader-package-{lock_name:x}.lock")),
    )?;
    let pending = ".scene-shader-inventory";
    let mut owned = inventory(&root.join("manifest.json"), format)?;
    owned.extend(inventory(&root.join(pending), format)?);
    owned.extend(
        selected
            .iter()
            .map(|(name, path)| (name.clone(), path.clone())),
    );
    publish(&root, pending, &serde_json::to_vec(&owned)?)?;
    for (relative, data) in modules {
        publish(&root, relative, &data)?;
    }
    publish(&root, "digests.json", &serde_json::to_vec_pretty(&digests)?)?;
    publish(
        &root,
        "manifest.json",
        &serde_json::to_vec_pretty(selected)?,
    )?;
    for (name, relative) in owned {
        if selected.contains_key(&name) {
            continue;
        }
        let path = root.join(relative);
        if path.try_exists()? {
            if !path.parent().unwrap().canonicalize()?.starts_with(&root) {
                return Err("obsolete shader path escapes the package".into());
            }
            fs::remove_file(path)?;
        }
    }
    fs::remove_file(root.join(pending))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    #[ignore = "requires cargo xtask shaders cook"]
    fn cooked_shader_repack_removes_old_variants_and_rejects_bad_input_before_publication()
    -> Result<()> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/sashiko-renderer-pbr/standard-shaders");
        let output = std::env::temp_dir().join(format!(
            "sashiko-package-test-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        let single = |name: &str| ModuleMap::from([(name.to_owned(), format!("{name}.spv"))]);
        let old = single("display_curve.frag");
        let new = single("display_agx.frag");
        let format = ShaderFormat::SpirV;
        write(format, &old, &source, &output)?;
        let root = output.join("vulkan");
        fs::write(root.join("application.txt"), b"preserve")?;
        let mut missing = new.clone();
        missing.extend(single("unknown.frag"));
        assert!(write(format, &missing, &source, &output).is_err());
        let corrupt = crate::store::Scratch::new(&std::env::temp_dir())?;
        fs::create_dir(corrupt.0.join("vulkan"))?;
        fs::write(corrupt.0.join("vulkan/display_agx.frag.spv"), b"corrupt")?;
        assert!(write(format, &new, &corrupt.0, &output).is_err());
        assert!(!root.join("display_agx.frag.spv").exists());
        assert_eq!(inventory(&root.join("manifest.json"), format)?.len(), 1);
        write(format, &new, &source, &output)?;
        assert!(!root.join("display_curve.frag.spv").exists());
        assert!(root.join("display_agx.frag.spv").is_file());
        let digests: ModuleMap = serde_json::from_slice(&fs::read(root.join("digests.json"))?)?;
        let cooked = fs::read(root.join("display_agx.frag.spv"))?;
        assert_eq!(
            digests,
            ModuleMap::from([(
                "display_agx.frag.spv".into(),
                format!("{:x}", Sha256::digest(cooked))
            )])
        );
        assert_eq!(fs::read(root.join("application.txt"))?, b"preserve");
        fs::remove_dir_all(output)?;
        Ok(())
    }
}
