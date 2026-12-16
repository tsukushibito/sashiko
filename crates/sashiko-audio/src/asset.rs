//! Cooked audio metadata, validation and loading policy. No file access on the mix thread.
mod flac;
mod stream;

#[cfg(not(target_arch = "wasm32"))]
use crate::AudioClip;
use crate::RATE;
use serde::{Deserialize, Serialize};
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Cursor, Read, Seek, SeekFrom};
pub(crate) use stream::Cache;
pub use stream::StreamPump;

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
        self.validate_index().map(|_| ())
    }

    fn valid_format(&self) -> bool {
        (1..=2).contains(&self.channels) && matches!(self.bits, 16 | 24)
    }

    // Validate once per public entry point. Compute the file end and largest
    // packet during the same scan for native loading and stream preparation.
    fn validate_index(&self) -> io::Result<(u64, usize)> {
        if self.version != 1
            || self.rate != RATE
            || self.id.is_empty()
            || self.generation == 0
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|v| v.is_ascii_hexdigit())
            || self.file.strip_suffix(".flac") != Some(self.sha256.as_str())
            || !self.valid_format()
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
        let mut max_packet = 0;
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
            max_packet = max_packet.max(p.size);
            frames += u64::from(p.count);
        }
        if frames != self.frames {
            return Err(invalid());
        }
        Ok((end, max_packet))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(self, source: impl Read + Seek + Send + 'static) -> io::Result<AudioClip> {
        self.load_with(|_| Ok(source))
    }

    /// Open the indexed FLAC only after validating its digest filename and packet table.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_with<R: Read + Seek + Send + 'static>(
        self,
        open: impl FnOnce(&str) -> io::Result<R>,
    ) -> io::Result<AudioClip> {
        let (end, max_packet) = self.validate_index()?;
        let mut source = open(&self.file)?;
        if source.seek(SeekFrom::End(0))? != end {
            return Err(invalid());
        }
        if self.mode == Loading::Resident {
            return self.decode_validated(source);
        }
        if self.mode == Loading::Compressed {
            source.rewind()?;
            let mut bytes = Vec::new();
            source.read_to_end(&mut bytes)?;
            let n = bytes.capacity();
            let mut clip = self.spawn_validated(Cursor::new(bytes), max_packet)?;
            clip.extra += n;
            Ok(clip)
        } else {
            self.spawn_validated(source, max_packet)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Asset {
    pub fn load_async(
        self,
        source: impl std::io::Read + std::io::Seek + Send + 'static,
    ) -> std::io::Result<std::thread::JoinHandle<std::io::Result<AudioClip>>> {
        std::thread::Builder::new()
            .name("audio-load".into())
            .spawn(move || self.load(source))
    }
}
