//! Resolve application profiles and publish their selected standard shader assets.
mod material;
mod package;

use crate::{Error, store::Scratch};
use sashiko_material_cook::shader_plan::{ShaderSettings, plan};
use sashiko_renderer_pbr::shader_assets::ShaderFormat;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

type ModuleMap = BTreeMap<String, String>;
const USAGE: &str = "shader plan|cook|package|material-plan|material --profile FILE [--profile FILE ...] --backend vulkan|d3d12|webgpu [--material FILE ...] [--scene COOKED_DIR ...] [--output DIR] [--source DIR (package)] [--sdk DIR (cook or material)] [--diagnostic MODE (native material only)]";

// An installed tool resolves its own resources before any checkout fallback.
fn shader_cooker() -> Result<PathBuf, Error> {
    if let Some(path) = std::env::var_os("SASHIKO_SHADER_COOK") {
        return Ok(path.into());
    }
    let exe = std::env::current_exe()?;
    let tool = Path::new("tools/sashiko-asset-cook/shaders/cook.py");
    if let Some(root) = exe.parent().and_then(Path::parent) {
        let installed = root.join(tool);
        if installed.is_file() {
            return Ok(installed);
        }
    }
    let dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.ends_with("tools/sashiko-asset-cook"))
        .unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    let source = dir.join("shaders/cook.py");
    if source.is_file() {
        return Ok(source);
    }
    Err("shader cooker missing, install its resources or set SASHIKO_SHADER_COOK".into())
}

