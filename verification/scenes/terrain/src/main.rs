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
    /// Generate the editable mixed woodland, ridge, exposed granite and trail.
    SatoyamaSource {
        /// Continue the meadow upstream and downstream to the farming hamlet.
        #[arg(long)]
        valley: bool,
        output: PathBuf,
    },
    /// Check model bindings, track, walking, camera and optional published seams.
    SatoyamaInspect { sectors: Option<PathBuf> },
    /// Sample the solved landscape on a seamless grid of 64 m mesh sectors.
    LandscapeSectors { output: PathBuf },
    /// Save the fixed red pine meadow as a new terrain document for publication.
    PineSource { output: PathBuf },
    /// Cook the immutable VT source file for an atlas without opening a graphics device.
    #[cfg(all(windows, feature = "native"))]
    BakeGround { atlas: PathBuf, output: PathBuf },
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
    if let Some(Command::SatoyamaSource { output, valley }) = &args.command {
        let doc = if *valley {
            lab::satoyama::valley::document()?
        } else {
            lab::satoyama::document()?
        };
        println!(
            "{} plants in {} m",
            doc.scene.plants.len(),
            doc.recipe.grid.spacing() * (doc.recipe.grid.dimensions()[0] - 1) as f32
        );
        serde_json::to_writer_pretty(std::fs::File::create_new(output)?, &doc)?;
        return Ok(());
    }
    if let Some(Command::PineSource { output }) = &args.command {
        let mut doc = lab::ravine();
        lab::pine::plant(&mut doc, true);
        serde_json::to_writer_pretty(std::fs::File::create_new(output)?, &doc)?;
        return Ok(());
    }
    let source = args
        .source
        .as_ref()
        .map(|path| -> Result<_> {
            Ok(serde_json::from_slice::<
                sashiko_world_cook::terrain::TerrainDocument,
            >(&std::fs::read(path)?)?)
        })
        .transpose()?;
    if let Some(Command::SatoyamaInspect { sectors }) = &args.command {
        return verify::satoyama(source, sectors.as_deref());
    }
    if let Some(Command::LandscapeSectors { output }) = &args.command {
        let doc = source.ok_or("landscape-sectors requires --source FILE")?;
        let cook = sashiko_world_cook::terrain::TerrainCook::new(doc)?;
        let result = sashiko_world_review_core::terrain_store::atlas::publish_landscape(
            output, None, &cook,
        )?;
        println!(
            "{} ({} new sector objects, {} bytes)",
            result.revision, result.written, result.bytes
        );
        return Ok(());
    }
    #[cfg(all(windows, feature = "native"))]
    if let Some(Command::BakeGround { atlas, output }) = &args.command {
        use sashiko::landscape::{TerrainAtlas, TerrainRuntime};
        let doc = source.ok_or("bake-ground requires the source palette (--source FILE)")?;
        let runtime =
            TerrainRuntime::from_atlas(TerrainAtlas::open(atlas)?, &doc.scene, &doc.palette)?;
        let published = runtime.bake_ground_sources(output)?;
        println!(
            "{}",
            serde_json::json!({"bytes":published.metadata()?.len(),"path":published})
        );
        return Ok(());
    }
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
        if args.scene.as_deref() == Some("terrain-satoyama") {
            return verify::satoyama(source, None);
        }
        return verify::run(args.scene.as_deref());
    }
    #[cfg(all(windows, feature = "native"))]
    return desktop::run(args, source);
    #[cfg(not(all(windows, feature = "native")))]
    Err("use --headless, review, or the native Windows build".into())
}
