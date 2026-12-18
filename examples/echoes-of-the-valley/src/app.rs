#[cfg(all(windows, feature = "desktop"))]
use crate::desktop;
#[cfg(feature = "qa")]
use crate::qa;
use crate::{Game, install_world, tour};

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(feature = "qa"))]
    if std::env::args_os().any(|a| a == "--inspect-stdio") {
        return Err("virtual input requires a QA build".into());
    }
    #[cfg(all(windows, feature = "desktop"))]
    if !std::env::args_os().any(|a| a == "--headless") {
        return desktop::run();
    }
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
    let initial_weather = crate::weather::Playback::parse(&args)?;
    let mut g = Game::with_weather(
        Default::default(),
        crate::streaming::Streams::new(),
        initial_weather.unwrap_or_default(),
    );
    let mut version = String::from("procedural");

    // A source checkout's CPU-only QA run needs no art. An explicit
    // asset directory and a packaged game must have a complete world.
    let adjacent = std::env::current_exe()?.with_file_name("valley");
    let root = assets.or_else(|| adjacent.exists().then_some(adjacent));
    if let Some(root) = &root {
        version = install_world(&mut g, root)?.to_string();
    }
    if has("--layout") {
        use sashiko::save::{SaveSlot, user_directory};
        let dir = match args.windows(2).find(|pair| pair[0] == "--user") {
            Some(pair) => std::path::PathBuf::from(&pair[1]),
            None => user_directory("echoes-of-the-valley")?,
        };
        let saved: crate::valley::Layout = SaveSlot::new(dir.join("layout")).read()?;
        g.world.set_layout(saved.with_landscape(g.world.layout()))?;
        version = "layout".into();
    }
    #[cfg(feature = "qa")]
    if has("--inspect-stdio") {
        return qa::headless(g, initial_weather);
    }
    let mut pilot = tour::Tour::from_args(&mut g)?;
    if crate::weather::diagnostics(&g, &args)? {
        return Ok(());
    }
    #[cfg(feature = "audio-review")]
    let mut bounce = if let Some(i) = args.iter().position(|a| a == "--bounce") {
        let output = args.get(i + 1).ok_or("expected --bounce FILE.wav")?;
        Some(crate::audio::Bounce::new(
            root.as_deref().ok_or("--bounce requires --assets")?,
            output.as_ref(),
        )?)
    } else {
        None
    };
    #[cfg(not(feature = "audio-review"))]
    if has("--bounce") {
        return Err("--bounce requires audio-review".into());
    }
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
        #[cfg(feature = "audio-review")]
        if let Some(render) = &mut bounce {
            render.tick(&g, last)?;
        }
        if last != g.progress {
            println!("tick {}  {:?}", g.clock, g.progress);
            last = g.progress;
        }
        if last.won {
            #[cfg(feature = "audio-review")]
            if let Some(render) = bounce {
                render.finish()?;
            }
            println!("Return complete, {} regions published", g.world.published);
            pilot.finish(&g)?;
            return Ok(());
        }
    }
    Err("did not return to camp".into())
}
