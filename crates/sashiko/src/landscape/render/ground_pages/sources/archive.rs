//! One immutable, seekable file per terrain revision. The index stays
//! resident. A single preallocated payload travels to the worker and back.
use super::{Baked, Chart, Key, Layout, Path, Result, TerrainDetail};
use sashiko_asset::Digest;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
};

struct Record {
    start: u64,
    len: usize,
    hash: Digest,
}

pub(super) struct Archive {
    file: File,
    n: usize,
    index: Vec<Record>,
    pub(super) apron: Vec<u8>,
    decoder: Option<super::compact::Decoder>,
}

pub(super) struct Tile {
    pub key: Key,
    pub bytes: Box<[u8]>,
    pub len: usize,
    pub failed: bool,
    pub sent: usize,
}
impl Tile {
    pub fn new(l: Layout) -> Self {
        Self {
            key: [0; 2],
            bytes: vec![0; l.max_bytes()].into_boxed_slice(),
            len: 0,
            failed: false,
            sent: 0,
        }
    }
    pub fn masks(&self, l: Layout) -> [&[u8]; 2] {
        let m = l.mask_bytes();
        [&self.bytes[..m], &self.bytes[m..2 * m]]
    }
    pub fn chart(&self, l: Layout) -> &[u8] {
        &self.bytes[2 * l.mask_bytes()..self.len]
    }
}

// Include the geometry actually used by the chart, not just the base
// height field or its edit generation. Never reuse a cache by path alone.
fn revision(detail: &TerrainDetail, baked: &Baked) -> Digest {
    let grid = detail.base().grid();
    let mut identity = b"Sashiko ground inputs v2".to_vec();
    identity.extend(Digest::of(&baked.habitat).to_bytes());
    identity.extend(Digest::of(&baked.extra).to_bytes());
    let mut data = Vec::new();
    for id in grid.tiles() {
        let tile = detail.tile(id).unwrap();
        data.clear();
        data.extend((tile.vertices().len() as u64).to_le_bytes());
        for v in tile.vertices() {
            data.extend(v.to_array().map(f32::to_le_bytes).as_flattened());
        }
        for face in tile.triangles() {
            data.extend(face.map(u32::to_le_bytes).as_flattened());
        }
        identity.extend(Digest::of(&data).to_bytes());
    }
    Digest::of(&identity)
}

fn mask(source: &[u8], l: Layout, [x, y]: Key, out: &mut Vec<u8>) {
    let side = l.cells * 4;
    let width = side * l.n;
    // A one-texel border reproduces the fixed image's bilinear footprint.
    for j in 0..l.pitch() {
        let row = (y * side + j).saturating_sub(1).min(width - 1) * width;
        let left = row + (x * side).saturating_sub(1);
        let right = row + ((x + 1) * side).min(width - 1);
        out.extend_from_slice(&source[left * 4..left * 4 + 4]);
        out.extend_from_slice(&source[(row + x * side) * 4..(row + (x + 1) * side) * 4]);
        out.extend_from_slice(&source[right * 4..right * 4 + 4]);
    }
}

impl Archive {
    pub fn cook(dir: &Path, detail: &TerrainDetail, baked: &Baked, l: Layout) -> Result<Self> {
        let id = revision(detail, baked);
        Self::publish(dir, id, l, None, |[x, y], payload, _| {
            for input in [&baked.habitat, &baked.extra] {
                mask(input, l, [x, y], payload);
            }
            let origin = [x * l.cells, (l.n - 1 - y) * l.cells];
            let chart = Chart::region(detail, origin, [l.cells; 2])?;
            if chart.desc.width as usize != l.cells + 1 || chart.desc.height as usize > l.height {
                return Err("invalid ground chart block".into());
            }
            payload.extend_from_slice(&chart.data);
            Ok(())
        })
    }

