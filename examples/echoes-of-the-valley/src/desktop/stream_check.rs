//! Capture-only reproducible checkpoint changes and shutdown accounting.
use super::*;
use crate::streaming::Streams;
use sashiko::save::SaveData;
use sashiko::streaming::StreamMemory;
use serde_json::{Value, json};

/// A repeatable eye-level pass through the shaded cedar stand. Hold the
/// first pose while the terrain streams and lighting histories converge.
pub(super) fn forest_view(game: &mut Game, frame: u64) {
    use sashiko::math::Vec3;
    let t = frame.saturating_sub(120).min(359) as f32 / 359.;
    let x = -176.5 + 4. * t;
    let z = 190.5 - 8. * t;
    let eye = Vec3::new(x, game.world.layout().height(x, z) + 1.62, z);
    let (s, c) = (0.2 + 0.56 * t).sin_cos();
    let (up, horizontal) = (-0.135 + 0.22 * (t * std::f32::consts::TAU).sin()).sin_cos();
    game.view.eye = eye;
    game.view.forward = Vec3::new(s * horizontal, up, -c * horizontal);
    game.player = eye;
    game.clock = frame * 2;
    game.world.update(eye, game.clock);
}

#[derive(Default)]
pub(super) struct Reversals(usize);

impl Reversals {
    pub(super) fn count(self) -> usize {
        self.0
    }
}

impl Session {
    /// Alternate camp, meadow and the far bank while the old I/O and draws are still
    /// live. Use the same reset path as Continue, without writing a player save.
    pub(super) fn reverse(&mut self) -> Result<()> {
        const RESTART: [u64; 8] = [12, 16, 24, 46, 150, 153, 210, 432];
        let next = self.stress.as_mut().unwrap();
        if RESTART.get(next.0) == Some(&self.frames) {
            next.0 += 1;
            let mut progress = Progress::default();
            if matches!(next.0, 3 | 7) {
                progress.blooms.award(0);
                progress.checkpoint = 1;
            } else if !next.0.is_multiple_of(2) {
                progress.bridge = true;
                progress.checkpoint = 4;
            }
            progress.validate()?;
            self.restart(progress, self.app.game.weather.playback())?;
            self.menu.show(Page::Title);
        }
        let game = &mut self.app.game;
        if game.tick(Default::default()) && !game.world.ready(game.player) {
            return Err("checkpoint advanced without a floor".into());
        }
        game.frame_title();
        Ok(())
    }
}

pub(super) fn timings(sorted: &[f64]) -> Value {
    let n = sorted.len();
    if n == 0 {
        return Value::Null;
    }
    json!({
        "samples": n,
        "median_ms": sorted[n / 2],
        "p95_ms": sorted[n * 95 / 100],
        "p99_ms": sorted[n * 99 / 100],
        "max_ms": sorted[n-1],
        "above_25_ms": n - sorted.partition_point(|&v| v <= 25.),
    })
}

pub(super) fn finish(path: &Path, streams: Streams, summary: &mut Value) -> Result<()> {
    // A detached file worker can still be finishing a cancelled request.
    // Only an explicit post-shutdown report waits for it.
    let start = Instant::now();
    let usage = loop {
        let usage = streams.usage();
        if usage.reserved == StreamMemory::ZERO || start.elapsed() > Duration::from_secs(15) {
            break usage;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    summary["pool"] = json!(usage);
    summary["streams"] = streams.diagnostics.report();
    std::fs::write(path, serde_json::to_vec_pretty(&summary)?)?;
    if usage.reserved != StreamMemory::ZERO || !streams.diagnostics.balanced() {
        return Err(format!(
            "stream reservations survived shutdown: {:?}",
            usage.reserved
        )
        .into());
    }
    Ok(())
}
