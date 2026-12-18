//! A job carries the actual preallocated slot across the worker boundary.
//! There can be only one request for a given immutable page. Cancellation
//! returns its credit after the worker has returned the slot.
use super::{Archive, Forest, History, Page, STRIDE};
use crate::{
    streaming::capacity::{Importance, Outcome},
    streaming::{StreamBudget, StreamCost},
};
use std::{
    io,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

struct Job {
    index: usize,
    page: Page,
    valid: bool,
}

pub(super) struct Worker {
    tx: Option<SyncSender<Job>>,
    rx: Receiver<Job>,
    thread: Option<thread::JoinHandle<()>>,
    limit: usize,
}

impl Worker {
    pub(super) fn new(mut archive: Archive, mut bytes: Vec<u8>, limit: usize) -> io::Result<Self> {
        let (tx, inbox) = mpsc::sync_channel::<Job>(limit);
        let (send, rx) = mpsc::sync_channel(limit);
        let started = std::sync::Arc::new(std::sync::Barrier::new(2));
        let ready = started.clone();
        let thread = thread::Builder::new()
            .name("forest pages".into())
            .spawn(move || {
                ready.wait();
                loop {
                    // A blocking channel receive can grow its waiter list
                    // on the first idle frame. Use the thread's own wake
                    // token even when jobs arrive just before parking.
                    let mut job = match inbox.try_recv() {
                        Ok(job) => job,
                        Err(mpsc::TryRecvError::Empty) => {
                            thread::park();
                            continue;
                        }
                        Err(mpsc::TryRecvError::Disconnected) => break,
                    };
                    job.valid = job.page.load(&mut archive, job.index, &mut bytes).is_ok();
                    if send.try_send(job).is_err() {
                        break;
                    }
                }
            })?;
        started.wait();
        Ok(Self {
            tx: Some(tx),
            rx,
            thread: Some(thread),
            limit,
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Both queues together own at most limit slots. Every outstanding
        // reply can fit even when the caller no longer drains the inbox.
        self.tx.take();
        if let Some(handle) = self.thread.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

impl Forest {
    pub(super) fn service(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        while let Ok(job) = worker.rx.try_recv() {
            let state = &mut self.states[job.index];
            state.pending = false;
            self.stats.pending -= 1;
            if !job.valid {
                state.failures += 1;
                self.stats.failures += 1;
                self.free.push(job.page);
                continue;
            }
            self.stats.bytes_read += (self.nodes[job.index].count() * STRIDE) as u64;
            if !state.wanted {
                self.stats.cancelled += 1;
                self.free.push(job.page);
            } else {
                self.resident.push(job.index);
                state.page = Some(job.page);
                self.stats.resident += 1;
            }
        }
        let mut frame = StreamBudget::new(self.budget.per_frame);
        for &index in &self.order {
            let state = &mut self.states[index];
            if state.pending || state.page.is_some() || state.failures >= 3 {
                continue;
            }
            if self.stats.pending == worker.limit || self.free.is_empty() {
                self.stats.deferred += 1;
                break;
            }
            let n = self.nodes[index].count() as u64;
            let cost = StreamCost {
                cpu_bytes: n
                    * (size_of::<History>()
                        + size_of::<super::Placement>()
                        + size_of::<super::Instance>()) as u64,
                gpu_bytes: n * 96 * self.draw_limit as u64,
                upload_bytes: n * 96 * self.draw_limit as u64,
                io_bytes: n * STRIDE as u64,
                cpu_micros: 20 + n * 2,
            };
            if frame.admit(cost, 1, Importance::Deferrable) != Ok(Outcome::Accepted) {
                self.stats.deferred += 1;
                continue;
            }
            let job = Job {
                index,
                page: self.free.pop().unwrap(),
                valid: false,
            };
            match worker.tx.as_ref().unwrap().try_send(job) {
                Ok(()) => {
                    worker.thread.as_ref().unwrap().thread().unpark();
                    state.pending = true;
                    self.stats.requests += 1;
                    self.stats.pending += 1;
                    self.stats.bytes_requested += cost.io_bytes;
                }
                Err(mpsc::TrySendError::Full(job) | mpsc::TrySendError::Disconnected(job)) => {
                    self.free.push(job.page);
                    self.stats.deferred += 1;
                    break;
                }
            }
        }
    }

    pub(super) fn reclaim(&mut self) {
        if self.worker.is_none() {
            return;
        }
        self.resident.retain(|&i| {
            let state = &mut self.states[i];
            if !state.wanted
                && !state.visible
                && state.phase == 0
                && let Some(page) = state.page.take()
            {
                self.free.push(page);
                self.stats.resident -= 1;
                return false;
            }
            true
        });
    }
}
