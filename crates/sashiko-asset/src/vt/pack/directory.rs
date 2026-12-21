//! A disk-backed tree of 4 KiB checksum blocks. Offsets follow solely from
//! validated dimensions, never from the file. One block per level is enough
//! to build a pack or verify a random tile, even for billion-page sources.
use super::*;
const FANOUT: usize = 128;
const BLOCK: usize = 32 * FANOUT;

#[derive(Clone, Copy)]
struct Level {
    start: u64,
    blocks: u64,
}
impl Level {
    fn offset(self, i: u64) -> u64 {
        self.start + i * BLOCK as u64
    }
}

pub(super) struct Directory {
    levels: Vec<Level>,
    pub(super) end: u64,
}
impl Directory {
    pub(super) fn new(layout: PageLayout) -> io::Result<Self> {
        let mut count = layout.page_count() as u64;
        let overflow = || invalid("VT directory extent overflow");
        let mut end = count
            .checked_mul(layout.bytes() as u64)
            .ok_or_else(overflow)?;
        let mut levels = Vec::new();
        loop {
            let blocks = count.div_ceil(FANOUT as u64);
            levels.push(Level { start: end, blocks });
            end = end
                .checked_add(blocks.checked_mul(BLOCK as u64).ok_or_else(overflow)?)
                .ok_or_else(overflow)?;
            if blocks == 1 {
                break;
            }
            count = blocks;
        }
        Ok(Self { levels, end })
    }

    pub(super) fn write(&self, file: &mut File, source: &impl PageProducer) -> io::Result<Digest> {
        let layout = source.layout();
        let mut data = vec![0; layout.bytes()];
        let mut keys = layout.pages();
        let mut input = [0u8; BLOCK];
        let mut block = [0u8; BLOCK];
        for (depth, &level) in self.levels.iter().enumerate() {
            let count = if depth == 0 {
                layout.page_count() as u64
            } else {
                self.levels[depth - 1].blocks
            };
            for i in 0..level.blocks {
                let first = i * FANOUT as u64;
                let start = if depth == 0 {
                    first * layout.bytes() as u64
                } else {
                    self.levels[depth - 1].offset(first)
                };
                file.seek(SeekFrom::Start(start))?;
                block.fill(0);
                for digest in block
                    .as_chunks_mut::<32>()
                    .0
                    .iter_mut()
                    .take((count - first).min(FANOUT as u64) as usize)
                {
                    *digest = if depth == 0 {
                        data.fill(0);
                        source.produce(
                            keys.next().ok_or_else(|| invalid("incomplete VT layout"))?,
                            &mut data,
                        )?;
                        file.write_all(&data)?;
                        Digest::of(&data)
                    } else {
                        file.read_exact(&mut input)?;
                        Digest::of(&input)
                    }
                    .to_bytes();
                }
                file.seek(SeekFrom::Start(level.offset(i)))?;
                file.write_all(&block)?;
            }
        }
        Ok(Digest::of(&block))
    }

    pub(super) fn page_digest(
        &self,
        reader: &mut File,
        i: u64,
        mut expected: Digest,
    ) -> io::Result<Digest> {
        let mut block = [0u8; BLOCK];
        for (depth, level) in self.levels.iter().enumerate().rev() {
            let entry = i >> (FANOUT.ilog2() * depth as u32);
            reader.seek(SeekFrom::Start(level.offset(entry / FANOUT as u64)))?;
            reader.read_exact(&mut block)?;
            if Digest::of(&block) != expected {
                return Err(invalid("VT directory digest mismatch"));
            }
            expected = Digest::from_sha256(block.as_chunks::<32>().0[entry as usize % FANOUT]);
        }
        Ok(expected)
    }
}
