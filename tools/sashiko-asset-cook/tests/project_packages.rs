use sashiko_asset::AssetPackage;
use std::{env, io::Read, process::Command};

// Run as the external game's child process in the integration scenario.
#[test]
fn package_reader() -> std::io::Result<()> {
    let Some(expected) = env::var_os("SASHIKO_TEST_TEXT") else {
        return Ok(());
    };
    let package = match env::var_os("SASHIKO_TEST_EXPORT") {
        Some(directory) => AssetPackage::open(directory)?,
        None => AssetPackage::from_env()?,
    };
    if let Some(marker) = env::var_os("SASHIKO_TEST_HOLD") {
        let marker = std::path::PathBuf::from(marker);
        std::fs::write(&marker, b"ready")?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        while !marker.with_extension("finish").exists() {
            assert!(std::time::Instant::now() < deadline, "reader timed out");
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }
    let mut text = String::new();
    package
        .open_file("text/dialogue.bin")?
        .read_to_string(&mut text)?;
    assert_eq!(text, expected.to_str().unwrap());
    assert!(package.open_file("../manifest.json").is_err());
    drop(package);
    if let Some(marker) = env::var_os("SASHIKO_TEST_HOLD") {
        std::fs::write(
            std::path::PathBuf::from(marker).with_extension("done"),
            b"read",
        )?;
    }
    Ok(())
}

#[test]
fn independent_project_and_linked_worktree() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/packages.py");
    let result = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .arg("-B")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_sashiko-asset-cook"))
        .arg(env::current_exe().unwrap())
        .status()
        .unwrap();
    assert!(result.success());
}
