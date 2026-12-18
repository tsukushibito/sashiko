//! One JSON reply per command. Diagnostics and child stderr never enter stdout.
use clap::{Args, Parser, Subcommand};
use sashiko_qa_core::{Request, Result};
use serde_json::{Value, json};
use std::{path::PathBuf, process::ExitCode};

mod launch;
mod pipe;
mod report;

#[derive(Parser)]
#[command(about = "Drive a local visual QA host or inspect a finished run")]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Token printed by open. A session lives until close or idle expiry.
    #[arg(long, global = true)]
    session: Option<String>,
    #[command(flatten)]
    config: Config,
}

#[derive(Args)]
struct Config {
    /// Prepared game data. Defaults to SASHIKO_QA_ASSETS.
    #[arg(long, global = true)]
    assets: Option<PathBuf>,
    /// Visual QA host. Defaults to SASHIKO_QA_EXE.
    #[arg(long, global = true)]
    exe: Option<PathBuf>,
    /// Embedded content. Permit empty asset and shader directories.
    #[arg(long, global = true)]
    embedded: bool,
    #[arg(long,global=true,value_parser=["vulkan","d3d12"])]
    api: Option<String>,
    /// Geometry technique for hosts providing surface capture.
    #[arg(long,global=true,value_parser=["forward-plus","visibility-buffer"])]
    technique: Option<String>,
    /// Select the cooked material levels, independently of mesh detail.
    #[arg(long, global = true, value_parser = ["auto", "full", "distant"])]
    material_lod: Option<String>,
    /// Camera occlusion for the Forward+ comparison.
    #[arg(long, global = true, value_parser = ["off", "two-pass"])]
    occlusion: Option<String>,
    /// Create a fresh run directory here, or set --issue.
    #[arg(long, global = true)]
    output: Option<PathBuf>,
    /// Store in the main checkout's task-runs/<issue>/.
    #[arg(long, global = true)]
    issue: Option<String>,
}

#[derive(Args)]
struct ScenarioArgs {
    /// TOML file with game, route, checks, save intervals and ordered actions.
    #[arg(long)]
    scenario: PathBuf,
    /// Number of observed ticks after warm-up (default 60).
    #[arg(long)]
    frames: Option<u32>,
    /// Initial ticks, also analyzed and counted (default 0).
    #[arg(long)]
    warmup: Option<u32>,
    /// Inclusive absolute interval e.g. 121,126.
    #[arg(long,value_parser=parse::<2,u32>)]
    save: Vec<[u32; 2]>,
    /// Budget for full frames in MiB (default 1024).
    #[arg(long)]
    limit_mib: Option<u32>,
    /// Check all frames but retain just the explicit intervals.
    #[arg(long)]
    only: bool,
    /// Existing inspector tape (scenario without actions).
    #[arg(long)]
    tape: Option<PathBuf>,
}

fn parse<const N: usize, T: std::str::FromStr + Copy + Send + Sync + 'static>(
    s: &str,
) -> std::result::Result<[T; N], String> {
    let values: Vec<T> = s
        .split(',')
        .map(|v| v.parse().map_err(|_| format!("invalid number: {v}")))
        .collect::<std::result::Result<_, _>>()?;
    values
        .try_into()
        .map_err(|_| format!("expected {N} values separated by commas"))
}

