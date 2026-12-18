//! Compile just the selected modules. Only repository-reviewed entry points
//! and include files participate. Argument values and filenames never enter DXC.
use super::*;
use crate::store::Scratch;
use sha2::{Digest, Sha256};
use std::{fmt::Write, path::PathBuf, process::Command};

#[derive(Deserialize)]
struct Lock {
    files: BTreeMap<String, String>,
    dxc_arguments: Vec<String>,
}
#[derive(Deserialize)]
struct Review {
    programs_sha256: String,
    toolchain_sha256: String,
    sources: BTreeMap<String, String>,
}
fn text(path: &Path, expected: &str) -> Result<String, Error> {
    let s = fs::read_to_string(path)?.replace("\r\n", "\n");
    if digest(s.as_bytes()) != expected {
        return Err(format!("{} differs from reviewed shader source", path.display()).into());
    }
    Ok(s)
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

#[derive(Clone)]
struct Browser {
    conversion: PathBuf,
    slang: PathBuf,
    naga: PathBuf,
}

impl Browser {
    /// Translate the validated module, or its exact HLSL input for stages
    /// requiring Slang. The converter checks the WGSL ABI against SPIR-V.
    fn translate(
        &self,
        work: &Path,
        job: &Job,
        source: &Path,
        defines: &[&str],
    ) -> Result<Vec<u8>, Error> {
        let python = std::env::var_os("PYTHON").unwrap_or_else(|| "python".into());
        let status = Command::new(python)
            .arg("-B")
            .arg(&self.conversion)
            .arg(work)
            .arg(&self.naga)
            .arg(&self.slang)
            .arg(source)
            .args(defines)
            .status()?;
        if !status.success() {
            return Err(format!("WGSL translation failed for {}", job.source).into());
        }
        Ok(fs::read(work.join("module.wgsl"))?)
    }
}

#[derive(Clone)]
struct Compiler {
    dxc: PathBuf,
    validator: PathBuf,
    cross: PathBuf,
    args: Vec<String>,
    browser: Option<Browser>,
    projection: Option<std::sync::Arc<str>>,
}
impl Compiler {
    fn new(
        catalog: &Catalog,
        sdk: Option<&Path>,
        directories: &[Scratch],
        browser: Option<&Path>,
    ) -> Result<Self, Error> {
        let cooker = super::super::shader_cooker()?;
        let renderer = cooker
            .ancestors()
            .nth(4)
            .ok_or("missing shader SDK root")?
            .join("crates/sashiko-renderer");
        let root = renderer.join("shaders");
        let review: Review = serde_json::from_slice(&fs::read(
            renderer.join("src/shader_assets/standard-reviewed.json"),
        )?)?;
        text(
            &cooker.with_file_name("standard-programs.json"),
            &review.programs_sha256,
        )?;
        let lock: Lock = serde_json::from_str(&text(
            &cooker.with_file_name("dxil-toolchain.json"),
            &review.toolchain_sha256,
        )?)?;
        let sdk = sdk
            .map(Path::to_owned)
            .or_else(|| std::env::var_os("VULKAN_SDK").map(PathBuf::from))
            .ok_or("pass --sdk or set VULKAN_SDK to the pinned DXC SDK")?
            .join("Bin")
            .canonicalize()?;
        for file in [
            "dxc.exe",
            "dxcompiler.dll",
            "spirv-val.exe",
            "spirv-cross.exe",
        ] {
            let path = sdk.join(file);
            if digest(&fs::read(&path)?) != lock.files[file] {
                return Err(format!("unexpected compiler tool {}", path.display()).into());
            }
        }
        let mut inputs = BTreeMap::new();
        let sources = catalog
            .modules
            .values()
            .filter(|r| r.group == "standard" || r.group == "virtual_shadow")
            .map(|r| &r.source)
            .chain(&catalog.groups["standard"].includes)
            .chain(&catalog.groups["virtual_shadow"].includes);
        for name in sources {
            let filename = Path::new(name)
                .file_name()
                .ok_or("invalid shader filename")?;
            match inputs.insert(filename, name) {
                Some(before) if name != before => {
                    return Err(format!("ambiguous include {name}").into());
                }
                Some(_) => continue,
                None => {
                    let source = text(&root.join(name), &review.sources[name])?;
                    for work in directories {
                        fs::write(work.0.join(filename), source.as_bytes())?;
                    }
                }
            }
        }
        Ok(Self {
            dxc: sdk.join("dxc.exe"),
            validator: sdk.join("spirv-val.exe"),
            cross: sdk.join("spirv-cross.exe"),
            args: lock.dxc_arguments,
            browser: browser.map(|naga| Browser {
                conversion: cooker.with_file_name("wgsl.py"),
                slang: sdk.join("slangc.exe"),
                naga: naga.to_owned(),
            }),
            projection: None,
        })
    }
    fn run(
        &mut self,
        catalog: &Catalog,
        job: &Job,
        format: ShaderFormat,
        work: &Path,
    ) -> Result<Vec<u8>, Error> {
        let recipe = &catalog.modules[&job.source];
        let group = &catalog.groups[&recipe.group];
        if let Some(generated) = &job.include
            && self.projection.as_ref() != Some(generated)
        {
            fs::write(work.join("material_sampling.hlsli"), generated.as_bytes())?;
            self.projection = job.include.clone();
        }
        let mut cmd = Command::new(&self.dxc);
        let stage = match job.stage {
            Stage::Compute => "cs_6_0",
            Stage::Vertex => "vs_6_0",
            Stage::Fragment => "ps_6_0",
        };
        cmd.current_dir(work)
            .args(&self.args)
            .arg("-T")
            .arg(recipe.profile.as_deref().unwrap_or(stage));
        let mut defines: Vec<&str> = recipe.defines.iter().map(String::as_str).collect();
        let variant = job.variant;
        for (cond, name) in [
            (variant.layout.uv1, "SASHIKO_UV1=1"),
            (!variant.layout.uv0, "SASHIKO_NO_UV0=1"),
            (variant.layout.omit_tangent, "SASHIKO_NO_TANGENT=1"),
            (variant.pass == MaterialPass::Receiver, "SASHIKO_RECEIVER=1"),
            (
                variant.pass == MaterialPass::Motion,
                "SASHIKO_MOTION_COVERAGE=1",
            ),
            (variant.omit_parity, "SASHIKO_NO_PARITY=1"),
        ] {
            if cond {
                defines.push(name);
            }
        }
        for d in &defines {
            cmd.arg("-D").arg(d);
        }
        let source = Path::new(&recipe.source).file_name().unwrap();
        cmd.arg(source);
        if format == ShaderFormat::SpirV {
            cmd.args(&group.spirv_arguments);
        }
        if !cmd.args(["-Fo", "module"]).status()?.success() {
            return Err(format!("DXC rejected {}", job.source).into());
        }
        if format == ShaderFormat::SpirV
            && !Command::new(&self.validator)
                .current_dir(work)
                .args(["--target-env", "vulkan1.1", "module"])
                .status()?
                .success()
        {
            return Err(format!("spirv-val rejected {}", job.source).into());
        }
        if job.include.is_some() {
            let reflection = if format == ShaderFormat::SpirV {
                Command::new(&self.cross)
                    .current_dir(work)
                    .args(["module", "--reflect"])
                    .output()?
            } else {
                Command::new(&self.dxc)
                    .current_dir(work)
                    .args(["-dumpbin", "module"])
                    .output()?
            };
            if !reflection.status.success() {
                return Err(format!("failed to reflect {}", job.source).into());
            }
            reflect::check(job.variant.layout, format, &reflection.stdout)
                .map_err(|e| format!("{} material interface: {e}", job.source))?;
        }
        if let Some(web) = &self.browser {
            return web.translate(work, job, Path::new(source), &defines);
        }
        Ok(fs::read(work.join("module"))?)
    }
}

pub(super) fn compile(
    catalog: &Catalog,
    jobs: BTreeMap<String, Job>,
    format: ShaderFormat,
    output: &Path,
    sdk: Option<&Path>,
    naga: Option<&Path>,
) -> Result<(), Error> {
    let backend = format.asset_directory();
    // Match the standard cook's upper bound. Each worker owns the generated
    // include and compiler outputs. Validate the toolchain and sources once.
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(6)
        .min(jobs.len());
    let directories = (0..workers)
        .map(|_| Scratch::new(output))
        .collect::<Result<Vec<_>, _>>()?;
    let browser = (format == ShaderFormat::Wgsl).then(|| naga.unwrap_or_else(|| Path::new("naga")));
    let native = if browser.is_some() {
        ShaderFormat::SpirV
    } else {
        format
    };
    let compiler = Compiler::new(catalog, sdk, &directories, browser)?;
    let queue = std::sync::Mutex::new(Some(jobs.into_iter()));
    let stages = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for work in &directories {
            let mut compiler = compiler.clone();
            let queue = &queue;
            handles.push(scope.spawn(move || {
                let mut stages = Vec::new();
                loop {
                    let next = queue
                        .lock()
                        .map_err(|_| "material cook queue poisoned".to_owned())?
                        .as_mut()
                        .and_then(Iterator::next);
                    let Some((name, job)) = next else { break };
                    // Keep only one binary per worker in memory. The short
                    // staging path stays on the output volume for publication.
                    let stage = work.0.join(format!("stage-{}", stages.len()));
                    let result = compiler
                        .run(catalog, &job, native, &work.0)
                        .and_then(|bytes| {
                            fs::write(&stage, &bytes)?;
                            Ok(digest(&bytes))
                        });
                    match result {
                        Ok(hash) => stages.push((name, (stage, hash))),
                        Err(e) => {
                            // Allow in-flight compilers to finish but stop issuing work.
                            if let Ok(mut pending) = queue.lock() {
                                pending.take();
                            }
                            return Err(format!("{name}: {e}"));
                        }
                    }
                }
                Ok::<_, String>(stages)
            }));
        }
        let mut stages = BTreeMap::new();
        for handle in handles {
            stages.extend(
                handle
                    .join()
                    .map_err(|_| "material compiler worker panicked")??,
            );
        }
        Ok::<_, Error>(stages)
    })?;
    // A stable order makes the review independent of worker count and scheduling.
    let mut approvals = String::from("SASHIKO_MATERIAL_SHADERS_1\n");
    let destination = output.join(backend);
    for (name, (stage, hash)) in &stages {
        writeln!(approvals, "{backend} {name} {hash}")?;
        let file = destination.join(format!("{name}.{}", format.extension()));
        fs::create_dir_all(file.parent().unwrap())?;
        fs::rename(stage, file)?;
    }
    // This inventory is a review input. It is never accepted from the running game's asset root.
    let path = output.join(format!("materials-{backend}.review"));
    fs::write(&path, &approvals)?;
    println!("Review SHA-256 {}", digest(approvals.as_bytes()));
    println!(
        "{} material stages for {backend}, review {}",
        stages.len(),
        path.display()
    );
    Ok(())
}
