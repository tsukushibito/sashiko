//! The same commands drive the desktop editor, local review and CPU checks.
use clap::{Parser, Subcommand};
use sashiko_world_review_core::terrain_cli::TerrainCommand;
use std::path::PathBuf;

#[cfg(all(windows, feature = "native"))]
mod desktop;
#[cfg(all(windows, feature = "native"))]
mod lab;
mod stages;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    assets: Option<PathBuf>,
    #[arg(long)]
    workspace: Option<PathBuf>,
    #[arg(long)]
    source: PathBuf,
    #[arg(long)]
    headless: bool,
    #[arg(long)]
    scene: Option<String>,
    #[command(subcommand)]
    command: Option<Command>,
    #[cfg(all(windows, feature = "native"))]
    #[command(flatten)]
    options: desktop::Options,
}
#[derive(Subcommand)]
enum Command {
    /// Evaluate an immutable graph step in its isolated staging directory.
    Stage {
        step: String,
        out: PathBuf,
        deps: PathBuf,
    },
    /// Local terrain source, history, proposals, publication and import/export.
    #[command(subcommand)]
    Review(TerrainCommand),
}

fn main() -> Result<()> {
    let args = Args::parse();
    #[cfg(all(windows, feature = "native"))]
    if !args.headless
        && args.command.is_none()
        && let Some(startup) = args.options.begin()?
    {
        let mut args = args;
        args.options.startup = Some(startup.clone());
        return startup.run(|| launch(args));
    }
    launch(args)
}

fn launch(args: Args) -> Result<()> {
    let source = serde_json::from_slice::<sashiko_world_cook::terrain::TerrainDocument>(
        &std::fs::read(&args.source)?,
    )?;
    if let Some(Command::Stage { step, out, deps }) = args.command {
        return stages::run(&source, &step, &out, &deps);
    }
    if let Some(Command::Review(cmd)) = args.command {
        let folder = args.workspace.ok_or("review requires --workspace DIR")?;
        println!(
            "{}",
            serde_json::to_string_pretty(&cmd.run(&folder, || source)?)?
        );
        return Ok(());
    }
    if args.headless {
        return Ok(source.validate()?);
    }
    #[cfg(all(windows, feature = "native"))]
    return desktop::run(args, source);
    #[cfg(not(all(windows, feature = "native")))]
    Err("use --headless, review, or the native Windows build".into())
}
