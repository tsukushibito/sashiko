//! Exercise the installed command boundary without a network, GPU or nested Cargo.
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

fn repo() -> PathBuf {
    std::env::current_dir()
        .unwrap()
        .ancestors()
        .nth(2)
        .unwrap()
        .to_owned()
}

struct Fixture(PathBuf);
impl Fixture {
    fn new(manifest: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "sashiko cli {}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("Cargo.toml"),
            "[package]\nname='fixture'\nversion='1.0.0'\n",
        )
        .unwrap();
        fs::write(path.join("sashiko.toml"), manifest).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn request(cwd: &Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_sashiko"))
        .current_dir(cwd)
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    let result: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"));
    assert_eq!(output.status.success(), success, "{result}");
    assert_eq!(result["ok"], success, "{result}");
    if !success {
        assert!(result["error"].is_string(), "{result}");
    }
    result
}

#[test]
fn shared_target_lists_examples_from_the_invoking_workspace() {
    let f = Fixture::new("version=1\nname='fixture'");
    let other = f.0.join("worktree");
    let manifest = other.join("tools/sashiko-cli");
    fs::create_dir_all(&manifest).unwrap();
    fs::write(other.join("Cargo.toml"), "[workspace]\nmembers=[]\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sashiko"))
        .current_dir(repo())
        .env("CARGO_MANIFEST_DIR", manifest)
        .args(["list", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["projects"], serde_json::json!([]));
}

#[test]
fn workspace_and_nested_discovery_are_consistent() {
    let a = request(&repo(), &["list"], true);
    let projects = a["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    assert!(projects.iter().any(|p| p["name"] == "terrain-walk"));
    let example = projects
        .iter()
        .find(|p| p["name"] == "echoes-of-the-valley")
        .unwrap();
    assert_eq!(example["name"], "echoes-of-the-valley");
    assert_eq!(example["qa"]["default"], "play");
    assert!(example["profile"]["presets"]["forest-flight"].is_string());
    let sub = repo().join("examples/echoes-of-the-valley/src");
    let b = request(&sub, &["list"], true);
    assert_eq!(b["projects"].as_array().unwrap().len(), 1);
    assert_eq!(b["projects"][0]["name"], example["name"]);
    let c = request(
        &sub,
        &[
            "list",
            "--project",
            "../../../verification/scenes/physics/sashiko.toml",
        ],
        true,
    );
    assert_eq!(c["projects"][0]["name"], "physics-lab");
    assert!(c["projects"][0]["qa"].is_null());
    let verification = request(&sub, &["list", "--verification"], true);
    let checks = verification["projects"].as_array().unwrap();
    assert!(!checks.iter().any(|v| v["name"] == example["name"]));
    assert!(checks.iter().any(|v| v["name"] == c["projects"][0]["name"]));
    let frame = checks.iter().find(|v| v["name"] == "frame-scene").unwrap();
    assert_eq!(frame["qa"]["default"], "cut");
    assert!(frame["profile"]["presets"]["cut"].is_string());
    request(&sub, &["list", "--project", "..", "--verification"], false);
}

#[test]
fn external_metadata_does_not_execute_recipes_or_require_a_checkout() {
    let f = Fixture::new("version=1\nname='fixture'\n[run]\n[cook]\nscript='input.py'");
    let nested = f.0.join("src");
    fs::create_dir(&nested).unwrap();
    fs::write(
        f.0.join("input.py"),
        "raise RuntimeError('discovery must not run scripts')",
    )
    .unwrap();
    let result = request(&nested, &["list"], true);
    assert_eq!(result["projects"][0]["name"], "fixture");
    let missing = request(&nested, &["inspect"], false);
    assert!(missing["error"].as_str().unwrap().contains("[inspect]"));
    request(&nested, &["profile", "run", "bad"], false);
    request(&nested, &["--project", "missing", "list"], false);
    request(&nested, &["--help"], true);
    request(&nested, &["unknown-operation"], false);
}

#[test]
fn invalid_metadata_and_escaping_recipes_fail_before_any_build() {
    for manifest in [
        "version=2\nname='fixture'",
        "version=1\nname='other'",
        "version=1\nname='fixture'\nextra=true",
        "version=1\nname='fixture'\n[run]\narg=[]",
        "version=1\nname='fixture'\n[cook]\nscript='../other.py'",
        "version=1\nname='fixture'\n[package]\nscript='Cargo.toml'\nresult='../other'",
        "version=1\nname='fixture'\n[qa]\nfeatures=[]\ndefault='missing'\nscenarios={}",
        "version=1\nname='fixture'\n[profile]\nmodes={frame=[]}\npresets={test='missing.toml'}",
    ] {
        let f = Fixture::new(manifest);
        request(&f.0, &["list"], false);
    }
}

#[test]
fn invalid_presets_and_unsupported_modes_do_not_launch_a_host() {
    let cwd = repo().join("examples/echoes-of-the-valley");
    for args in [
        vec!["profile", "run", "invalid"],
        vec!["profile", "run", "valley-tour", "--mode", "nope"],
        vec!["profile", "run", "valley-tour", "--mode=tracy", "--memory"],
        vec!["profile", "run", "valley-tour", "--recipe", "foo"],
        vec![
            "profile",
            "run",
            "valley-tour",
            "--mode",
            "frame",
            "--mode=baseline",
        ],
    ] {
        request(&cwd, &args, false);
    }
}

#[test]
fn studio_capture_cannot_target_an_existing_edit_case() {
    for flags in [vec!["--studio-check", "out"], vec!["--studio-check=out"]] {
        let mut args = vec!["terrain", "edit", "--workspace", "keep", "--"];
        args.extend(flags);
        let result = request(&repo().join("examples/terrain-walk"), &args, false);
        assert!(
            result["error"]
                .as_str()
                .unwrap()
                .contains("without --workspace")
        );
    }
}
