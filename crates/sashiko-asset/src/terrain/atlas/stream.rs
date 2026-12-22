//! One bounded reader per moving window. No disk I/O, decoding, waits or
//! last-owner page drops on the view's advance path. Capacity is shared
//! between in-flight sectors and the return queue, including stale replies.
use super::*;
use std::{
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
};

struct Request<T> {
    ticket: Ticket,
    retire: Option<(Sector, T)>,
}
struct Response<T> {
    ticket: Ticket,
    result: Result<(Sector, T), io::ErrorKind>,
}

#[derive(Debug)]
pub struct Update {
    pub id: TileId,
    pub status: Arrival,
    pub error: Option<io::ErrorKind>,
    pub evicted: Option<TileId>,
    pub transferred: u64,
}

/// Thread startup and shutdown are idle-boundary operations. Poll once or
/// more per tick up to the caller's publish budget. Failure leaves the
/// coarse page visible until an explicit retry or a change of view.
pub struct AtlasStream<T = ()> {
    view: AtlasWindow,
    prepared: Box<[Option<T>]>,
    requests: Option<SyncSender<Request<T>>>,
    replies: Receiver<Response<T>>,
    reader: Option<thread::JoinHandle<()>>,
    retire: Vec<(Sector, T)>,
    limit: usize,
    pending: usize,
}

impl AtlasStream {
    pub fn new(atlas: TerrainAtlas, point: [f32; 2], width: u16, limit: usize) -> io::Result<Self> {
        Self::with_preparation(atlas, point, width, limit, |_| Ok(()))
    }
}

impl<T: Send + 'static> AtlasStream<T> {
    /// Build a consumer's payload on the reading thread. A page and its
    /// payload are installed together. Failed, cancelled and displaced work
    /// follow the same return path, including when a slot is reused.
    pub fn with_preparation(
        atlas: TerrainAtlas,
        point: [f32; 2],
        width: u16,
        limit: usize,
        mut prepare: impl FnMut(&Sector) -> io::Result<T> + Send + 'static,
    ) -> io::Result<Self> {
        if !(1..=4).contains(&limit) {
            return Err(invalid("atlas read-ahead capacity"));
        }
        let view = AtlasWindow::new(atlas.clone(), point, width)?;
        let (tx, rx) = mpsc::sync_channel::<Request<T>>(limit);
        let (out, replies) = mpsc::sync_channel(limit);
        let reader = thread::Builder::new()
            .name("terrain-atlas".into())
            .spawn(move || {
                while let Ok(Request { ticket, retire }) = rx.recv() {
                    drop(retire);
                    let result = atlas
                        .read(ticket.id())
                        .and_then(|sector| {
                            let payload = prepare(&sector)?;
                            Ok((sector, payload))
                        })
                        .map_err(|e| e.kind());
                    if out.send(Response { ticket, result }).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            prepared: view.sectors().map(|_| None).collect(),
            view,
            requests: Some(tx),
            replies,
            reader: Some(reader),
            retire: Vec::with_capacity(limit),
            limit,
            pending: 0,
        })
    }
    pub fn window(&self) -> &AtlasWindow {
        &self.view
    }
    pub fn prepared(&self, id: TileId) -> Option<&T> {
        self.view.get(id)?;
        self.prepared[self.view.address(id)].as_ref()
    }
    pub fn prepared_mut(&mut self, id: TileId) -> Option<&mut T> {
        self.view.get(id)?;
        self.prepared[self.view.address(id)].as_mut()
    }
    pub fn move_to(&mut self, point: [f32; 2]) -> bool {
        self.view.move_to(point)
    }
    pub fn advance(&mut self, step: u8) {
        self.view.advance(step)
    }
    pub fn retry(&mut self, id: TileId) -> bool {
        self.view.retry(id)
    }
    pub fn pending(&self) -> usize {
        self.pending
    }
    pub fn poll(&mut self) -> io::Result<Option<Update>> {
        let event = match self.replies.try_recv() {
            Ok(Response { ticket, result }) => {
                self.pending -= 1;
                let id = ticket.id();
                let mut event = Update {
                    id,
                    status: Arrival::Stale,
                    error: None,
                    evicted: None,
                    transferred: 0,
                };
                match result {
                    Ok((page, payload)) => {
                        event.transferred = page.bytes();
                        let (status, unused) = self.view.complete(ticket, page);
                        event.status = status;
                        let spare = if event.status == Arrival::Published {
                            event.evicted = unused.as_ref().map(Sector::id);
                            self.prepared[self.view.address(id)].replace(payload)
                        } else {
                            Some(payload)
                        };
                        debug_assert_eq!(unused.is_some(), spare.is_some());
                        if let Some(pair) = unused.zip(spare) {
                            self.retire.push(pair);
                        }
                    }
                    Err(kind) => {
                        event.error = Some(kind);
                        if self.view.fail(ticket) {
                            event.status = Arrival::Invalid;
                        }
                    }
                }
                Some(event)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => return Err(io::ErrorKind::BrokenPipe.into()),
        };
        while self.pending < self.limit {
            let Some(ticket) = self.view.request() else {
                break;
            };
            let request = Request {
                ticket,
                retire: self.retire.pop(),
            };
            if let Err(e) = self.requests.as_ref().unwrap().try_send(request) {
                let req = match e {
                    mpsc::TrySendError::Full(r) | mpsc::TrySendError::Disconnected(r) => r,
                };
                if let Some(p) = req.retire {
                    self.retire.push(p);
                }
                self.view.cancel(ticket);
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.pending += 1;
        }
        debug_assert!(self.pending + self.retire.len() <= self.limit);
        Ok(event)
    }
}
impl<T> Drop for AtlasStream<T> {
    fn drop(&mut self) {
        drop(self.requests.take());
        // There is a reply slot for each outstanding request, so closing
        // never waits on an unconsumed reply or needs to pump the view.
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
