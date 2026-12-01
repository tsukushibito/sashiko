use std::{collections::BTreeMap, time::Instant};

pub(crate) type Seconds = BTreeMap<&'static str, f64>;

/// Optional wall-clock samples, accumulated on the calling thread.
#[derive(Default)]
pub(crate) struct Meter<'a>(pub Option<&'a mut Seconds>);

impl Meter<'_> {
    pub fn time<T>(&mut self, name: &'static str, f: impl FnOnce(&mut Self) -> T) -> T {
        let start = self.0.as_ref().map(|_| Instant::now());
        let result = f(self);
        if let (Some(start), Some(totals)) = (start, self.0.as_mut()) {
            *totals.entry(name).or_default() += start.elapsed().as_secs_f64();
        }
        result
    }
}
