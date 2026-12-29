use super::*;
use sashiko_audio::{Asset, AudioConfig, AudioController, AudioOutput, BusId, Play, RATE};
use std::sync::atomic::AtomicU64;
const SILENT: u64 = u64::MAX;

// Device discovery and disconnect may block. Neither runs in the UI loop.
pub(super) struct Clock {
    frames: Arc<AtomicU64>,
    worker: Option<JoinHandle<()>>,
    previous: Duration,
    last_change: Instant,
    shared: Arc<Shared>,
    fallback: bool,
}
impl Clock {
    pub(super) fn start(enabled: bool, shared: Arc<Shared>, start: Instant) -> Self {
        let frames = Arc::new(AtomicU64::new(0));
        let worker = enabled.then(|| {
            let frames = frames.clone();
            let shared = shared.clone();
            thread::spawn(move || {
                if let Err(e) = play(&shared, &frames, start) {
                    eprintln!("Intro audio unavailable: {e}");
                }
                frames.store(SILENT, Relaxed);
            })
        });
        Self {
            frames,
            worker,
            previous: Duration::ZERO,
            last_change: start,
            shared,
            fallback: !enabled,
        }
    }
    pub(super) fn time(&mut self, start: Instant) -> Duration {
        let frame = self.frames.load(Relaxed);
        if frame == SILENT || self.last_change.elapsed() > Duration::from_millis(250) {
            self.fallback = true;
        }
        let next = if self.fallback {
            start.elapsed()
        } else {
            Duration::from_secs_f64(frame as f64 / RATE as f64)
        };
        if next > self.previous {
            self.last_change = Instant::now();
            self.previous = next;
        }
        self.previous
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        self.shared.skip.store(true, Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(super) fn clip() -> Result<sashiko_audio::AudioClip, Box<dyn std::error::Error>> {
    let index: Asset = serde_json::from_str(include_str!("../../intro/sound.json"))?;
    let clip = index.load(std::io::Cursor::new(
        include_bytes!(
            "../../intro/e6749d3fe464a35870b8dfccb09b3ddf59c8bbbe533a6616537750577ffd43b0.flac"
        )
        .as_slice(),
    ))?;
    Ok(clip)
}

fn play(
    shared: &Shared,
    frames: &AtomicU64,
    start: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let clip = clip()?;
    let duration = clip.frames();
    let (mut ctrl, renderer) = AudioController::new(AudioConfig {
        voices: 1,
        logical: 1,
        clips: 1,
        commands: 4,
        memory_bytes: 2 << 20,
        warning_reserve: 0,
        hrtf_limit: 0,
    })?;
    let clip = ctrl.register(clip)?;
    let mut output = AudioOutput::new(renderer);
    output.connect(None)?;
    if shared.skip.load(Relaxed) || start.elapsed() > Duration::from_millis(200) {
        return Ok(());
    }
    if let Some(t) = shared.trace {
        eprintln!("startup {:.3}s audio connected", t.elapsed().as_secs_f64());
    }
    let mut at = ctrl.clock() + 512;
    let voice = ctrl.play(
        clip,
        Play {
            bus: BusId::UI,
            at,
            ..Default::default()
        },
    )?;
    loop {
        if let Some(notice) = ctrl.poll_start() {
            at = notice.frame;
        }
        let played = ctrl
            .clock()
            .saturating_sub(ctrl.latency_frames())
            .saturating_sub(at);
        frames.store(played, Relaxed);
        if output.disconnected() || played >= duration {
            break;
        }
        if shared.skip.load(Relaxed) || shared.closed.load(Relaxed) || shared.quit.load(Relaxed) {
            ctrl.stop(voice, 1440)?;
            thread::sleep(Duration::from_millis(40));
            break;
        }
        thread::sleep(Duration::from_millis(4));
    }
    while ctrl.poll().is_some() {}
    output.close()
}