    pub(super) fn publish(
        dir: &Path,
        id: Digest,
        l: Layout,
        decoder: Option<super::compact::Decoder>,
        mut pack: impl FnMut(Key, &mut Vec<u8>, &mut [u8]) -> Result<()>,
    ) -> Result<Self> {
        let path = dir.join(format!("{id}.ground"));
        if !path.try_exists()? {
            fs::create_dir_all(dir)?;
            let tmp = path.with_extension(format!("{}.part", std::process::id()));
            let mut file = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
            let write = || -> Result<()> {
                let mut payload = Vec::with_capacity(l.max_bytes());
                let mut apron = vec![0; decoder.as_ref().map_or(0, |d| d.apron_len())];
                file.write_all(&id.to_bytes())?;
                for y in 0..l.n {
                    for x in 0..l.n {
                        payload.clear();
                        pack([x, y], &mut payload, &mut apron)?;
                        file.write_all(&(payload.len() as u32).to_le_bytes())?;
                        file.write_all(&Digest::of(&payload).to_bytes())?;
                        file.write_all(&payload)?;
                    }
                }
                if !apron.is_empty() {
                    file.write_all(&Digest::of(&apron).to_bytes())?;
                    file.write_all(&apron)?;
                }
                file.flush()?;
                drop(file);
                fs::rename(&tmp, &path)?;
                Ok(())
            };
            if let Err(err) = write() {
                let _ = fs::remove_file(tmp);
                return Err(err);
            }
        }
        Self::open(dir, id, l, decoder)
    }

    pub(super) fn open(
        dir: &Path,
        id: Digest,
        l: Layout,
        decoder: Option<super::compact::Decoder>,
    ) -> Result<Self> {
        let mut file = File::open(dir.join(format!("{id}.ground")))?;
        let mut hash = [0; 32];
        file.read_exact(&mut hash)?;
        if hash != id.to_bytes() {
            return Err("ground input revision mismatch".into());
        }
        let mut index = Vec::with_capacity(l.n * l.n);
        for _ in 0..l.n * l.n {
            let mut len = [0; 4];
            file.read_exact(&mut len)?;
            let len = u32::from_le_bytes(len) as usize;
            let row = (l.cells + 1) * 16;
            if decoder.as_ref().map_or_else(
                || {
                    len > l.max_bytes()
                        || len < 2 * l.mask_bytes() + row * (l.cells + 1)
                        || !(len - 2 * l.mask_bytes()).is_multiple_of(row)
                },
                |d| len != d.input.len(),
            ) {
                return Err("invalid ground input size".into());
            }
            file.read_exact(&mut hash)?;
            index.push(Record {
                start: file.stream_position()?,
                len,
                hash: Digest::from_sha256(hash),
            });
            file.seek(SeekFrom::Current(len as i64))?;
        }
        let mut apron = vec![0; decoder.as_ref().map_or(0, |d| d.apron_len())];
        if !apron.is_empty() {
            file.read_exact(&mut hash)?;
            file.read_exact(&mut apron)?;
            if Digest::of(&apron).to_bytes() != hash {
                return Err("corrupt ground contact field".into());
            }
        }
        if file.stream_position()? != file.metadata()?.len() {
            return Err("invalid ground input file length".into());
        }
        Ok(Self {
            file,
            n: l.n,
            index,
            apron,
            decoder,
        })
    }
    pub fn decode_bytes(&self) -> usize {
        self.decoder.as_ref().map_or(0, |d| d.input.len())
    }
    pub fn read(&mut self, tile: &mut Tile) -> io::Result<()> {
        let [x, y] = tile.key;
        let record = &self.index[x + y * self.n];
        self.file.seek(SeekFrom::Start(record.start))?;
        let pixels = match &mut self.decoder {
            Some(d) => &mut d.input[..],
            None => &mut tile.bytes[..record.len],
        };
        self.file.read_exact(pixels)?;
        if Digest::of(pixels) != record.hash {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(d) = &self.decoder {
            d.unpack(tile)?;
        } else {
            tile.len = record.len;
        }
        tile.sent = 0;
        Ok(())
    }
}

pub(super) struct Worker {
    tx: Option<SyncSender<Tile>>,
    rx: Receiver<Tile>,
    handle: Option<JoinHandle<()>>,
}
impl Worker {
    pub fn start(mut archive: Archive) -> io::Result<Self> {
        let (tx, requests) = mpsc::sync_channel::<Tile>(1);
        let (done, rx) = mpsc::sync_channel(1);
        let handle = thread::Builder::new()
            .name("ground inputs".into())
            .spawn(move || {
                while let Ok(mut job) = requests.recv() {
                    job.failed = archive.read(&mut job).is_err();
                    if done.send(job).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            rx,
            handle: Some(handle),
        })
    }
    pub fn send(&self, job: Tile) -> Result<()> {
        self.tx
            .as_ref()
            .unwrap()
            .try_send(job)
            .map_err(|_| "ground input worker unavailable".into())
    }
    pub fn poll(&self) -> Result<Option<Tile>> {
        match self.rx.try_recv() {
            Ok(job) => Ok(Some(job)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("ground input worker stopped".into()),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
