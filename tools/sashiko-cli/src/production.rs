use crate::{
    Result,
    process::{game, logged, root, script, tool},
    project::{Cook, Package, Project, Script},
};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

fn adapter(
    p: &Project,
    s: &Script,
    output: &Path,
    args: Vec<OsString>,
    json: bool,
) -> Result<PathBuf> {
    let mut cmd = script(p.file(&s.script)?);
    cmd.current_dir(&p.root)
        .args(&s.args)
        .arg(output)
        .args(args);
    logged(&mut cmd, json)?;
    let result = s
        .result
        .as_ref()
        .map_or_else(|| output.to_path_buf(), |path| output.join(path));
    if !result.exists() || !result.canonicalize()?.starts_with(output.canonicalize()?) {
        return Err(format!("expected project output at {}", result.display()).into());
    }
    Ok(result)
}

pub fn cook(p: &Project, options: crate::CookArgs, json: bool) -> Result<Value> {
    let output = std::path::absolute(options.output)?;
    let assets = match p.cook.as_ref().ok_or_else(|| p.missing("cook"))? {
        Cook::Graph(g) => {
            if !options.args.is_empty() {
                return Err("extra script arguments require a cook script".into());
            }
            let target = options.target.as_deref().unwrap_or(&g.target);
            let exe = tool("sashiko-asset-cook", "sashiko-asset-cook", &g.features)?;
            let mut cmd = Command::new(exe);
            cmd.current_dir(&p.root)
                .arg("export")
                .arg("--project")
                .arg(p.file(Path::new("sashiko-assets.toml"))?)
                .args(["--target", target])
                .arg("--output")
                .arg(&output);
            if let Some(profile) = options.profile.or_else(|| g.profile.clone()) {
                cmd.arg("--profile").arg(profile);
            }
            if options.local || !p.root.canonicalize()?.starts_with(root().canonicalize()?) {
                cmd.arg("--local");
            }
            logged(&mut cmd, json)?;
            g.result
                .as_ref()
                .map_or_else(|| output.clone(), |path| output.join(path))
        }
        Cook::Prepare(s) => {
            if options.target.is_some() || options.profile.is_some() || options.local {
                return Err("target, profile and local apply to asset graph projects".into());
            }
            adapter(p, s, &output, options.args, json)?
        }
    };
    if !assets.is_dir() || !assets.canonicalize()?.starts_with(output.canonicalize()?) {
        return Err("cook did not produce an asset directory".into());
    }
    Ok(json!({"output":output,"assets":assets}))
}

pub fn package(p: &Project, options: crate::PackageArgs, json: bool) -> Result<Value> {
    let output = std::path::absolute(options.output)?;
    let artifact = match p.package.as_ref().ok_or_else(|| p.missing("package"))? {
        Package::Game(g) => {
            if !options.args.is_empty() {
                return Err("extra arguments require a package script".into());
            }
            let assets = options
                .assets
                .ok_or("package requires --assets DIR with package.json")?;
            let recipe = assets.join("package.json");
            if !recipe.is_file() {
                return Err(format!("missing {}", recipe.display()).into());
            }
            let exe = game(p, &g.features)?;
            let mut cmd = script(root().join("tools/sashiko-cli/python/package_game.py"));
            cmd.arg("--project")
                .arg(recipe)
                .arg("--exe")
                .arg(exe)
                .arg("--output")
                .arg(&output);
            for backend in &g.backends {
                cmd.arg("--backend").arg(backend);
            }
            logged(&mut cmd, json)?;
            output.clone()
        }
        Package::Script(s) => {
            if options.assets.is_some() {
                return Err("this project's package script prepares its own assets".into());
            }
            adapter(p, s, &output, options.args, json)?
        }
    };
    Ok(json!({"output":output,"artifact":artifact}))
}
