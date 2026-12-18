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

struct Compiler {
    dxc: PathBuf,
    validator: PathBuf,
    cross: PathBuf,
    args: Vec<String>,
    projection: Option<std::sync::Arc<str>>,
}
impl Compiler {
    fn new(catalog: &Catalog, sdk: Option<&Path>, work: &Path) -> Result<Self, Error> {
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
                None => fs::write(
                    work.join(filename),
                    text(&root.join(name), &review.sources[name])?,
                )?,
            }
        }
        Ok(Self {
            dxc: sdk.join("dxc.exe"),
            validator: sdk.join("spirv-val.exe"),
            cross: sdk.join("spirv-cross.exe"),
            args: lock.dxc_arguments,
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
        for d in &recipe.defines {
            cmd.arg("-D").arg(d);
        }
        if job.variant.layout.uv1 {
            cmd.args(["-D", "SASHIKO_UV1=1"]);
        }
        if !job.variant.layout.uv0 {
            cmd.args(["-D", "SASHIKO_NO_UV0=1"]);
        }
        if job.variant.layout.omit_tangent {
            cmd.args(["-D", "SASHIKO_NO_TANGENT=1"]);
        }
        if job.variant.pass == MaterialPass::Receiver {
            cmd.args(["-D", "SASHIKO_RECEIVER=1"]);
        }
        if job.variant.pass == MaterialPass::Motion {
            cmd.args(["-D", "SASHIKO_MOTION_COVERAGE=1"]);
        }
        if job.variant.omit_parity {
            cmd.args(["-D", "SASHIKO_NO_PARITY=1"]);
        }
        cmd.arg(Path::new(&recipe.source).file_name().unwrap());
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
        Ok(fs::read(work.join("module"))?)
    }
}

pub(super) fn compile(
    catalog: &Catalog,
    jobs: BTreeMap<String, Job>,
    format: ShaderFormat,
    output: &Path,
    sdk: Option<&Path>,
) -> Result<(), Error> {
    let backend = format.asset_directory();
    let scratch = Scratch::new(output)?;
    let mut compiler = Compiler::new(catalog, sdk, &scratch.0)?;
    let mut approvals = String::from("SASHIKO_MATERIAL_SHADERS_1\n");
    let mut stages = Vec::new();
    for (name, job) in jobs {
        let bytes = compiler.run(catalog, &job, format, &scratch.0)?;
        writeln!(approvals, "{backend} {name} {}", digest(&bytes))?;
        stages.push((name, bytes));
    }
    let destination = output.join(backend);
    for (name, bytes) in &stages {
        let file = destination.join(format!("{name}.{}", format.extension()));
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, bytes)?;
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
