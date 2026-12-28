//! Count all events across the measured interval, including the retirement
//! of the final frame. Stage rows help distinguish caller work from rendering.
use sashiko_renderer_pbr::core::measurement::CountingAllocator;
pub use sashiko_renderer_pbr::core::measurement::Snapshot;
use std::alloc::System;

#[global_allocator]
static HEAP: CountingAllocator<System> = CountingAllocator::new(System);

pub fn report(name: &str, sample: Snapshot) {
    println!(
        "{name} • rust {:?} • vma host {:?} • native {:?} • overflow {}",
        sample.rust.map(|v| v.calls),
        sample.vma_host.map(|v| v.calls),
        sample.native,
        sample.overflowed
    );
}

#[derive(Default)]
pub struct Frames {
    baseline: Option<Snapshot>,
    last: Snapshot,
    pub host: Snapshot,
    pub game: Snapshot,
    pub landscape: Snapshot,
    pub render: Snapshot,
}

impl Frames {
    pub fn start(&mut self) {
        let now = Snapshot::now();
        self.baseline = Some(now);
        self.last = now;
    }

    pub fn mark(&mut self, stage: impl FnOnce(&mut Self) -> &mut Snapshot) {
        if self.baseline.is_some() {
            let now = Snapshot::now();
            let interval = now.since(self.last);
            self.last = now;
            stage(self).accumulate(interval);
        }
    }

    pub fn finish(&self) {
        if let Some(start) = self.baseline {
            report("demo after 32 frames", self.last.since(start));
            report("window and pacing", self.host);
            report("game and poses", self.game);
            report("landscape simulation", self.landscape);
            report("draw, present and retire", self.render);
        }
    }
}