#[derive(Subcommand)]
enum Command {
    /// Inspect prerequisites, executable and asset hashes.
    Doctor {
        /// TOML scenario describing this host and route.
        #[arg(long)]
        scenario: PathBuf,
    },
    /// Show available checks and planes, or query a live host's capabilities with --session.
    List,
    /// Run a short checkpoint plan. Keep metrics and small previews only.
    Quick {
        #[arg(long)]
        scenario: PathBuf,
    },
    /// Run a TOML scenario, optionally supplying a tape or --save intervals.
    Run(ScenarioArgs),
    /// Start a paused session after warm-up and the first frame.
    Open(ScenarioArgs),
    /// Recreate the recorded inputs, camera and tracking from the start.
    Replay {
        run: PathBuf,
        #[arg(
            long,
            required_unless_present = "missing",
            conflicts_with = "missing",
            requires = "frames"
        )]
        from: Option<u32>,
        #[arg(long, requires = "from", conflicts_with = "missing")]
        frames: Option<u32>,
        /// Retain exactly the frames missing due to the source run's budget.
        #[arg(long)]
        missing: bool,
        /// Rebuild the same input history at WIDTH,HEIGHT for closer inspection.
        #[arg(long,value_parser=parse::<2,u32>)]
        extent: Option<[u32; 2]>,
        /// Override the source run's evidence budget.
        #[arg(long)]
        limit_mib: Option<u32>,
    },
    #[command(hide = true)]
    Serve { run: PathBuf },
    /// Read the last completed tick, tracking and provisional verdict.
    Status,
    /// Pause after the current tick and its readbacks complete.
    Pause,
    /// Run continuously until pause or the session limit.
    Resume,
    /// Finish pending writes, close the session and return its final summary.
    Close,
    /// Advance a paused session by N ticks, then pause again.
    Step {
        #[arg(long, default_value_t = 1)]
        ticks: u32,
    },
    /// Rebuild history and stop at the end of a previously observed interval.
    Recapture {
        #[arg(long)]
        from: u32,
        #[arg(long)]
        frames: u32,
    },
    /// Retain the current frame, optionally advancing and retaining more.
    Capture {
        #[arg(long, default_value_t = 0)]
        frames: u32,
    },
    /// Send a virtual input operation (JSON) at the next tick.
    Input {
        #[arg(long)]
        command: String,
    },
    /// Set a world-space eye and forward vector for the next tick, or --reset.
    Camera {
        #[arg(long,requires="forward",allow_hyphen_values=true,value_parser=parse::<3,f32>)]
        eye: Option<[f32; 3]>,
        #[arg(long,requires="eye",allow_hyphen_values=true,value_parser=parse::<3,f32>)]
        forward: Option<[f32; 3]>,
        /// Discard temporal history on the next frame.
        #[arg(long, requires = "eye")]
        cut: bool,
        #[arg(long, conflicts_with = "eye")]
        reset: bool,
    },
    /// Read raw values on the selected plane's native grid.
    Texel {
        #[arg(requires = "frame")]
        run: Option<PathBuf>,
        #[arg(long, requires = "run")]
        frame: Option<u32>,
        #[arg(long)]
        view: String,
        #[arg(long,value_parser=parse::<2,u32>)]
        pixel: [u32; 2],
    },
    /// Follow a grouped LOD to its original placements.
    Members {
        run: Option<PathBuf>,
        #[arg(long)]
        object: String,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = 12)]
        limit: usize,
    },
    /// Rank visible placements by area. Omit the run for a live session.
    Objects {
        #[arg(requires = "frame")]
        run: Option<PathBuf>,
        #[arg(long, requires = "run")]
        frame: Option<u32>,
        #[arg(long, default_value = "")]
        prefix: String,
        /// Count and select only pixels drawn at this LOD during a transition.
        #[arg(long)]
        lod: Option<u8>,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = 12)]
        limit: usize,
    },
    /// Write a replaceable preview of the current paused frame.
    Preview {
        #[arg(long, default_value = "color")]
        view: String,
        #[arg(long,value_parser=parse::<4,u32>)]
        crop: Option<[u32; 4]>,
    },
    /// Native scene raster coordinates, from the top left.
    Pick {
        #[arg(long,value_parser=parse::<2,u32>)]
        pixel: [u32; 2],
    },
    /// Track a stable placement ID across frames. Omit --object to clear it.
    Track {
        #[arg(long)]
        object: Option<String>,
    },
    /// Report all checked frames including unsaved frames.
    Summary { run: PathBuf },
    /// Inspect metrics even on unsaved frames, optionally ranking the highest values.
    Timeline {
        run: PathBuf,
        /// First absolute frame (inclusive).
        #[arg(long, default_value_t = 1)]
        from: u32,
        /// Last absolute frame (inclusive). Defaults to the last checked frame.
        #[arg(long)]
        to: Option<u32>,
        /// Rank by a scalar metric such as lod_changes or mean_history_weight.
        #[arg(long)]
        peak: Option<String>,
        #[arg(long, default_value_t = 5)]
        limit: usize,
    },
    /// Page through violations and review candidates with representative pixels.
    Issues {
        run: PathBuf,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// Export a PNG of a saved plane and optionally trace a scene pixel.
    Inspect {
        run: PathBuf,
        #[arg(long)]
        frame: u32,
        #[arg(long, default_value = "color")]
        view: String,
        #[arg(long,value_parser=parse::<2,u32>)]
        pixel: Option<[u32; 2]>,
        #[arg(long,value_parser=parse::<4,u32>)]
        crop: Option<[u32; 4]>,
        /// Include a contact sheet with up to N frames on either side.
        #[arg(long, default_value_t = 0)]
        around: u32,
    },
    /// Recheck retained frames and keep the more severe of the two verdicts.
    Analyze { run: PathBuf },
    /// Compare aligned frames, placement tables, all planes and RGB differences.
    Compare { before: PathBuf, after: PathBuf },
}

