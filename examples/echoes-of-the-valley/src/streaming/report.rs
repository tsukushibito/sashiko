//! Capture-only counters. No file access, allocation or sleeping under the lock.
use super::{Kind, Stage};
use sashiko::streaming::StreamMemory;
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default, Clone)]
pub struct Diagnostics(Arc<Mutex<Log>>);

#[derive(Clone, Copy, Default, Serialize)]
struct Log {
    delay_ms: u64,
    fail_once: bool,
    collision: Counts,
    patches: Counts,
    flowers: Counts,
    ambient: Counts,
    max_flower_visitors: usize,
    max_tail_clips: usize,
    retries: u64,
    speculative_deferred: u64,
}

#[derive(Clone, Copy, Default, Serialize)]
struct Counts {
    requested: u64,
    published: u64,
    abandoned: u64,
    retired: u64,
    deferred: u64,
    injected_errors: u64,
    requested_io_bytes: u64,
    uploaded_bytes: u64,
    submissions: u64,
    largest_upload: u64,
    reserved: StreamMemory,
    peak: StreamMemory,
    live: Stages,
    max_live: Stages,
    longest_publish_us: u64,
    longest_retire_us: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
struct Stages {
    loading: usize,
    uploading: usize,
    resident: usize,
    retiring: usize,
}

impl Stages {
    fn count(&mut self, stage: Stage) -> &mut usize {
        match stage {
            Stage::Loading => &mut self.loading,
            Stage::Uploading => &mut self.uploading,
            Stage::Resident => &mut self.resident,
            Stage::Retiring => &mut self.retiring,
        }
    }
}

impl Counts {
    fn enter(&mut self, stage: Stage) {
        let now = self.live.count(stage);
        *now += 1;
        let peak = self.max_live.count(stage);
        *peak = (*peak).max(*now);
    }
    fn debit(&mut self, size: StreamMemory) {
        self.reserved.cpu_bytes -= size.cpu_bytes;
        self.reserved.gpu_bytes -= size.gpu_bytes;
    }
}

impl Log {
    fn counts(&mut self, kind: Kind) -> &mut Counts {
        match kind {
            Kind::Collision => &mut self.collision,
            Kind::Patch => &mut self.patches,
            Kind::Flowers => &mut self.flowers,
            Kind::Ambient => &mut self.ambient,
        }
    }
}

impl Diagnostics {
    pub fn configure(&self, delay_ms: u64, fail_once: bool) {
        let mut log = self.0.lock().unwrap();
        log.delay_ms = delay_ms;
        log.fail_once = fail_once;
    }

    pub(super) fn begin(&self, kind: Kind, size: StreamMemory, file_bytes: u64) -> Trace {
        let mut log = self.0.lock().unwrap();
        let counts = log.counts(kind);
        counts.enter(Stage::Loading);
        counts.requested += 1;
        counts.requested_io_bytes += file_bytes;
        counts.reserved.cpu_bytes += size.cpu_bytes;
        counts.reserved.gpu_bytes += size.gpu_bytes;
        counts.peak.cpu_bytes = counts.peak.cpu_bytes.max(counts.reserved.cpu_bytes);
        counts.peak.gpu_bytes = counts.peak.gpu_bytes.max(counts.reserved.gpu_bytes);
        Trace {
            diagnostics: self.clone(),
            kind,
            published: false,
            stage: Stage::Loading,
            size,
            since: Instant::now(),
        }
    }

    pub(super) fn deferred(&self, kind: Kind) {
        self.0.lock().unwrap().counts(kind).deferred += 1;
    }
    pub fn wait_for_prefetch(&self) {
        self.0.lock().unwrap().speculative_deferred += 1;
    }
    pub fn transfer(&self, kind: Kind, bytes: u64, blocked: bool) {
        let mut log = self.0.lock().unwrap();
        log.retries += u64::from(blocked);
        let counters = log.counts(kind);
        if bytes != 0 {
            counters.submissions += 1;
            counters.uploaded_bytes += bytes;
            counters.largest_upload = counters.largest_upload.max(bytes);
        }
    }
    pub fn flowers(&self, visitors: usize) {
        let mut log = self.0.lock().unwrap();
        log.max_flower_visitors = log.max_flower_visitors.max(visitors);
    }
    pub fn tails(&self, clips: usize) {
        let mut log = self.0.lock().unwrap();
        log.max_tail_clips = log.max_tail_clips.max(clips);
    }
    pub fn balanced(&self) -> bool {
        let log = self.0.lock().unwrap();
        [&log.collision, &log.patches, &log.flowers, &log.ambient]
            .into_iter()
            .all(|c| {
                c.reserved == StreamMemory::ZERO
                    && c.requested == c.abandoned + c.retired
                    && c.published == c.retired
                    && c.live == Stages::default()
            })
    }
    pub fn report(&self) -> serde_json::Value {
        let snapshot = *self.0.lock().unwrap();
        serde_json::to_value(snapshot).unwrap()
    }
}

pub(super) struct Trace {
    diagnostics: Diagnostics,
    kind: Kind,
    published: bool,
    stage: Stage,
    size: StreamMemory,
    since: Instant,
}

impl Trace {
    pub(super) fn interrupted(&self) -> bool {
        let (delay, fail) = {
            let mut log = self.diagnostics.0.lock().unwrap();
            let fail = log.fail_once && log.counts(self.kind).injected_errors == 0;
            log.counts(self.kind).injected_errors += u64::from(fail);
            (log.delay_ms, fail)
        };
        if delay != 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        fail
    }
    pub(super) fn move_to(&mut self, stage: Stage) {
        let mut log = self.diagnostics.0.lock().unwrap();
        let counts = log.counts(self.kind);
        *counts.live.count(self.stage) -= 1;
        counts.enter(stage);
        if stage == Stage::Resident {
            self.published = true;
            counts.published += 1;
            counts.longest_publish_us = counts
                .longest_publish_us
                .max(self.since.elapsed().as_micros() as u64);
        } else if stage == Stage::Retiring {
            self.since = Instant::now();
        }
        self.stage = stage;
    }

    pub(super) fn shrink(&mut self, size: StreamMemory) {
        let mut log = self.diagnostics.0.lock().unwrap();
        log.counts(self.kind).debit(StreamMemory::new(
            self.size.cpu_bytes - size.cpu_bytes,
            self.size.gpu_bytes - size.gpu_bytes,
        ));
        self.size = size;
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        let mut log = self.diagnostics.0.lock().unwrap();
        let counts = log.counts(self.kind);
        *counts.live.count(self.stage) -= 1;
        counts.debit(self.size);
        if self.published {
            counts.retired += 1;
        } else {
            counts.abandoned += 1;
        }
        if self.stage == Stage::Retiring {
            counts.longest_retire_us = counts
                .longest_retire_us
                .max(self.since.elapsed().as_micros() as u64);
        }
    }
}
