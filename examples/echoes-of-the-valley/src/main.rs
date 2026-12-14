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
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(feature = "qa"))]
    if std::env::args_os().any(|a| a == "--inspect-stdio") {
        return Err("virtual input requires a QA build".into());
    }
    #[cfg(all(windows, feature = "desktop"))]
    if !std::env::args_os().any(|a| a == "--headless") {
        return desktop::run();
    }
    #[cfg(feature = "qa")]
    if std::env::args_os().any(|a| a == "--inspect-stdio") {
        if std::env::args_os()
            .skip(1)
            .any(|a| a != "--inspect-stdio" && a != "--headless")
        {
            return Err("headless inspection accepts only --headless and --inspect-stdio".into());
        }
        return qa::headless();
    }
    use echoes_of_the_valley::Game;
    let mut g = Game::new(Default::default());
    if std::env::args_os().any(|a| a == "--layout") {
        use sashiko::save::{SaveSlot, user_directory};
        let args: Vec<_> = std::env::args_os().collect();
        let dir = match args.windows(2).find(|pair| pair[0] == "--user") {
            Some(pair) => std::path::PathBuf::from(&pair[1]),
            None => user_directory("echoes-of-the-valley")?,
        };
        g.world
            .set_layout(SaveSlot::new(dir.join("layout")).read()?)?;
    }
    let mut pilot = tour::Tour::from_args(&mut g)?;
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
