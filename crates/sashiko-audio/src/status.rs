//! Read-only observations shared by the renderer, control thread and device.
use serde::Serialize;
use std::sync::atomic::AtomicU64;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct AudioStats {
    pub clock: u64,
    pub active: usize,
    pub physical: usize,
    pub rejected: u64,
    pub missed_starts: u64,
    pub bytes: usize,
    pub underruns: u64,
}
/// Read-only device and control queue counters, sampled off the callback.
#[cfg(feature = "metrics")]
#[derive(Debug, Clone, Copy)]
pub struct AudioMetrics {
    pub callback_ns: u64,
    pub max_callback_ns: u64,
    pub callbacks: u64,
    pub total_callback_ns: u64,
    pub late: u64,
    pub commands_free: usize,
    pub buses: usize,
}

#[derive(Default)]
pub(crate) struct Status {
    #[cfg(feature = "metrics")]
    pub(crate) callback_ns: AtomicU64,
    #[cfg(feature = "metrics")]
    pub(crate) max_callback_ns: AtomicU64,
    #[cfg(feature = "metrics")]
    pub(crate) callbacks: AtomicU64,
    #[cfg(feature = "metrics")]
    pub(crate) total_callback_ns: AtomicU64,
    #[cfg(feature = "metrics")]
    pub(crate) late: AtomicU64,
    pub(crate) latency: AtomicU64,
    pub(crate) peaks: Vec<AtomicU64>,
    pub(crate) clock: AtomicU64,
    pub(crate) active: AtomicU64,
    pub(crate) physical: AtomicU64,
    pub(crate) underruns: AtomicU64,
    pub(crate) missed_starts: AtomicU64,
    pub(crate) position: Vec<AtomicU64>,
}

impl Status {
    pub(crate) fn new(buses: usize, logical: usize) -> Self {
        Self {
            peaks: (0..buses).map(|_| AtomicU64::new(0)).collect(),
            position: (0..logical).map(|_| AtomicU64::new(0)).collect(),
            ..Default::default()
        }
    }
}
