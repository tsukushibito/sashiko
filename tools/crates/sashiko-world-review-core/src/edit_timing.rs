//! Wall-clock steps on the editing thread. Workers are accounted for only
//! when the owner waits for them. No capture runs in the game.
use std::{cell::RefCell, marker::PhantomData, rc::Rc, time::Instant};

type Point = (&'static str, Instant);
thread_local! {
    static ACTIVE: RefCell<Option<Vec<Point>>> = const { RefCell::new(None) };
}

/// Attribute the following time to this step, up to the next marker.
pub fn step(name: &'static str) {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(events) = slot {
            events.push((name, Instant::now()));
        }
    });
}

/// A capture belongs to the thread that began it. Leaving an edit early
/// must not attribute later actions to the aborted one.
pub struct Capture(PhantomData<Rc<()>>);

impl Capture {
    /// Begin before sampling the input clock. Nested recordings are unsupported.
    pub fn begin() -> Self {
        ACTIVE.with_borrow_mut(|slot| {
            assert!(slot.is_none(), "nested edit recording");
            *slot = Some(Vec::with_capacity(48));
        });
        Self(PhantomData)
    }

    /// Finish with the same endpoints as the outer update timer. Keep
    /// repeated names in order (new revisions may publish two files).
    pub fn finish(self, start: Instant, end: Instant) -> Vec<(&'static str, f64)> {
        let events = ACTIVE.with_borrow_mut(|slot| slot.take().unwrap());
        let mut steps = Vec::with_capacity(events.len() + 1);
        let mut current = ("input_setup", start);
        for (name, at) in events.into_iter().chain([("end", end)]) {
            steps.push((current.0, (at - current.1).as_secs_f64() * 1e3));
            current = (name, at);
        }
        steps
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        ACTIVE.with_borrow_mut(|slot| *slot = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_owner_records_and_all_steps_partition_the_update() {
        let aborted = Capture::begin();
        step("discard");
        drop(aborted);
        let capture = Capture::begin();
        let start = Instant::now();
        step("flush");
        std::thread::spawn(|| step("unrelated")).join().unwrap();
        step("rename");
        step("flush");
        let end = Instant::now();
        let steps = capture.finish(start, end);
        assert!(
            steps
                .iter()
                .map(|s| s.0)
                .eq(["input_setup", "flush", "rename", "flush"])
        );
        let total: f64 = steps.iter().map(|s| s.1).sum();
        assert!((total - (end - start).as_secs_f64() * 1e3).abs() < 1e-6);
    }
}
