//! The Rainbound Hart. One simulation drives live play, the route check and the demo.
mod combat;
mod game;
mod pilot;
#[cfg(all(windows, feature = "native"))]
mod play;
#[cfg(any(test, not(all(windows, feature = "native"))))]
mod rehearsal;
#[cfg(test)]
mod tests;
mod trail;

use game::Game;
use sashiko::{
    App,
    landscape::{TerrainAsset, TerrainRuntime},
};
use std::{num::NonZeroU32, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const RATE: NonZeroU32 = NonZeroU32::new(60).unwrap();

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: sashiko_heap::CountingAllocator<std::alloc::System> =
    sashiko_heap::CountingAllocator::new(std::alloc::System);

#[cfg(all(windows, feature = "native", feature = "memory-profiling"))]
mod memory;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut assets = None;
    let mut check = false;
    let mut demo = false;
    let mut vulkan = false;
    let mut mute = false;
    let mut no_splash = false;
    let mut shots = None;
    while let Some(key) = args.next() {
        match key.to_str() {
            Some("--assets") => {
                assets = Some(PathBuf::from(
                    args.next().ok_or("missing assets directory")?,
                ))
            }
            Some("--check") => check = true,
            Some("--demo") => demo = true,
            Some("--mute") => mute = true,
            Some("--no-splash") => no_splash = true,
            Some("--vulkan") => vulkan = true,
            Some("--shots") => {
                shots = Some(PathBuf::from(args.next().ok_or("missing shots directory")?))
            }
            Some("--help" | "-h") => {
                help();
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {}", key.to_string_lossy()).into()),
        }
    }
    if check && (demo || shots.is_some() || vulkan || mute || no_splash) {
        return Err("--check runs without a window. Use it alone with --assets.".into());
    }
    let bundled = std::env::current_exe()?.with_file_name("assets");
    let Some(assets) = assets.or_else(|| {
        bundled
            .join("terrain/terrain.json")
            .is_file()
            .then_some(bundled)
    }) else {
        if check || demo || shots.is_some() || vulkan || mute || no_splash {
            return Err("supply --assets with the Satoyama Valley player directory".into());
        }
        #[cfg(all(windows, feature = "native"))]
        return Err("keep the assets folder beside rainbound-hart.exe or use --assets".into());
        #[cfg(not(all(windows, feature = "native")))]
        {
            println!(
                "The Rainbound Hart • control rehearsal on a flat test surface, no Satoyama assets"
            );
            let floor = rehearsal::CLEAR;
            return pilot::check(App::new(Game::new(&floor)?, RATE), &floor);
        }
    };
    #[cfg(all(windows, feature = "native"))]
    let startup = if !check && !demo && shots.is_none() {
        use sashiko::window::{LoadingScreen, Startup, StartupOptions};
        Some(Startup::begin(
            "雨を曳く鹿   /   The Rainbound Hart",
            play::SIZE,
            StartupOptions {
                intro: !no_splash,
                sound: !mute,
                skippable: true,
                loading: LoadingScreen {
                    title: "雨を曳く鹿",
                    background: 0x111c28,
                    accent: 0xa4dded,
                },
            },
        )?)
    } else {
        None
    };
    let load = || {
        #[cfg(all(windows, feature = "native"))]
        if let Some(s) = &startup {
            s.stage("里山の地形を読み込んでいます")?;
        }
        let root = assets.join("terrain");
        let terrain = TerrainAsset::open(&root, 1_600_000)?;
        let ground = TerrainRuntime::new(&terrain)?;
        if ground.scene.surround.is_none() || ground.scene.blocks.is_empty() {
            return Err(
                "Expected the full Satoyama Valley. Prepare with --valley --publish.".into(),
            );
        }
        let app = App::new(Game::new(&ground)?, RATE);
        println!(
            "雨を曳く鹿 / The Rainbound Hart • Satoyama {}",
            terrain.revision
        );
        if check {
            return pilot::check(app, &ground);
        }
        #[cfg(all(windows, feature = "native"))]
        return play::run(
            &assets,
            &terrain,
            ground,
            app,
            play::Options {
                startup: startup.clone(),
                vulkan,
                mute,
                demo,
                shots,
            },
        );
        #[cfg(not(all(windows, feature = "native")))]
        Err("use --check or build on Windows with --features native".into())
    };
    #[cfg(all(windows, feature = "native"))]
    if let Some(s) = &startup {
        return s.run(load);
    }
    load()
}

fn help() {
    println!(
        "雨を曳く鹿 / The Rainbound Hart
    cargo sashiko --project examples/rainbound-hart cook --output <directory>
    cargo sashiko --project examples/rainbound-hart run --assets <directory>/valley/player
    Options after --    --check  |  [--vulkan] [--mute] [--no-splash] [--demo] [--shots <new directory>]"
    );
}
