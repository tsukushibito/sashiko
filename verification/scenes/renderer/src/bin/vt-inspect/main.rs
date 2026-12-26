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
use sashiko_renderer_pbr::core::measurement::CountingAllocator;
use sashiko_renderer_pbr::{PipelineResult, core::runtime::RuntimeConfig};
use std::{path::PathBuf, time::Duration};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOC: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

const TIMEOUT: Duration = Duration::from_secs(60);
const HELP: &str = "vt-inspect --scene terrain|shared|charts|bistro|wide [--km 4|16|32] [--route tour|walk|dash|drive|flight|jump] [--page-side 128|256] [--divisor 4|8|16] [--prefetch-frames N] [--package DIR] --output NEW_DIR [--backend vulkan|d3d12] [--frames 300] [--repeats 1] [--budget-mib N] [--transfer-kib 2048] [--queue 32] [--width 1280|1920] [--async] [--vt-only] [--reference-grid] [--pace-60] [--profile] [--capture] [--separate-charts]";

#[derive(Clone)]
struct Args {
    scene: String,
    km: u32,
    page_side: u16,
    divisor: u32,
    prefetch: u8,
    route: String,
    output: PathBuf,
    package: Option<PathBuf>,
    backend: String,
    frames: usize,
    repeats: usize,
    budget: u64,
    transfer: u64,
    queue: usize,
    capture: bool,
    separate: bool,
    screen: [u32; 2],
    pipelined: bool,
    vt_only: bool,
    reference_grid: bool,
    pace: bool,
    profile: bool,
}
impl Args {
    fn parse() -> PipelineResult<Self> {
        let mut args = std::env::args().skip(1);
        let mut opts = Self {
            scene: String::new(),
            km: 4,
            page_side: 128,
            divisor: 8,
            prefetch: 0,
            route: "tour".into(),
            output: PathBuf::new(),
            package: None,
            backend: backend::DEFAULT.into(),
            frames: 300,
            repeats: 1,
            budget: 0,
            transfer: 2 << 20,
            queue: 32,
            capture: false,
            separate: false,
            screen: [1280, 720],
            pipelined: false,
            vt_only: false,
            reference_grid: false,
            pace: false,
            profile: false,
        };
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(HELP);
            match arg.as_str() {
                "--prefetch-frames" => opts.prefetch = value()?.parse()?,
                "--divisor" => opts.divisor = value()?.parse()?,
                "--page-side" => opts.page_side = value()?.parse()?,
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
                "--queue" => opts.queue = value()?.parse()?,
                "--transfer-kib" => {
                    opts.transfer = value()?.parse::<u64>()?.checked_mul(1024).ok_or(HELP)?
                }
                "--async" => opts.pipelined = true,
                "--pace-60" => opts.pace = true,
                "--reference-grid" => opts.reference_grid = true,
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
                        "tour" | "walk" | "dash" | "drive" | "flight" | "jump"
                    ) =>
            {
                opts.vt_only = true;
                256
            }
            "terrain" => 16,
            "shared" => 10,
            "charts" => 24,
            _ => return Err(HELP.into()),
        };
        if opts.budget == 0 {
            opts.budget = default << 20;
        }
        if !(12..=3000).contains(&opts.frames)
            || !(1..=16).contains(&opts.repeats)
            || opts.output.as_os_str().is_empty()
            || opts.transfer == 0
            || !(1..=128).contains(&opts.queue)
            || !matches!(opts.divisor, 4 | 8 | 16)
            || opts.prefetch > 12
            || (opts.prefetch != 0 && !matches!(opts.route.as_str(), "drive" | "flight"))
            || !matches!(opts.page_side, 128 | 256)
            || (opts.scene != "wide" && (opts.page_side != 128 || opts.route != "tour"))
        {
            return Err(HELP.into());
        }
        if opts.pipelined {
            opts.vt_only = true;
        }
        // A reference holds one dense feedback image and a physical-cache
        // snapshot per measured frame. Bound this inspection-only allocation.
        if opts.reference_grid
            && (opts.scene != "wide"
                || !opts.pipelined
                || opts.capture
                || opts.frames > 300
                || opts.budget > 256 << 20)
        {
            return Err("--reference-grid requires wide --async without capture, at most 300 frames and 256 MiB".into());
        }
        if opts.pace && !opts.reference_grid {
            return Err("--pace-60 is for --reference-grid quality comparisons".into());
        }
        opts.config()?;
        Ok(opts)
    }
    fn config(&self) -> PipelineResult<RuntimeConfig> {
        backend::select(self.backend.as_ref())
    }
    fn feedback(&self) -> [u32; 2] {
        self.screen.map(|n| n.div_ceil(self.divisor))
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
    eprintln!(
        "vt-inspect development-validation={} memory-profiling={} gpu-timestamps={}",
        cfg!(feature = "development-validation"),
        cfg!(feature = "memory-profiling"),
        opts.profile,
    );
    if cfg!(feature = "development-validation") && opts.profile {
        eprintln!("Validation is active. Disable development-validation for timing comparisons.");
    }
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
    let reference = if opts.reference_grid {
        // Get the same virtual addresses irrespective of measured demand
        // density. This extra replay cannot submit work to the timed stream.
        let dense = Args {
            divisor: 4,
            pace: false,
            reference_grid: false,
            profile: false,
            prefetch: 0,
            pipelined: false,
            ..opts.clone()
        };
        let source = workload::Workload::load(&dense)?;
        let mut trace = report::Trace::new(&dense, source.assets.len(), true);
        trial::run(&dense, &source, Residency::Virtual, &mut trace, None)?;
        Some(trace)
    } else {
        None
    };
    let mut results = Vec::new();
    let capture = opts.capture;
    for repeat in 0..opts.repeats {
        opts.capture = capture && repeat + 1 == opts.repeats;
        let mut trace = report::Trace::new(&opts, scene.assets.len(), !opts.vt_only);
        for mode in [Residency::Virtual, Residency::Resident, Residency::Mip] {
            if opts.vt_only && mode != Residency::Virtual {
                continue;
            }
            let mut result = trial::run(&opts, &scene, mode, &mut trace, reference.as_ref())?;
            result["repeat"] = repeat.into();
            eprintln!("run {repeat} {mode:?} {}", result["summary"]);
            results.push(result);
        }
    }
    report::save(&opts, &scene, results, reference.as_ref())
}