fn perform(cli: Cli) -> Result<Value> {
    use Command::*;
    let c = &cli.config;
    let token = || cli.session.as_deref().ok_or("--session is required");
    if cli.session.is_some()
        && matches!(
            cli.command,
            Quick { .. }
                | Run(_)
                | Open(_)
                | Replay { .. }
                | Doctor { .. }
                | Summary { .. }
                | Timeline { .. }
                | Issues { .. }
                | Inspect { .. }
                | Analyze { .. }
                | Compare { .. }
                | Objects { run: Some(_), .. }
                | Texel { run: Some(_), .. }
                | Members { run: Some(_), .. }
        )
    {
        return Err("choose one target, either a live --session or a separate run".into());
    }
    let request = match cli.command {
        List if cli.session.is_some() => Request::Capabilities,
        List => return Ok(launch::list()),
        Doctor { scenario } => return launch::doctor(c, &scenario),
        Quick { scenario } => return launch::quick(c, &scenario),
        Run(a) => return launch::start(c, a, false),
        Open(a) => return launch::start(c, a, true),
        Replay {
            run,
            from,
            frames,
            limit_mib,
            extent,
            missing: _,
        } => return launch::replay(c, &run, from.zip(frames), limit_mib, extent),
        Serve { run } => return launch::serve(c, &run, token()?),
        Summary { run } => return report::summary(&run),
        Timeline {
            run,
            from,
            to,
            peak,
            limit,
        } => return report::timeline(&run, from, to, peak.as_deref(), limit),
        Issues { run, limit, offset } => return report::issues(&run, limit, offset),
        Inspect {
            run,
            frame,
            view,
            pixel,
            crop,
            around,
        } => return report::inspect(&run, frame, &view, pixel, crop, around, c.output.as_deref()),
        Analyze { run } => return report::analyze(&run),
        Compare { before, after } => return report::compare(&before, &after, c.output.as_deref()),
        Status => Request::Status,
        Pause => Request::Pause,
        Resume => Request::Resume,
        Close => Request::Close,
        Step { ticks } => Request::Step { ticks },
        Capture { frames } => Request::Capture { frames },
        Recapture { from, frames } => Request::Recapture { from, frames },
        Texel {
            run,
            frame,
            view,
            pixel,
        } => {
            if let (Some(run), Some(n)) = (run, frame) {
                return report::saved_frame(&run, n)?.texel(&view, pixel);
            }
            Request::Texel { view, pixel }
        }
        Members {
            run,
            object,
            offset,
            limit,
        } => {
            if let Some(run) = run {
                return sashiko_qa_core::members(&run, &object, offset, limit);
            }
            Request::Members {
                object,
                offset,
                limit,
            }
        }
        Objects {
            run,
            frame,
            prefix,
            lod,
            offset,
            limit,
        } => {
            if let (Some(run), Some(n)) = (run, frame) {
                return Ok(report::saved_frame(&run, n)?.objects(&prefix, lod, offset, limit));
            }
            Request::Objects {
                prefix,
                lod,
                offset,
                limit,
            }
        }
        Preview { view, crop } => Request::Preview { view, crop },
        Pick { pixel } => Request::Pick { pixel },
        Track { object } => Request::Track { object },
        Input { command } => Request::Input {
            command: serde_json::from_str(&command)?,
        },
        Camera {
            eye,
            forward,
            cut,
            reset,
        } => {
            let pose = if reset {
                None
            } else {
                Some(sashiko_qa_core::Camera {
                    eye: eye.ok_or("--eye and --forward, or --reset")?,
                    forward: forward.unwrap(),
                    cut,
                })
            };
            Request::Camera { pose }
        }
    };
    pipe::client(token()?, &request)
}

fn main() -> ExitCode {
    let result = match Cli::try_parse() {
        Ok(cli) => perform(cli),
        Err(e) if e.exit_code() == 0 => e.exit(),
        Err(e) => Err(e.into()),
    };
    match result {
        Ok(value) => {
            let fail = matches!(value["verdict"].as_str(), Some("FAIL" | "UNVERIFIED"));
            println!("{value}");
            if fail {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            println!("{}", json!({"ok":false,"error":e.to_string()}));
            ExitCode::FAILURE
        }
    }
}
