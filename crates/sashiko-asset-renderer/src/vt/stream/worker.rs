//! A fixed number of buffers circulates between the caller and one I/O
//! worker. Neither a slow file nor GPU backpressure can grow the queue.
use super::{PageTicket, Source, TextureId};
use std::{
    io,
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
};

pub(super) struct Job {
    pub texture: TextureId,
    pub ticket: PageTicket,
    pub bytes: Box<[u8]>,
    pub source: Source,
    pub payload: usize,
    pub failed: bool,
    #[cfg(feature = "metrics")]
    pub elapsed: std::time::Duration,
}

pub(super) struct Worker {
    request: Option<SyncSender<Job>>,
    responses: Receiver<Job>,
    join: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(n: usize) -> io::Result<Self> {
        let (request, rx) = mpsc::sync_channel::<Job>(n);
        let (tx, responses) = mpsc::sync_channel(n);
        let join = thread::Builder::new()
            .name("texture pages".into())
            .spawn(move || {
                while let Ok(mut job) = rx.recv() {
                    // Use the payload reserved by the plan. Never ask a
                    // provider for a new buffer size after preparation.
                    #[cfg(feature = "metrics")]
                    let start = std::time::Instant::now();
                    job.failed = job
                        .source
                        .produce(job.ticket.key(), &mut job.bytes[..job.payload])
                        .is_err();
                    #[cfg(feature = "metrics")]
                    {
                        job.elapsed = start.elapsed();
                    }
                    // The two bounded queues share exactly n buffers.
                    if tx.send(job).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            request: Some(request),
            responses,
            join: Some(join),
        })
    }
    pub fn submit(&self, job: Job) -> io::Result<()> {
        self.request
            .as_ref()
            .unwrap()
            .try_send(job)
            .map_err(|_| io::Error::other("VT worker stopped or queue unavailable"))
    }
    pub fn poll(&self) -> io::Result<Option<Job>> {
        match self.responses.try_recv() {
            Ok(job) => Ok(Some(job)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(io::Error::other("VT worker stopped")),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.request.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