fn backend(name: &str) -> Result<ShaderFormat, String> {
    [ShaderFormat::SpirV, ShaderFormat::Dxil, ShaderFormat::Wgsl]
        .into_iter()
        .find(|f| f.asset_directory() == name)
        .ok_or_else(|| format!("unknown shader backend {name}"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    targets: Vec<Target>,
    #[serde(default)]
    materials: BTreeMap<String, sashiko_material::MaterialGraph>,
    /// Also prepare the projected variant of these receivers. Ground
    /// receivers use the immutable, fully paged substrate.
    #[serde(default)]
    decal_receivers: Vec<String>,
    /// Include Vulkan clip-distance alternatives for material-specific VSM
    /// vertices, in addition to the portable fragment-clipped path.
    #[serde(default)]
    virtual_shadow_clip_distance: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    backends: Vec<String>,
    settings: ShaderSettings,
    /// Omit to register every structure in this profile.
    materials: Option<Vec<String>>,
}

struct Selection {
    settings: ShaderSettings,
    materials: BTreeMap<String, sashiko_material::MaterialGraph>,
    clip_distance: bool,
}

fn read_profiles(files: &[&Path], format: ShaderFormat) -> Result<Vec<Selection>, Error> {
    let mut settings = Vec::new();
    for file in files {
        let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut profile: Profile =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                .map_err(|e| format!("{}: {e}", file.display()))?;
        for name in profile.decal_receivers {
            let graph = profile
                .materials
                .get(&name)
                .ok_or_else(|| format!("{}: unknown decal receiver {name}", file.display()))?;
            let variant = graph
                .paged_ground()
                .unwrap_or_else(|| graph.clone())
                .layer(sashiko_material::Layer::decals());
            if profile
                .materials
                .insert(format!("{name}_decals"), variant)
                .is_some()
            {
                return Err(format!("{}: duplicate decal variant {name}", file.display()).into());
            }
        }
        let start = settings.len();
        for target in profile.targets {
            let mut matches = false;
            for name in &target.backends {
                matches |= backend(name)? == format;
            }
            if matches {
                let materials = match target.materials {
                    None => profile.materials.clone(),
                    Some(names) => {
                        let mut selected = BTreeMap::new();
                        for name in names {
                            let graph = profile.materials.get(&name).ok_or_else(|| {
                                format!("{}: unknown material {name}", file.display())
                            })?;
                            selected.insert(name, graph.clone());
                        }
                        selected
                    }
                };
                settings.push(Selection {
                    settings: target.settings,
                    materials,
                    clip_distance: profile.virtual_shadow_clip_distance
                        && format == ShaderFormat::SpirV,
                });
            }
        }
        if settings.len() == start {
            return Err(format!(
                "{} has no {} target",
                file.display(),
                format.asset_directory()
            )
            .into());
        }
    }
    Ok(settings)
}

pub(super) fn run(args: &[OsString]) -> Result<(), Error> {
    let (operation, flags) = args.split_first().ok_or(USAGE)?;
    let operation = operation.to_str().ok_or(USAGE)?;
    let specialize = matches!(operation, "material" | "material-plan");
    let with_inputs = specialize || operation == "cook";
    let mut materials = Vec::new();
    let mut scenes = Vec::new();
    let mut sdk = None;
    let mut diagnostic = None;
    let mut profiles = Vec::new();
    let (mut format, mut output, mut source) = (None, None, None);
    let (pairs, remainder) = flags.as_chunks::<2>();
    for pair in pairs {
        let value = Path::new(&pair[1]);
        match pair[0].to_str() {
            Some("--diagnostic") if operation == "material" && diagnostic.is_none() => {
                diagnostic = Some(material::Diagnostic::parse(pair[1].to_str().ok_or(USAGE)?)?);
            }
            Some("--profile") => profiles.push(value),
            Some("--material") if with_inputs => materials.push(value),
            Some("--scene") if with_inputs => scenes.push(value),
            Some("--sdk") if matches!(operation, "material" | "cook") && sdk.is_none() => {
                sdk = Some(value)
            }
            Some("--backend") if format.is_none() => {
                format = Some(backend(pair[1].to_str().ok_or(USAGE)?)?)
            }
            Some("--output")
                if output.is_none() && matches!(operation, "cook" | "package" | "material") =>
            {
                output = Some(value)
            }
            Some("--source") if source.is_none() && operation == "package" => source = Some(value),
            _ => return Err(USAGE.into()),
        }
    }
    if !remainder.is_empty() || profiles.is_empty() {
        return Err(USAGE.into());
    }
    let format = format.ok_or(USAGE)?;
    let targets = read_profiles(&profiles, format)?;
    if specialize {
        if diagnostic.is_some() && format == ShaderFormat::Wgsl {
            return Err("material diagnostics require a native backend".into());
        }
        let jobs = material::prepare(format, targets, &materials, &scenes, diagnostic)?;
        return match operation {
            "material-plan" => jobs.print(),
            _ => jobs.cook(format, output.ok_or(USAGE)?, sdk),
        };
    }
    let plan = plan(format, targets.iter().map(|t| &t.settings))?;
    let manifest = &plan.modules;
    match operation {
        "plan" => println!("{}", serde_json::to_string_pretty(manifest)?),
        "package" => package::write(format, manifest, source.ok_or(USAGE)?, output.ok_or(USAGE)?)?,
        "cook" => {
            let output = output.ok_or(USAGE)?;
            // Plan material layouts before starting any compiler. The browser
            // budget error must identify the offending asset even without DXC.
            let include_materials = !materials.is_empty()
                || !scenes.is_empty()
                || targets.iter().any(|t| !t.materials.is_empty());
            let jobs = include_materials
                .then(|| material::prepare(format, targets, &materials, &scenes, None))
                .transpose()?;
            let mut compiler_flags = Vec::new();
            if let Some(path) = sdk {
                compiler_flags.extend([std::ffi::OsStr::new("--sdk"), path.as_os_str()]);
            }
            // The selection stays WebGPU-specific. Only DXC's output format changes.
            let native = if format == ShaderFormat::Wgsl {
                ShaderFormat::SpirV
            } else {
                format
            };
            let inputs: ModuleMap = manifest
                .keys()
                .map(|name| (name.clone(), format!("{name}.{}", native.extension())))
                .collect();
            let scratch = Scratch::new(&std::env::temp_dir())?;
            let plan = scratch.0.join("plan.json");
            fs::write(&plan, serde_json::to_vec(&inputs)?)?;
            let script = shader_cooker()?;
            let python = std::env::var_os("PYTHON")
                .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into());
            let status = Command::new(python)
                .arg("-B")
                .arg(&script)
                .arg("--backend")
                .arg(native.asset_directory())
                .arg("--plan")
                .arg(plan)
                .arg("--output")
                .arg(&scratch.0)
                .args(compiler_flags)
                .status()
                .map_err(|e| format!("starting {}: {e}", script.display()))?;
            if !status.success() {
                return Err(format!("{} exited with {status}", script.display()).into());
            }
            if format == ShaderFormat::Wgsl {
                let sdk = sdk
                    .map(Path::to_owned)
                    .or_else(|| std::env::var_os("VULKAN_SDK").map(PathBuf::from))
                    .ok_or("missing Vulkan SDK")?;
                let validator = sdk.join("Bin/spirv-val.exe");
                for (name, relative) in manifest {
                    let bytes =
                        fs::read(scratch.0.join(native.asset_directory()).join(&inputs[name]))?;
                    let dest = scratch.0.join(format.asset_directory()).join(relative);
                    let source = sashiko_wgsl::translate(
                        &bytes,
                        sashiko_wgsl::Profile::standard(name),
                        &validator,
                        &scratch.0,
                    )
                    .map_err(|e| format!("{name}: {e:#}"))?;
                    fs::create_dir_all(dest.parent().ok_or("missing shader directory")?)?;
                    fs::write(dest, source)?;
                }
            }
            package::write(format, manifest, &scratch.0, output)?;
            if let Some(jobs) = jobs {
                jobs.cook(format, output, sdk)?;
            }
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
