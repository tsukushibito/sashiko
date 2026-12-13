use super::{RegionId, Request};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoaderStopped;

impl std::fmt::Display for LoaderStopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("region worker disconnected")
    }
}
impl std::error::Error for LoaderStopped {}

/// Nonblocking simulation-side I/O. The bound includes queued, running and completed jobs.
/// A cancelled request still consumes its slot until the reply is drained. Check its
/// generation with Regions::publish before installing any external resources.
pub struct RegionLoader<T, P = ()> {
    tx: SyncSender<(Request, P)>,
    rx: Receiver<(Request, T)>,
    available: usize,
    limit: usize,
}

impl<T: Send + 'static> RegionLoader<T> {
    pub fn new(
        limit: std::num::NonZeroUsize,
        mut load: impl FnMut(RegionId) -> T + Send + 'static,
    ) -> std::io::Result<Self> {
        Self::with_payload(limit, move |r, ()| load(r))
    }
    pub fn try_start(&mut self, request: Request) -> Result<bool, LoaderStopped> {
        self.try_start_with(request, ())
    }
}
impl<T: Send + 'static, P: Send + 'static> RegionLoader<T, P> {
    /// Each job owns its immutable input snapshot until processing completes.
    pub fn with_payload(
        limit: std::num::NonZeroUsize,
        mut load: impl FnMut(RegionId, P) -> T + Send + 'static,
    ) -> std::io::Result<Self> {
        let available = limit.get();
        let (tx, read) = mpsc::sync_channel::<(Request, P)>(available);
        let (send, rx) = mpsc::sync_channel(available);
        std::thread::Builder::new()
            .name("region loader".into())
            .spawn(move || {
                while let Ok((ticket, payload)) = read.recv() {
                    if send.send((ticket, load(ticket.region(), payload))).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            tx,
            rx,
            available,
            limit: limit.get(),
        })
    }

    /// Remaining credits before another completion must be drained.
    pub fn available(&self) -> usize {
        self.available
    }
    /// No queued jobs or unclaimed replies, including cancelled generations.
    pub fn is_idle(&self) -> bool {
        self.available == self.limit
    }

    /// False drops the payload and leaves the request with the caller for retry or cancellation.
    pub fn try_start_with(&mut self, request: Request, payload: P) -> Result<bool, LoaderStopped> {
        if self.available == 0 {
            return Ok(false);
        }
        match self.tx.try_send((request, payload)) {
            Ok(()) => {
                self.available -= 1;
                Ok(true)
            }
            Err(TrySendError::Full(_)) => Ok(false),
            Err(TrySendError::Disconnected(_)) => Err(LoaderStopped),
        }
    }

    pub fn try_finish(&mut self) -> Result<Option<(Request, T)>, LoaderStopped> {
        match self.rx.try_recv() {
            Ok(item) => {
                self.available += 1;
                Ok(Some(item))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(LoaderStopped),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::{PublishError, Regions};

    #[test]
    fn old_result_holds_credit_but_cannot_replace_revisited_cell() {
        let mut table = Regions::<RegionId>::new(1);
        let mut io = RegionLoader::new(1.try_into().unwrap(), |id| id).unwrap();
        let cell = RegionId { x: 0, z: 0 };
        let old = table.request(cell).unwrap();
        assert_eq!(io.try_start(old), Ok(true));
        assert!(table.cancel(old));
        let new = table.request(cell).unwrap();
        assert_eq!(io.try_start(new), Ok(false));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        for expected in [old, new] {
            let (request, tile) = loop {
                if let Some(v) = io.try_finish().unwrap() {
                    break v;
                }
                assert!(std::time::Instant::now() < until);
                std::thread::yield_now();
            };
            assert_eq!(request, expected);
            let installed = table.publish(request, 1, || Ok::<_, ()>(tile));
            if request == old {
                assert_eq!(installed, Err(PublishError::Stale));
                assert!(table.loading(new));
                assert!(io.try_start(new).unwrap());
            } else {
                installed.unwrap();
            }
        }
        assert_eq!(table.retire(new), Some(cell));
    }

    #[test]
    fn round_trip_across_four_square_kilometres_keeps_nine_slots() {
        let mut regions = Regions::new(9);
        let route = (0..20).flat_map(|z| {
            (0..20).map(move |i| RegionId {
                x: if z % 2 == 0 { i } else { 19 - i },
                z,
            })
        });
        let mut loaded = 0;
        for center in route.clone().chain(route.rev()) {
            loop {
                let old = regions
                    .requests()
                    .find(|r| !r.region().neighbors_or_same(center));
                let Some(old) = old else { break };
                assert_eq!(regions.retire(old), Some(old.region()));
            }
            for id in center
                .neighborhood()
                .filter(|id| (0..20).contains(&id.x) && (0..20).contains(&id.z))
            {
                if regions.active(id).is_none() {
                    let r = regions.request(id).unwrap();
                    regions.publish(r, loaded, || Ok::<_, ()>(id)).unwrap();
                    loaded += 1;
                }
            }
            assert_eq!(regions.active(center).unwrap().0, &center);
            assert!(regions.resident().count() <= 9);
        }
        assert!(loaded > 2000);
        assert_eq!(
            RegionId {
                x: i32::MIN,
                z: i32::MAX
            }
            .neighborhood()
            .count(),
            4
        );
    }
}
