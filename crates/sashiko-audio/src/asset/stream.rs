//! Bounded prefetch for native sources and browser workers.
use super::{Asset, Packet, invalid};
use crate::{AudioClip, Frame, RATE};
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Seek, SeekFrom};
use std::{
    io,
    sync::{
        Arc,
        atomic::{
            AtomicU64,
            Ordering::{Acquire, Relaxed, Release, SeqCst},
        },
    },
};

impl Asset {
    /// Supply packets incrementally from a host worker (including a Web fetch worker).
    pub fn streaming(self) -> io::Result<(AudioClip, StreamPump)> {
        let (_, max_packet) = self.validate_index()?;
        Ok(self.streaming_validated(max_packet))
    }

    fn streaming_validated(self, max_packet: usize) -> (AudioClip, StreamPump) {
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
                + max_packet,
        };
        (
            clip,
            StreamPump {
                asset: self,
                cache,
                scratch: Vec::with_capacity(width * 2),
                frames: vec![[0.; 2]; width],
            },
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn spawn_validated(
        self,
        mut source: impl Read + Seek + Send + 'static,
        max_packet: usize,
    ) -> io::Result<AudioClip> {
        let (clip, mut feed) = self.streaming_validated(max_packet);
        let mut bytes = Vec::with_capacity(max_packet);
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
        let packet = self.asset.packets.get(i).ok_or_else(invalid)?;
        let n = self
            .asset
            .decode_packet(packet, bytes, &mut self.scratch, &mut self.frames)?;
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
