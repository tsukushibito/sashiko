//! Bounded single-window recording on the calling thread. No retained renderer
//! resources. Native completions carry their original tag across draw retries.
use super::{PresentationMetrics, SubmissionMetrics};
use crate::runtime::FrameId;
use std::{cell::RefCell, marker::PhantomData, rc::Rc, time::Instant};

thread_local! {
    static ACTIVE: RefCell<Option<Recording>> = const { RefCell::new(None) };
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Span {
    pub name: &'static str,
    pub start: u64,
    pub end: u64,
    pub elapsed: u64,
    pub calls: u64,
}
#[derive(Default)]
pub struct Frame {
    pub start: u64,
    pub end: u64,
    pub spans: Vec<Span>,
    pub counters: Vec<(&'static str, u64)>,
}
pub struct Draw {
    pub frame: usize,
    pub graph: u64,
    pub submission: FrameId,
    pub metrics: Option<SubmissionMetrics>,
    pub presentation: Option<PresentationMetrics>,
    pub outcome: &'static str,
}
pub struct Recording {
    session: u64,
    pub origin: Instant,
    pub frames: Vec<Frame>,
    pub draws: Vec<Draw>,
    pub completed: usize,
    pub overflow: bool,
    retired: usize,
    pending: Option<usize>,
    presenting: bool,
}
impl Recording {
    fn now(&self, t: Instant) -> u64 {
        t.saturating_duration_since(self.origin).as_nanos() as u64
    }
    fn current(&mut self) -> Option<&mut Frame> {
        self.frames.get_mut(self.completed)
    }
    fn record(&mut self, name: &'static str, start: Instant, end: Instant) {
        let (a, b) = (self.now(start), self.now(end));
        let Some(row) = self.current() else { return };
        let span = if let Some(span) = row.spans.iter_mut().find(|span| span.name == name) {
            span
        } else if row.spans.len() < row.spans.capacity() {
            row.spans.push(Span {
                name,
                start: a,
                ..Span::default()
            });
            row.spans.last_mut().unwrap()
        } else {
            self.overflow = true;
            return;
        };
        span.start = span.start.min(a);
        span.end = span.end.max(b);
        span.calls += 1;
        span.elapsed += b.saturating_sub(a);
    }
    fn add(&mut self, name: &'static str, value: u64) {
        self.add_at(self.completed, name, value)
    }
    fn add_at(&mut self, index: usize, name: &'static str, value: u64) {
        let Some(row) = self.frames.get_mut(index) else {
            return;
        };
        if let Some((_, n)) = row.counters.iter_mut().find(|(key, _)| *key == name) {
            *n = n.saturating_add(value)
        } else if row.counters.len() < row.counters.capacity() {
            row.counters.push((name, value))
        } else {
            self.overflow = true
        }
    }
}

fn active(f: impl FnOnce(&mut Recording)) {
    ACTIVE.with_borrow_mut(|state| {
        if let Some(t) = state {
            f(t)
        }
    });
}
/// Exclusive to this thread. Dropping the guard cancels an unfinished session.
pub struct Session(PhantomData<Rc<()>>);
impl Session {
    pub fn start(count: usize, origin: Instant) -> Result<Self, &'static str> {
        if !(1..=36_000).contains(&count) {
            return Err("expected 1..36000 frames");
        }
        ACTIVE.with_borrow_mut(|state| {
            if state.is_some() {
                return Err("thread already recording");
            }
            let frames = (0..count)
                .map(|_| Frame {
                    spans: Vec::with_capacity(32),
                    counters: Vec::with_capacity(40),
                    ..Frame::default()
                })
                .collect();
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let session = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| "trace session IDs exhausted")?;
            *state = Some(Recording {
                session,
                origin,
                frames,
                draws: Vec::with_capacity(count + 32),
                completed: 0,
                overflow: false,
                retired: 0,
                pending: None,
                presenting: false,
            });
            Ok(Self(PhantomData))
        })
    }
    pub fn finish(self) -> Recording {
        ACTIVE.take().expect("owned session")
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        ACTIVE.take();
    }
}

