//! Bounded, caller-drained storage. Pending work owns its sample, without
//! pinning a compiled graph or retaining native queries after retirement.
use super::GpuTiming;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

/// Optional detail for profiled native Graph submissions. Clone to share the
/// collector with the runtime. Drain with [Self::take] after polling completion.
#[derive(Clone)]
pub struct PassProfiler {
    shared: Arc<Mutex<Storage>>,
    frame_images_only: bool,
    split_name: Option<Arc<str>>,
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    pub(crate) queries: u32,
}

struct Storage {
    free: Vec<Data>,
    ready: VecDeque<Data>,
}

struct Data {
    graph: u64,
    names: String,
    // End byte in the packed UTF-8 string, then elapsed interval.
    entries: Vec<(usize, GpuTiming)>,
    split: Option<PassSplit>,
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    counters: Vec<[u64; 2]>,
    total: GpuTiming,
    tail: GpuTiming,
}

/// Two intervals nested in one pass. The boundary follows the leading
/// barriers, before the operation. Neither interval isolates pipeline stalls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassSplit {
    /// Zero-based executed pass index in [PassSample::passes].
    pub index: usize,
    pub before_commands: GpuTiming,
    pub commands: GpuTiming,
}

impl PassProfiler {
    /// Prepare room for pending, queued and caller-held samples combined.
    /// Limits on executed passes and total UTF-8 name bytes are per Graph.
    /// Panics if the queries per sample cannot be represented by the native API.
    pub fn new(samples: usize, max_passes: u32, name_bytes: usize) -> Self {
        Self::with_split(samples, max_passes, name_bytes, None)
    }

    /// Optionally reserve one extra Vulkan timestamp per Graph for the
    /// first executed pass matching the exact name. D3D12 rejects this mode.
    pub fn with_split(
        samples: usize,
        max_passes: u32,
        name_bytes: usize,
        vulkan_pass: Option<&str>,
    ) -> Self {
        let extra = 2 + u32::from(vulkan_pass.is_some());
        let queries = max_passes
            .checked_add(extra)
            .expect("too many timestamp queries");
        let free = (0..samples)
            .map(|_| Data {
                graph: 0,
                names: String::with_capacity(name_bytes),
                entries: Vec::with_capacity((queries - extra) as usize),
                split: None,
                #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
                counters: Vec::with_capacity(queries as usize),
                total: GpuTiming::NotReady,
                tail: GpuTiming::NotReady,
            })
            .collect();
        Self {
            split_name: vulkan_pass.map(Arc::from),
            frame_images_only: false,
            shared: Arc::new(Mutex::new(Storage {
                free,
                ready: VecDeque::with_capacity(samples),
            })),
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            queries,
        }
    }

    pub fn split_name(&self) -> Option<&str> {
        self.split_name.as_deref()
    }

    /// Restrict this handle to Graphs with an explicit frame image export.
    /// Background uploads on the same runtime then consume no pass samples.
    pub fn frame_images_only(mut self) -> Self {
        self.frame_images_only = true;
        self
    }

    /// Pop in retirement order. Dropping the sample returns its capacity.
    pub fn take(&self) -> Option<PassSample> {
        let data = self.shared.lock().unwrap().ready.pop_front()?;
        Some(PassSample {
            owner: self.clone(),
            data: Some(data),
        })
    }
}

/// One completed Graph. Times partition its GPU interval at end-of-pass
/// markers. Overlapping work means these are not isolated pass costs.
pub struct PassSample {
    owner: PassProfiler,
    data: Option<Data>,
}

impl PassSample {
    /// Absent in normal profiles and when the selected pass did not execute.
    pub fn split(&self) -> Option<PassSplit> {
        self.data.as_ref().unwrap().split
    }
    pub fn graph_id(&self) -> u64 {
        self.data.as_ref().unwrap().graph
    }
    pub fn total(&self) -> GpuTiming {
        self.data.as_ref().unwrap().total
    }
    /// Work after the last marker, including any final resource transitions.
    pub fn tail(&self) -> GpuTiming {
        self.data.as_ref().unwrap().tail
    }
    /// Executed order, retaining repeated names. Includes leading barriers.
    pub fn passes(&self) -> impl ExactSizeIterator<Item = (&str, GpuTiming)> {
        let data = self.data.as_ref().unwrap();
        let mut start = 0;
        data.entries.iter().map(move |&(end, time)| {
            let name = &data.names[start..end];
            start = end;
            (name, time)
        })
    }
}

