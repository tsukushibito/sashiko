//! The cooker publishes frame-aligned FLAC packets. No file access on the mix thread.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::{self, Cursor, Read, Seek, SeekFrom},
    sync::atomic::Ordering::{Acquire, Release, SeqCst},
};
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Loading {
    Resident,
    Compressed,
    Stream,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Packet {
    pub offset: u64,
    pub size: usize,
    pub count: u32,
    pub digest: [u8; 32],
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Asset {
    pub version: u32,
    pub id: String,
    pub generation: u64,
    pub file: String,
    pub sha256: String,
    pub frames: u64,
    pub channels: u32,
    pub bits: u32,
    pub rate: u32,
    pub region: Option<[u64; 2]>,
    pub mode: Loading,
    pub packets: Vec<Packet>,
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid audio asset or FLAC packet",
    )
}
impl Asset {
    pub fn validate(&self) -> io::Result<()> {
        if self.version != 1
            || self.rate != RATE
            || self.id.is_empty()
            || self.generation == 0
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|v| v.is_ascii_hexdigit())
            || self.file.strip_suffix(".flac") != Some(self.sha256.as_str())
            || !(1..=2).contains(&self.channels)
            || !matches!(self.bits, 16 | 24)
            || self.packets.is_empty()
            || self.frames == 0
            || self.frames >= (1 << 36)
            || usize::try_from(self.frames).is_err()
            || self.region.is_some_and(|[a, b]| a >= b || b > self.frames)
        {
            return Err(invalid());
        }
        let n = self.packets[0].count;
        let mut end = self.packets[0].offset;
        let mut frames = 0;
        for (i, p) in self.packets.iter().enumerate() {
            if p.offset != end
                || p.size == 0
                || p.size > 262144
                || p.count == 0
                || p.count > n
                || p.count > 16384
                || i + 1 < self.packets.len() && p.count != n
            {
                return Err(invalid());
            }
            end = end.checked_add(p.size as u64).ok_or_else(invalid)?;
            frames += u64::from(p.count);
        }
        if frames != self.frames {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn packet(
        &self,
        index: usize,
        bytes: &[u8],
        scratch: &mut Vec<i32>,
        target: &mut [Frame],
    ) -> io::Result<usize> {
        let p = self.packets.get(index).ok_or_else(invalid)?;
        if bytes.len() != p.size
            || Sha256::digest(bytes)[..] != p.digest
            || !matches!(self.bits, 16 | 24)
            || !(1..=2).contains(&self.channels)
        {
            return Err(invalid());
        }
        let mut reader = claxon::frame::FrameReader::new(Cursor::new(bytes));
        let block = reader
            .read_next_or_eof(std::mem::take(scratch))
            .map_err(|_| invalid())?
            .ok_or_else(invalid)?;
        let count = block.duration() as usize;
        if count != p.count as usize || count > target.len() || block.channels() != self.channels {
            return Err(invalid());
        }
        let scale = (1u32 << (self.bits - 1)) as f32;
        for (i, dst) in target[..count].iter_mut().enumerate() {
            *dst = [
                block.channel(0)[i] as f32 / scale,
                block.channel(self.channels - 1)[i] as f32 / scale,
            ];
            if dst.iter().any(|v| v.abs() > 1.) {
                return Err(invalid());
            }
        }
        *scratch = block.into_buffer();
        Ok(count)
    }
    pub fn decode(&self, mut src: impl Read + Seek) -> io::Result<AudioClip> {
        self.validate()?;
        let mut frames = Vec::new();
        let mut scratch = Vec::new();
        let mut bytes = Vec::new();
        for (i, p) in self.packets.iter().enumerate() {
            src.seek(SeekFrom::Start(p.offset))?;
            bytes.resize(p.size, 0);
            src.read_exact(&mut bytes)?;
            let n = frames.len();
            frames.resize(n + p.count as usize, [0.; 2]);
            self.packet(i, &bytes, &mut scratch, &mut frames[n..])?;
        }
        let mut clip = AudioClip::pcm(frames, RATE).map_err(io::Error::other)?;
        clip.region = self.region;
        Ok(clip)
    }
    /// Supply packets incrementally from a host worker (including a Web fetch worker).
    pub fn streaming(self) -> io::Result<(AudioClip, StreamPump)> {
        self.validate()?;
        let width = self.packets[0].count as usize;
        let loop_page = self.region.unwrap_or([0, self.frames])[0] as usize / width;
        let cache = Arc::new(Cache {
            failed: Default::default(),
            width,
            loop_page,
            want: AtomicU64::new(0),
            pages: (0..PAGES)
                .map(|_| Page {
                    number: AtomicU64::new(u64::MAX),
                    pcm: (0..width).map(|_| AtomicU64::new(0)).collect(),
                })
                .collect(),
        });
        let clip = AudioClip {
            samples: vec![],
            rate: RATE,
            region: self.region,
            length: self.frames,
            cache: Some(cache.clone()),
            extra: self.packets.capacity() * std::mem::size_of::<Packet>()
                + width * (8 * PAGES + 16)
                + self.packets.iter().map(|p| p.size).max().unwrap(),
        };
        Ok((
            clip,
            StreamPump {
                asset: self,
                cache,
                scratch: Vec::with_capacity(width * 2),
                frames: vec![[0.; 2]; width],
            },
        ))
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(self, mut source: impl Read + Seek + Send + 'static) -> io::Result<AudioClip> {
        self.validate()?;
        let end = self.packets.last().unwrap();
        if source.seek(SeekFrom::End(0))? != end.offset + end.size as u64 {
            return Err(invalid());
        }
        if self.mode == Loading::Resident {
            return self.decode(source);
        }
        if self.mode == Loading::Compressed {
            source.rewind()?;
            let mut bytes = Vec::new();
            source.read_to_end(&mut bytes)?;
            let n = bytes.capacity();
            let mut clip = self.spawn(Cursor::new(bytes))?;
            clip.extra += n;
            Ok(clip)
        } else {
            self.spawn(source)
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn spawn(self, mut source: impl Read + Seek + Send + 'static) -> io::Result<AudioClip> {
        let (clip, mut feed) = self.streaming()?;
        let mut bytes =
            Vec::with_capacity(feed.asset.packets.iter().map(|p| p.size).max().unwrap());
        let mut fill = move |f: &mut StreamPump| -> io::Result<bool> {
            let Some((idx, p)) = f.next_packet() else {
                return Ok(false);
            };
            source.seek(SeekFrom::Start(p.offset))?;
            bytes.resize(p.size, 0);
            source.read_exact(&mut bytes)?;
            f.supply(idx, &bytes)?;
            Ok(true)
        };
        while fill(&mut feed)? {}
        std::thread::Builder::new()
            .name("audio-read".into())
            .spawn(move || {
                while Arc::strong_count(&feed.cache) > 1 {
                    match fill(&mut feed) {
                        Ok(true) => {}
                        Ok(false) => std::thread::sleep(std::time::Duration::from_millis(2)),
                        Err(_) => {
                            feed.cache.failed.store(true, Release);
                            break;
                        }
                    }
                }
            })?;
        Ok(clip)
    }
}
// Two pinned loop pages plus a sliding cache. Publishing a packet cannot block readers.
// Sequence tags around atomic samples reject a page being reused during a read.
const PAGES: usize = 12;
struct Page {
    number: AtomicU64,
    pcm: Vec<AtomicU64>,
}
pub(crate) struct Cache {
    pub(crate) failed: std::sync::atomic::AtomicBool,
    width: usize,
    loop_page: usize,
    want: AtomicU64,
    pages: Vec<Page>,
}
impl Cache {
    fn page(&self, n: usize) -> &Page {
        let index = if n >= self.loop_page && n - self.loop_page < 2 {
            n - self.loop_page
        } else {
            2 + n % (PAGES - 2)
        };
        &self.pages[index]
    }
    pub(crate) fn read(&self, i: usize) -> Option<Frame> {
        let n = i / self.width;
        let p = self.page(n);
        if self.want.load(Relaxed) != n as u64 {
            self.want.store(n as u64, Release)
        }
        if p.number.load(SeqCst) != n as u64 {
            return None;
        }
        let v = p.pcm[i % self.width].load(SeqCst);
        (p.number.load(SeqCst) == n as u64)
            .then(|| [f32::from_bits(v as u32), f32::from_bits((v >> 32) as u32)])
    }
}
pub struct StreamPump {
    asset: Asset,
    cache: Arc<Cache>,
    scratch: Vec<i32>,
    frames: Vec<Frame>,
}
impl StreamPump {
    pub fn next_packet(&self) -> Option<(usize, &Packet)> {
        let start = self.cache.want.load(Acquire) as usize;
        (self.cache.loop_page..self.cache.loop_page + 2)
            .chain(start..start + 6)
            .filter_map(|i| self.asset.packets.get(i).map(|p| (i, p)))
            .find(|(i, _)| self.cache.page(*i).number.load(Acquire) != *i as u64)
    }
    pub fn supply(&mut self, i: usize, bytes: &[u8]) -> io::Result<()> {
        let n = self
            .asset
            .packet(i, bytes, &mut self.scratch, &mut self.frames)?;
        let p = self.cache.page(i);
        p.number.store(u64::MAX, SeqCst);
        for (x, s) in p.pcm.iter().zip(&self.frames[..n]) {
            x.store(
                u64::from(s[0].to_bits()) | (u64::from(s[1].to_bits()) << 32),
                SeqCst,
            )
        }
        p.number.store(i as u64, SeqCst);
        Ok(())
    }
}
