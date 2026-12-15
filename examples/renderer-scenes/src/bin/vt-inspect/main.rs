//! Headless, same-route texture residency comparison. See docs/guides/examples.md.
mod report;
mod residency;
mod trial;
mod workload;
mod validation {
    use sashiko_renderer::core as sashiko_renderer_core;
    include!("../../../../../crates/sashiko-renderer/examples/support/validation.rs");
}

use sashiko_asset::vt::Residency;
#[cfg(feature = "memory-profiling")]
use sashiko_renderer::core::measurement::CountingAllocator;
use sashiko_renderer::{core::runtime::RuntimeConfig, pipeline::PipelineResult};
use std::{path::PathBuf, time::Duration};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOC: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

const SCREEN: [u32; 2] = [1280, 720];
const DIVISOR: u32 = 8;
const TIMEOUT: Duration = Duration::from_secs(60);
const FEEDBACK: [u32; 2] = [SCREEN[0] / DIVISOR, SCREEN[1] / DIVISOR];
const FEEDBACK_BYTES: usize = (FEEDBACK[0] * FEEDBACK[1] * 4) as usize;
// reserve_transient_image prepares RGBA8 and D32 for each frame slot.
const FEEDBACK_RESERVE: u64 = 2 * residency::FRAMES.get() as u64 * FEEDBACK_BYTES as u64;
const HELP: &str = "vt-inspect --scene terrain|shared|bistro [--package DIR] --output NEW_DIR [--backend vulkan|d3d12] [--frames 300] [--repeats 1] [--budget-mib N] [--transfer-kib 2048] [--capture] [--separate-charts]";

struct Args {
    scene: String,
    output: PathBuf,
    package: Option<PathBuf>,
    backend: String,
    frames: usize,
    repeats: usize,
    budget: u64,
    transfer: u64,
    capture: bool,
    separate: bool,
}
impl Args {
    fn parse() -> PipelineResult<Self> {
        let mut args = std::env::args().skip(1);
        let mut opts = Self {
            scene: String::new(),
            output: PathBuf::new(),
            package: None,
            backend: "vulkan".into(),
            frames: 300,
            repeats: 1,
            budget: 0,
            transfer: 2 << 20,
            capture: false,
            separate: false,
        };
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(HELP);
            match arg.as_str() {
                "--scene" => opts.scene = value()?,
                "--package" => opts.package = Some(value()?.into()),
                "--output" => opts.output = value()?.into(),
                "--backend" => opts.backend = value()?,
                "--frames" => opts.frames = value()?.parse()?,
                "--repeats" => opts.repeats = value()?.parse()?,
                "--budget-mib" => {
                    opts.budget = value()?.parse::<u64>()?.checked_mul(1 << 20).ok_or(HELP)?
                }
                "--transfer-kib" => {
                    opts.transfer = value()?.parse::<u64>()?.checked_mul(1024).ok_or(HELP)?
                }
                "--capture" => opts.capture = true,
                "--separate-charts" => opts.separate = true,
                _ => return Err(HELP.into()),
            }
        }
        let default = match opts.scene.as_str() {
            "bistro" if opts.package.is_some() => 192,
            "terrain" => 16,
            "shared" => 10,
            _ => return Err(HELP.into()),
        };
        if opts.budget == 0 {
            opts.budget = default << 20;
        }
        if !(12..=3000).contains(&opts.frames)
            || !(1..=16).contains(&opts.repeats)
            || opts.output.as_os_str().is_empty()
            || opts.transfer == 0
        {
            return Err(HELP.into());
        }
        opts.config()?;
        Ok(opts)
    }
    fn config(&self) -> PipelineResult<RuntimeConfig> {
        match self.backend.as_str() {
            "vulkan" => Ok(RuntimeConfig::Vulkan(Default::default())),
            #[cfg(all(windows, feature = "d3d12"))]
            "d3d12" => Ok(RuntimeConfig::D3D12(Default::default())),
            _ => Err("unknown or unavailable backend".into()),
        }
    }
    fn texture_budget(&self) -> PipelineResult<u64> {
        // Include feedback color and depth in the VT texture ceiling.
        self.budget
            .checked_sub(FEEDBACK_RESERVE)
            .ok_or_else(|| "insufficient feedback budget".into())
    }
}

fn main() -> PipelineResult<()> {
    if std::env::args().any(|v| v == "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let mut opts = Args::parse()?;
    if opts.output.exists() {
        return Err("select a new output directory".into());
    }
    std::fs::create_dir_all(&opts.output)?;
    let scene = workload::Workload::load(&opts)?;
    eprintln!(
        "{} placements, {} draws, {} textures",
        scene.placements,
        scene.pieces.len(),
        scene.assets.len()
    );
    let mut results = Vec::new();
    let capture = opts.capture;
    for repeat in 0..opts.repeats {
        opts.capture = capture && repeat + 1 == opts.repeats;
        let mut trace = report::Trace::new(&opts, scene.assets.len());
        for mode in [Residency::Virtual, Residency::Resident, Residency::Mip] {
            let mut result = trial::run(&opts, &scene, mode, &mut trace)?;
            result["repeat"] = repeat.into();
            eprintln!("run {repeat} {mode:?} {}", result["summary"]);
            results.push(result);
        }
    }
    report::save(&opts, &scene, results)
}
