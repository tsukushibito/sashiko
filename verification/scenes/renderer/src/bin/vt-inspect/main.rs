//! Headless, same-route texture residency comparison. See verification/scenes/renderer/docs/viewer.md#vt-inspect.
#[path = "../shared/backend.rs"]
mod backend;
mod report;
mod residency;
mod trial;
mod workload;
use backend::validation;

use sashiko_asset::vt::Residency;
#[cfg(feature = "memory-profiling")]
use sashiko_renderer::core::measurement::CountingAllocator;
use sashiko_renderer::{PipelineResult, core::runtime::RuntimeConfig};
use std::{path::PathBuf, time::Duration};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOC: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

const DIVISOR: u32 = 8;
const TIMEOUT: Duration = Duration::from_secs(60);
const HELP: &str = "vt-inspect --scene terrain|shared|bistro|wide [--km 4|16|32] [--route tour|dash|drive|flight|jump] [--package DIR] --output NEW_DIR [--backend vulkan|d3d12] [--frames 300] [--repeats 1] [--budget-mib N] [--transfer-kib 2048] [--width 1280|1920] [--async] [--vt-only] [--profile] [--capture] [--separate-charts]";

struct Args {
    scene: String,
    km: u32,
    route: String,
    output: PathBuf,
    package: Option<PathBuf>,
    backend: String,
    frames: usize,
    repeats: usize,
    budget: u64,
    transfer: u64,
    capture: bool,
    separate: bool,
    screen: [u32; 2],
    pipelined: bool,
    vt_only: bool,
    profile: bool,
}
impl Args {
    fn parse() -> PipelineResult<Self> {
        let mut args = std::env::args().skip(1);
        let mut opts = Self {
            scene: String::new(),
            km: 4,
            route: "tour".into(),
            output: PathBuf::new(),
            package: None,
            backend: backend::DEFAULT.into(),
            frames: 300,
            repeats: 1,
            budget: 0,
            transfer: 2 << 20,
            capture: false,
            separate: false,
            screen: [1280, 720],
            pipelined: false,
            vt_only: false,
            profile: false,
        };
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(HELP);
            match arg.as_str() {
                "--km" => opts.km = value()?.parse()?,
                "--route" => opts.route = value()?,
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
                "--async" => opts.pipelined = true,
                "--vt-only" => opts.vt_only = true,
                "--profile" => opts.profile = true,
                "--width" => {
                    opts.screen = match value()?.as_str() {
                        "1280" => [1280, 720],
                        "1920" => [1920, 1080],
                        _ => return Err(HELP.into()),
                    }
                }
                "--capture" => opts.capture = true,
                "--separate-charts" => opts.separate = true,
                _ => return Err(HELP.into()),
            }
        }
        let default = match opts.scene.as_str() {
            "bistro" if opts.package.is_some() => 192,
            "wide"
                if matches!(opts.km, 4 | 16 | 32)
                    && matches!(
                        opts.route.as_str(),
                        "tour" | "dash" | "drive" | "flight" | "jump"
                    ) =>
            {
                opts.vt_only = true;
                256
            }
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
        if opts.pipelined {
            opts.vt_only = true;
        }
        opts.config()?;
        Ok(opts)
    }
    fn config(&self) -> PipelineResult<RuntimeConfig> {
        backend::select(self.backend.as_ref())
    }
    fn feedback(&self) -> [u32; 2] {
        self.screen.map(|n| n.div_ceil(DIVISOR))
    }
    fn overlay_bytes(&self) -> usize {
        self.feedback().into_iter().product::<u32>() as usize * 4
    }
    fn feedback_bytes(&self) -> usize {
        self.overlay_bytes() * 2
    }
    fn reserve(&self) -> u64 {
        (self.overlay_bytes() + self.feedback_bytes()) as u64 * residency::FRAMES.get() as u64
    }
    fn texture_budget(&self) -> PipelineResult<u64> {
        // Include feedback color and depth in the VT texture ceiling.
        self.budget
            .checked_sub(self.reserve())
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
    let init = std::time::Instant::now();
    let scene = workload::Workload::load(&opts)?;
    eprintln!("source preparation {:?}", init.elapsed());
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
            if opts.vt_only && mode != Residency::Virtual {
                continue;
            }
            let mut result = trial::run(&opts, &scene, mode, &mut trace)?;
            result["repeat"] = repeat.into();
            eprintln!("run {repeat} {mode:?} {}", result["summary"]);
            results.push(result);
        }
    }
    report::save(&opts, &scene, results)
}
