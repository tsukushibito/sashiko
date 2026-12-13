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
    let mut pilot = tour::Tour::from_args()?;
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
