use super::{SaveData, decode, encode, invalid};
use js_sys::Promise;
use std::{
    cell::Cell,
    future::poll_fn,
    io,
    rc::Rc,
    task::{Poll, Waker},
};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};

#[wasm_bindgen(module = "/src/save/indexed_db.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = openDatabase)]
    async fn open_database() -> Result<Database, JsValue>;
    #[wasm_bindgen(catch, js_name = readRecord)]
    async fn read_record(db: &JsValue, key: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = replaceRecord)]
    fn replace_record(db: &JsValue, key: &str, json: &str) -> Promise;
    #[wasm_bindgen(method)]
    fn close(this: &Database);
    type Database;
}

fn storage_error(error: JsValue) -> io::Error {
    io::Error::other(format!("IndexedDB: {error:?}"))
}

/// One application-defined key in this origin's IndexedDB.
pub struct SaveSlot {
    db: Database,
    key: String,
}

impl Drop for SaveSlot {
    fn drop(&mut self) {
        self.db.close();
    }
}

impl SaveSlot {
    pub async fn open(key: impl Into<String>) -> io::Result<Self> {
        Ok(Self {
            db: open_database().await.map_err(storage_error)?,
            key: key.into(),
        })
    }

    /// Only a missing record yields None. Invalid records return InvalidData.
    pub async fn read_optional<T: SaveData>(&self) -> io::Result<Option<T>> {
        let record = read_record(&self.db, &self.key)
            .await
            .map_err(storage_error)?;
        if record.is_undefined() {
            return Ok(None);
        }
        let json = record
            .as_string()
            .ok_or_else(|| invalid("expected JSON text"))?;
        decode(json.as_bytes()).map(Some)
    }

    fn replace<T: SaveData>(&self, value: &T) -> io::Result<JsFuture> {
        Ok(replace_record(&self.db, &self.key, &encode(value)?).into())
    }

    /// Create a serial writer without spawning a thread.
    pub fn writer<T: SaveData + 'static>(self) -> SaveWriter<T> {
        SaveWriter(Rc::new(State {
            slot: self,
            pending: Cell::new(None),
            active: Cell::new(0),
            error: Cell::new(None),
            waiter: Cell::new(None),
        }))
    }
}

struct State<T> {
    slot: SaveSlot,
    pending: Cell<Option<T>>,
    active: Cell<usize>,
    error: Cell<Option<io::Error>>,
    waiter: Cell<Option<Waker>>,
}

impl<T> State<T> {
    async fn finish(&self, write: io::Result<JsFuture>) {
        let result = match write {
            Ok(commit) => commit.await.map_err(storage_error),
            Err(err) => Err(err),
        };
        if let Err(err) = result {
            self.error.set(Some(err));
        }
    }
}

/// Writes whole snapshots in submission order, retaining only the newest waiting value.
pub struct SaveWriter<T>(Rc<State<T>>);

impl<T: SaveData + 'static> SaveWriter<T> {
    /// Defer encoding and I/O to the browser event loop.
    pub fn submit(&mut self, value: T) -> io::Result<()> {
        self.0.pending.set(Some(value));
        if self.0.active.get() == 0 {
            self.start(None);
        }
        Ok(())
    }

    /// Call from pagehide or visibilitychange. Queue a transaction immediately,
    /// even behind an active one. The browser may exit before it commits.
    pub fn submit_on_hide(&mut self, value: T) -> io::Result<()> {
        let write = self.0.slot.replace(&value)?;
        self.0.pending.set(None);
        self.start(Some(write));
        Ok(())
    }

    fn start(&self, first: Option<JsFuture>) {
        let state = self.0.clone();
        state.active.set(state.active.get() + 1);
        spawn_local(async move {
            if let Some(write) = first {
                state.finish(Ok(write)).await;
            }
            // IndexedDB orders overlapping readwrite transactions by creation
            // time. Only the last active task drains later submissions.
            while state.active.get() == 1
                && let Some(value) = state.pending.take()
            {
                let write = state.slot.replace(&value);
                drop(value);
                state.finish(write).await;
            }
            state.active.set(state.active.get() - 1);
            if state.active.get() == 0
                && let Some(waker) = state.waiter.take()
            {
                waker.wake();
            }
        });
    }

    /// Take the latest unreported write failure, even if a later write succeeded.
    pub fn take_error(&self) -> Option<io::Error> {
        self.0.error.take()
    }

    /// Await transaction completion while the page is still alive.
    pub async fn close(self) -> io::Result<()> {
        poll_fn(|cx| {
            if self.0.active.get() == 0 {
                Poll::Ready(self.take_error().map_or(Ok(()), Err))
            } else {
                self.0.waiter.set(Some(cx.waker().clone()));
                Poll::Pending
            }
        })
        .await
    }
}
