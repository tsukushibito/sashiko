#![cfg_attr(
    all(windows, feature = "desktop", not(feature = "capture")),
    windows_subsystem = "windows"
)]
#[cfg(any(feature = "qa", all(windows, feature = "desktop")))]
mod controls;
#[cfg(all(windows, feature = "desktop"))]
mod desktop;
#[cfg(any(feature = "qa", all(windows, feature = "desktop")))]
mod menu;
#[cfg(feature = "qa")]
mod qa;
mod tour;

fn install_world(
    game: &mut echoes_of_the_valley::Game,
    root: &std::path::Path,
) -> Result<sashiko::asset::Digest, Box<dyn std::error::Error>> {
    let (revision, layout) = echoes_of_the_valley::valley::world::open(&root.join("world"))?;
    game.world.set_layout(layout)?;
    eprintln!("world {revision}");
    Ok(revision)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(feature = "qa"))]
    if std::env::args_os().any(|a| a == "--inspect-stdio") {
        return Err("virtual input requires a QA build".into());
    }
    #[cfg(all(windows, feature = "desktop"))]
    if !std::env::args_os().any(|a| a == "--headless") {
        return desktop::run();
    }
    use echoes_of_the_valley::Game;
    let args: Vec<_> = std::env::args_os().collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let assets = args
        .iter()
        .position(|a| a == "--assets")
        .map(|i| {
            args.get(i + 1)
                .map(std::path::PathBuf::from)
                .ok_or("missing --assets path")
        })
        .transpose()?;
    #[cfg(feature = "qa")]
    if has("--inspect-stdio") {
        let mut options = args.iter().skip(1);
        while let Some(a) = options.next() {
            if a == "--assets" {
                options.next();
            } else if a != "--inspect-stdio" && a != "--headless" {
                return Err(
                    "headless inspection accepts --headless, --inspect-stdio and --assets DIR"
                        .into(),
                );
            }
        }
    }
    let mut g = Game::new(Default::default());
    let mut version = String::from("procedural");
    if has("--layout") {
        use sashiko::save::{SaveSlot, user_directory};
        let dir = match args.windows(2).find(|pair| pair[0] == "--user") {
            Some(pair) => std::path::PathBuf::from(&pair[1]),
            None => user_directory("echoes-of-the-valley")?,
        };
        g.world
            .set_layout(SaveSlot::new(dir.join("layout")).read()?)?;
        version = "layout".into();
    } else if !has("--replay") {
        // A source checkout's CPU-only QA run needs no art. An explicit
        // asset directory and a packaged game must have a complete world.
        let adjacent = std::env::current_exe()?.with_file_name("valley");
        if let Some(root) = assets.or_else(|| adjacent.exists().then_some(adjacent)) {
            version = install_world(&mut g, &root)?.to_string();
        }
    }
    #[cfg(feature = "qa")]
    if has("--inspect-stdio") {
        return qa::headless(g);
    }
    let mut pilot = tour::Tour::from_args(&mut g)?;
    if has("--replay") {
        version = "replay".into();
    }
    if let Some(i) = args.iter().position(|a| a == "--probe-world") {
        let coordinate = |index: usize| -> Result<f32, Box<dyn std::error::Error>> {
            Ok(f32::from(
                args.get(index)
                    .ok_or("expected --probe-world X Z")?
                    .to_string_lossy()
                    .parse::<i16>()?,
            ))
        };
        let (x, z) = (coordinate(i + 1)?, coordinate(i + 2)?);
        let layout = g.world.layout();
        println!(
            "{}",
            serde_json::json!({"revision":version,"height":layout.height(x,z),
                                        "placements":layout.items()})
        );
        return Ok(());
    }
    let mut last = g.progress;
    for _ in 0..24000 {
        let input = pilot.step(&g)?;
        while !g.tick(input) {
            std::thread::yield_now();
        }
        if last != g.progress {
            println!("tick {}  {:?}", g.clock, g.progress);
            last = g.progress;
        }
        if last.won {
            println!("Return complete, {} regions published", g.world.published);
            pilot.finish(&g)?;
            return Ok(());
        }
    }
    Err("did not return to camp".into())
}
