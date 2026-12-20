//! The same commands drive the desktop editor, local review and CPU checks.
use clap::{Parser, Subcommand};
use sashiko_world_review_core::terrain_cli::TerrainCommand;
use std::path::PathBuf;

#[cfg(all(windows, feature = "native"))]
mod desktop;
mod lab;
mod verify;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    assets: Option<PathBuf>,
    #[arg(long)]
    workspace: Option<PathBuf>,
    #[arg(long)]
    source: Option<PathBuf>,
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
    /// Local terrain source, history, proposals, publication and import/export.
    #[command(subcommand)]
    Review(TerrainCommand),
}

fn main() -> Result<()> {
    let args = Args::parse();
    let source = args
        .source
        .as_ref()
        .map(|path| -> Result<_> {
            Ok(serde_json::from_slice::<
                sashiko_world_cook::terrain::TerrainDocument,
            >(&std::fs::read(path)?)?)
        })
        .transpose()?;
    if let Some(Command::Review(cmd)) = args.command {
        let folder = args.workspace.ok_or("review requires --workspace DIR")?;
        println!(
            "{}",
            serde_json::to_string_pretty(
                &cmd.run(&folder, || source.unwrap_or_else(lab::ravine))?
            )?
        );
        return Ok(());
    }
    if args.headless {
        return verify::run(args.scene.as_deref());
    }
    #[cfg(all(windows, feature = "native"))]
    return desktop::run(args, source);
    #[cfg(not(all(windows, feature = "native")))]
    Err("use --headless, review, or the native Windows build".into())
}
