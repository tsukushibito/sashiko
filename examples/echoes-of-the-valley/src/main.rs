#![cfg_attr(
    all(windows, feature = "desktop", not(feature = "capture")),
    windows_subsystem = "windows"
)]
#[cfg(all(windows, feature = "desktop"))]
mod desktop;
mod tour;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(windows, feature = "desktop"))]
    if !std::env::args_os().any(|a| a == "--headless") {
        return desktop::run();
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