impl Drop for PassSample {
    fn drop(&mut self) {
        if let Some(data) = self.data.take() {
            self.owner.shared.lock().unwrap().free.push(data);
        }
    }
}

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
mod native {
    use super::*;
    use crate::capacity::{CapacityRecovery, RuntimeCapacityError, RuntimeCapacityKind};

    impl PassProfiler {
        pub(crate) fn acquire(
            &self,
            graph: &crate::graph::CompiledGraph,
        ) -> Result<Option<PassSample>, RuntimeCapacityError> {
            if self.frame_images_only && graph.data().frame_image.is_none() {
                return Ok(None);
            }
            self.reserve(graph.graph_id(), graph.ordered_pass_names())
                .map(Some)
        }

        fn reserve<'a>(
            &self,
            graph: u64,
            names: impl Iterator<Item = &'a str>,
        ) -> Result<PassSample, RuntimeCapacityError> {
            let capacity = |limit: usize, requested: usize| {
                RuntimeCapacityError::new(
                    RuntimeCapacityKind::TimingSamples,
                    CapacityRecovery::Reconfigure,
                    Some(limit as u64),
                    Some(requested as u64),
                )
            };
            let mut storage = self.shared.lock().unwrap();
            let data = storage.free.pop().ok_or_else(|| {
                RuntimeCapacityError::new(
                    RuntimeCapacityKind::TimingSamples,
                    CapacityRecovery::ReleaseResults,
                    None,
                    None,
                )
            })?;
            drop(storage);
            let mut sample = PassSample {
                owner: self.clone(),
                data: Some(data),
            };
            let d = sample.data.as_mut().unwrap();
            d.graph = graph;
            d.names.clear();
            d.entries.clear();
            d.split = None;
            let max = (self.queries - 2 - u32::from(self.split_name.is_some())) as usize;
            for name in names {
                let needed = d.names.len().saturating_add(name.len());
                if needed > d.names.capacity() {
                    return Err(capacity(d.names.capacity(), needed));
                }
                if d.entries.len() == max {
                    return Err(capacity(max, max + 1));
                }
                if d.split.is_none() && self.split_name() == Some(name) {
                    d.split = Some(PassSplit {
                        index: d.entries.len(),
                        before_commands: GpuTiming::NotReady,
                        commands: GpuTiming::NotReady,
                    });
                }
                d.names.push_str(name);
                d.entries.push((needed, GpuTiming::NotReady));
            }
            d.counters.clear();
            d.counters
                .resize(d.entries.len() + 2 + usize::from(d.split.is_some()), [0; 2]);
            Ok(sample)
        }
    }

    impl PassSample {
        #[cfg(feature = "vulkan")]
        pub(crate) fn query_count(&self) -> u32 {
            // Bounded by the checked query stride at collector creation.
            self.data.as_ref().unwrap().counters.len() as u32
        }

        pub(crate) fn counters(&mut self) -> &mut [[u64; 2]] {
            &mut self.data.as_mut().unwrap().counters
        }

        pub(crate) fn publish(mut self, interval: impl Fn(u64, u64) -> GpuTiming) -> GpuTiming {
            let mut d = self.data.take().unwrap();
            let pair = |a: usize, b: usize| {
                let [start, ready_a] = d.counters[a];
                let [end, ready_b] = d.counters[b];
                if ready_a == 0 || ready_b == 0 {
                    GpuTiming::NotReady
                } else {
                    interval(start, end)
                }
            };
            for (i, entry) in d.entries.iter_mut().enumerate() {
                entry.1 = pair(i, i + 1);
            }
            // Preserve pass-end indices. The optional interior marker is
            // stored just before Graph end, independent of recording order.
            let end = d.counters.len() - 1;
            if let Some(split) = &mut d.split {
                split.before_commands = pair(split.index, end - 1);
                split.commands = pair(end - 1, split.index + 1);
            }
            d.tail = pair(d.entries.len(), end);
            let total = pair(0, end);
            d.total = total;
            self.owner.shared.lock().unwrap().ready.push_back(d);
            total
        }
    }

    #[cfg(test)]
    impl PassProfiler {
        pub(crate) fn check_graph(&self, expected: &[&str], total: GpuTiming) {
            let sample = self.take().expect("completed pass sample");
            assert_eq!(sample.total(), total);
            assert!(
                sample
                    .passes()
                    .map(|(name, _)| name)
                    .eq(expected.iter().copied())
            );
            let elapsed = |time| match time {
                GpuTiming::Available { elapsed, .. } => elapsed.as_nanos(),
                other => panic!("missing GPU timestamp: {other:?}"),
            };
            let sum = sample.passes().map(|(_, time)| elapsed(time)).sum::<u128>()
                + elapsed(sample.tail());
            assert!(sum.abs_diff(elapsed(total)) <= expected.len() as u128 + 1);
            let index = expected
                .iter()
                .position(|&name| Some(name) == self.split_name());
            assert_eq!(sample.split().map(|s| s.index), index);
            if let Some(s) = sample.split() {
                let pass = sample.passes().nth(s.index).unwrap().1;
                let parts = elapsed(s.before_commands) + elapsed(s.commands);
                assert!(parts.abs_diff(elapsed(pass)) <= 1);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn split_preserves_pass_indices_tail_and_unavailable_results() {
            let pool = PassProfiler::with_split(1, 3, 16, Some("杉"));
            assert_eq!(pool.queries, 6);
            assert!(pool.reserve(0, ["", "", "", ""].into_iter()).is_err());
            let ns = |n| GpuTiming::Available {
                ticks: [0, 0],
                elapsed: std::time::Duration::from_nanos(n),
                timestamp_period_ns: 1.,
                valid_bits: 64,
            };
            for ready in [1, 0] {
                let mut s = pool.reserve(4, ["a", "杉", "杉"].into_iter()).unwrap();
                s.counters().copy_from_slice(&[
                    [1, 1],
                    [4, 1],
                    [11, 1],
                    [12, 1],
                    [6, ready],
                    [16, 1],
                ]);
                assert_eq!(s.publish(|a, b| ns(b - a)), ns(15));
                let sample = pool.take().unwrap();
                assert_eq!(
                    sample.passes().collect::<Vec<_>>(),
                    [("a", ns(3)), ("杉", ns(7)), ("杉", ns(1))]
                );
                let split = sample.split().unwrap();
                assert_eq!(split.index, 1);
                let part = |n| {
                    if ready != 0 {
                        ns(n)
                    } else {
                        GpuTiming::NotReady
                    }
                };
                assert_eq!(split.before_commands, part(2));
                assert_eq!(split.commands, part(5));
                assert_eq!(sample.tail(), ns(4));
            }
            let mut missing = pool.reserve(5, ["a"].into_iter()).unwrap();
            assert!(missing.split().is_none());
            assert_eq!(missing.counters().len(), 3);
        }

        #[test]
        fn frame_filter_ignores_auxiliary_submissions_before_reservation() {
            let graph = crate::graph::Graph::test_new().compile().unwrap();
            let pool = PassProfiler::new(0, 0, 0);
            assert!(pool.acquire(&graph).is_err());
            assert!(pool.frame_images_only().acquire(&graph).unwrap().is_none());
        }

        #[test]
        fn bounded_storage_survives_cancel_and_held_results() {
            let pool = PassProfiler::new(1, 2, 6);
            assert!(pool.reserve(1, ["1234567"].into_iter()).is_err());
            assert!(pool.reserve(1, ["", "", ""].into_iter()).is_err());
            drop(pool.reserve(1, [].into_iter()).unwrap());
            let mut sample = pool.reserve(2, ["杉", "杉"].into_iter()).unwrap();
            sample
                .counters()
                .copy_from_slice(&[[1, 1], [4, 1], [6, 0], [9, 1]]);
            let ns = |n| GpuTiming::Available {
                ticks: [0, 0],
                elapsed: std::time::Duration::from_nanos(n),
                timestamp_period_ns: 1.,
                valid_bits: 64,
            };
            assert_eq!(sample.publish(|a, b| ns(b - a)), ns(8));
            let result = pool.take().unwrap();
            assert_eq!(result.graph_id(), 2);
            assert_eq!(
                result.passes().collect::<Vec<_>>(),
                [("杉", ns(3)), ("杉", GpuTiming::NotReady)]
            );
            assert_eq!(result.tail(), GpuTiming::NotReady);
            assert!(pool.reserve(3, [].into_iter()).is_err());
            drop(result);
            let mut empty = pool.reserve(3, [].into_iter()).unwrap();
            empty.counters().copy_from_slice(&[[3, 1], [4, 1]]);
            empty.publish(|a, b| ns(b - a));
            assert_eq!(pool.take().unwrap().tail(), ns(1));
        }
    }
}
