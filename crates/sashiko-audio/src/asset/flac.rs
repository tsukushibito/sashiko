//! Decode one indexed packet into reusable storage, or materialize a full clip.
use super::{Asset, invalid};
use crate::{AudioClip, Frame, RATE};
use sha2::{Digest, Sha256};
use std::io::{self, Cursor, Read, Seek, SeekFrom};

impl Asset {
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
        // Retain only the decoded PCM for the lifetime of resident stems. Avoid
        // allocating the entire declared length before authenticating any packet.
        frames.shrink_to_fit();
        let mut clip = AudioClip::pcm(frames, RATE).map_err(io::Error::other)?;
        clip.region = self.region;
        Ok(clip)
    }
}
