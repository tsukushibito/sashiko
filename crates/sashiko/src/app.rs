//! Fixed-step updates driven by a live clock or by recorded actions.
use serde::{Deserialize, Serialize};
use std::{num::NonZeroU32, time::Duration};

mod clock;
pub use clock::FrameClock;

/// Window presentation is independent of update numbers. A host advances this
/// driver once per update batch and may retry presenting the resulting state.
pub struct App<G> {
    pub game: G,
    rate: NonZeroU32,
    remainder: u128,
    updates: usize,
}

impl<G> App<G> {
    pub fn new(game: G, rate: NonZeroU32) -> Self {
        Self {
            game,
            rate,
            remainder: 0,
            updates: 0,
        }
    }

    /// Create an independent clock for interpolated frames at this update rate.
    /// Use its counts with [Self::advance] in place of [Self::elapsed_ticks].
    pub fn frame_clock(&self, max_ticks: NonZeroU32) -> FrameClock {
        FrameClock::new(self.rate, max_ticks)
    }

    /// Carry fractional updates without rounding the duration of one tick.
    pub fn elapsed_ticks(&mut self, elapsed: Duration) -> u128 {
        self.remainder += elapsed.as_nanos() * u128::from(self.rate.get());
        let ticks = self.remainder / 1_000_000_000;
        self.remainder %= 1_000_000_000;
        ticks
    }

    pub fn advance<I>(
        &mut self,
        count: u128,
        next: impl FnMut(usize, &G) -> I,
        mut update: impl FnMut(&mut G, I),
    ) {
        let Ok(()) = self.try_advance(count, next, |game, action| {
            update(game, action);
            Ok::<(), std::convert::Infallible>(())
        });
    }

    /// Each callback consumes one action. A callback failure stops the batch;
    /// the failed update may have modified game state, so propagate the failure.
    pub fn try_advance<I, E>(
        &mut self,
        count: u128,
        mut next: impl FnMut(usize, &G) -> I,
        mut update: impl FnMut(&mut G, I) -> Result<(), E>,
    ) -> Result<(), E> {
        for _ in 0..count {
            let action = next(self.updates, &self.game);
            update(&mut self.game, action)?;
            self.updates = self
                .updates
                .checked_add(1)
                .expect("simulation update count overflow");
        }
        Ok(())
    }
}

/// Portable replay. The game supplies its serializable starting configuration.
#[derive(Serialize, Deserialize)]
pub struct Replay<S, I> {
    pub version: u32,
    pub tick_hz: u32,
    pub initial: S,
    pub inputs: Vec<I>,
}

impl<S, I> Replay<S, I> {
    pub fn new(initial: S, rate: NonZeroU32, inputs: Vec<I>) -> Self {
        Self {
            version: 1,
            tick_hz: rate.get(),
            initial,
            inputs,
        }
    }
}

impl<S: serde::de::DeserializeOwned, I: serde::de::DeserializeOwned> Replay<S, I> {
    pub fn read(reader: impl std::io::Read, rate: NonZeroU32) -> std::io::Result<Self> {
        let tape: Self = serde_json::from_reader(reader)?;
        if tape.version != 1 || tape.tick_hz != rate.get() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "unsupported replay format or update rate",
            ));
        }
        Ok(tape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_fixed_steps_and_replay_have_identical_results() {
        let rate = NonZeroU32::new(60).unwrap();
        let mut app = App::new(Vec::new(), rate);
        for _ in 0..10 {
            let ticks = app.elapsed_ticks(Duration::from_millis(100));
            app.advance(ticks, |i, _| i, |state, input| state.push(input));
        }
        assert_eq!(app.game, (0..60).collect::<Vec<_>>());
        let tape = Replay::new(42, rate, vec![3, 4]);
        let read = |bytes: &[u8]| Replay::<usize, usize>::read(bytes, rate);
        let restored = read(&serde_json::to_vec(&tape).unwrap()).unwrap();
        assert_eq!(restored.initial, 42);
        assert_eq!(restored.inputs, [3, 4]);
        for invalid in [
            "[3,4]",
            r#"{"version":1,"tick_hz":60,"inputs":[]}"#,
            r#"{"version":2,"tick_hz":60,"initial":42,"inputs":[]}"#,
            r#"{"version":1,"tick_hz":50,"initial":42,"inputs":[]}"#,
        ] {
            assert!(read(invalid.as_bytes()).is_err());
        }
    }
}
