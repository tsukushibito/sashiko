use super::{SaveData, decode, encode};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
};

/// Each directory stores one logical slot.
pub struct SaveSlot {
    dir: PathBuf,
}

impl SaveSlot {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            dir: directory.into(),
        }
    }

    pub fn read<T: SaveData>(&self) -> io::Result<T> {
        Ok(self.read_optional()?.unwrap_or_default())
    }

    /// Only a missing record yields None. Invalid records return InvalidData.
    pub fn read_optional<T: SaveData>(&self) -> io::Result<Option<T>> {
        match fs::read(self.dir.join("data.json")) {
            Ok(bytes) => decode(&bytes).map(Some),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn lock(&self) -> io::Result<File> {
        fs::create_dir_all(&self.dir)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join("write.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    /// Serialize the entire read-modify-write operation across processes.
    pub fn update<T: SaveData>(&self, edit: impl FnOnce(&mut T)) -> io::Result<T> {
        let _lock = self.lock()?;
        let mut value: T = self.read()?;
        edit(&mut value);
        self.publish(&encode(&value)?)?;
        Ok(value)
    }

    // Caller holds write.lock until the rename and directory sync finish.
    fn publish(&self, json: &str) -> io::Result<()> {
        let temporary = self.dir.join("pending.json");
        {
            let mut file = File::create(&temporary)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(temporary, self.dir.join("data.json"))?;
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    fn replace<T: SaveData>(&self, value: &T) -> io::Result<()> {
        let json = encode(value)?;
        let _lock = self.lock()?;
        self.publish(&json)
    }

    /// Start one worker for whole snapshots. Replacements do not merge edits.
    pub fn writer<T: SaveData + Send + 'static>(self) -> io::Result<SaveWriter<T>> {
        let pending = Arc::new(Mutex::new(None::<T>));
        let error = Arc::new(Mutex::new(None));
        let (wake, events) = mpsc::sync_channel(1);
        let worker = {
            let pending = pending.clone();
            let error = error.clone();
            thread::Builder::new().spawn(move || {
                for () in events {
                    // Never hold the mailbox while running application code or I/O.
                    let next = pending.lock().unwrap().take();
                    if let Some(value) = next
                        && let Err(err) = self.replace(&value)
                    {
                        *error.lock().unwrap() = Some(err);
                    }
                }
            })?
        };
        Ok(SaveWriter {
            pending,
            error,
            wake,
            worker,
        })
    }
}

/// One write in flight and at most one newer snapshot waiting.
pub struct SaveWriter<T> {
    pending: Arc<Mutex<Option<T>>>,
    error: Arc<Mutex<Option<io::Error>>>,
    wake: SyncSender<()>,
    worker: JoinHandle<()>,
}

impl<T> SaveWriter<T> {
    /// Queue a replacement without waiting for storage. Supersedes any queued snapshot.
    pub fn submit(&mut self, value: T) -> io::Result<()> {
        let previous = self.pending.lock().unwrap().replace(value);
        drop(previous);
        match self.wake.try_send(()) {
            Ok(()) | Err(TrySendError::Full(())) => Ok(()),
            Err(TrySendError::Disconnected(())) => Err(io::Error::other("save worker stopped")),
        }
    }

    /// Take the latest unreported write failure, even if a later write succeeded.
    pub fn take_error(&self) -> Option<io::Error> {
        self.error.lock().unwrap().take()
    }

    /// Wait for the final snapshot and report any unobserved failure.
    pub fn close(self) -> io::Result<()> {
        drop(self.wake);
        self.worker
            .join()
            .map_err(|_| io::Error::other("save worker panicked"))?;
        self.error.lock().unwrap().take().map_or(Ok(()), Err)
    }
}

/// Stable per-user storage root for a single application.
pub fn user_directory(app: &str) -> io::Result<PathBuf> {
    if app.is_empty()
        || !app
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid application identifier",
        ));
    }
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| Path::new(&p).join(".local/share")));
    root.filter(|p| Path::new(p).is_absolute())
        .map(|p| p.join("sashiko").join(app))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "no user data directory; specify a storage directory",
            )
        })
}
