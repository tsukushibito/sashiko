//! Headless startup for The Rainbound Hart.
use sashiko::App;
use std::num::NonZeroU32;

#[derive(Default)]
struct Game {
    tick: u64,
}

fn main() {
    let mut app = App::new(Game::default(), NonZeroU32::new(60).unwrap());
    app.advance(1, |_, _| (), |game, ()| game.tick += 1);
    println!("雨を曳く鹿 / The Rainbound Hart (tick {})", app.game.tick);
}