/// True only on the thread currently collecting frames.
pub fn is_recording() -> bool {
    ACTIVE.with_borrow(Option::is_some)
}
/// Multiple occurrences store their sum and envelope separately.
pub fn interval(name: &'static str, start: Instant, end: Instant) {
    active(|t| t.record(name, start, end))
}
pub fn count(name: &'static str, value: u64) {
    active(|t| t.add(name, value))
}
/// Attach delayed counters to the frame that issued the work. Use on the
/// recording thread before session finish. Cancelled sessions cannot write
/// to a subsequent recording, even when both used the same frame index.
#[derive(Clone, Copy)]
pub struct FrameCounters {
    session: u64,
    index: usize,
}
impl FrameCounters {
    pub fn current() -> Option<Self> {
        ACTIVE.with_borrow(|s| {
            let t = s.as_ref()?;
            (t.completed < t.frames.len()).then_some(Self {
                session: t.session,
                index: t.completed,
            })
        })
    }
    pub fn count(self, name: &'static str, value: u64) {
        active(|t| {
            if self.session == t.session {
                t.add_at(self.index, name, value)
            }
        })
    }
}
pub fn presented(now: Instant, elapsed: std::time::Duration) {
    active(|t| {
        let end = t.now(now);
        if let Some(row) = t.current() {
            row.end = end;
            row.start = end.saturating_sub(elapsed.as_nanos() as u64);
            t.completed += 1;
        } else {
            t.overflow = true;
        }
    })
}
pub struct Zone(&'static str, Option<Instant>);
pub fn zone(name: &'static str) -> Zone {
    Zone(
        name,
        ACTIVE.with_borrow(|state| state.as_ref().map(|_| Instant::now())),
    )
}
impl Drop for Zone {
    fn drop(&mut self) {
        if let Some(start) = self.1 {
            interval(self.0, start, Instant::now())
        }
    }
}

pub fn submitted(submission: FrameId, graph: u64) {
    active(|t| {
        if t.draws.len() == t.draws.capacity() {
            t.overflow = true;
            t.pending = None;
            return;
        }
        t.pending = Some(t.draws.len());
        t.draws.push(Draw {
            frame: t.completed + 1,
            graph,
            submission,
            metrics: None,
            presentation: None,
            outcome: "pending",
        });
    })
}
pub fn retired(id: FrameId, sample: SubmissionMetrics) {
    active(|t| {
        if let Some(draw) = t.draws.get_mut(t.retired)
            && draw.submission == id
        {
            draw.metrics = Some(sample);
            t.retired += 1;
        } else {
            t.overflow = true;
        }
    })
}
pub fn presenting<T>(callback: impl FnOnce() -> T) -> T {
    active(|t| t.presenting = true);
    let result = callback();
    active(|t| t.presenting = false);
    result
}
pub fn outcome(status: &'static str) {
    active(|t| {
        if let Some(index) = t.pending.take() {
            t.draws[index].outcome = status;
        }
    });
}

// A unique graph identity prevents late completions from a cancelled run
// from matching a reused index in the next session.
#[cfg(all(windows, feature = "presentation", sashiko_gpu_backend))]
pub(crate) fn tag() -> Option<(usize, u64)> {
    ACTIVE.with_borrow(|state| {
        let t = state.as_ref()?;
        let index = t.pending?;
        t.presenting.then_some((index, t.draws[index].graph))
    })
}
#[cfg(all(windows, feature = "presentation", sashiko_gpu_backend))]
pub(crate) fn delivered(sample: PresentationMetrics) -> bool {
    let Some((index, id)) = sample.trace else {
        return false;
    };
    ACTIVE.with_borrow_mut(|state| {
        let Some(t) = state else { return false };
        let Some(draw) = t.draws.get_mut(index).filter(|draw| draw.graph == id) else {
            return false;
        };
        if draw.presentation.replace(sample).is_some() {
            t.overflow = true;
        }
        true
    })
}
#[cfg(test)]
mod tests;
