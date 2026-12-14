//! Physical layout shared by the uploader and the PBR shader. Keeping the
//! directory in the final rows of the sampled image leaves the material ABI
//! and descriptor count unchanged, even for the 16-texture lighting variants.
use super::{PageFormat, PageKey, PageLayout, PageProducer};
use crate::{ImageBlobFormat, invalid};
use std::io;

const HEADER: usize = 2;
const LIMIT: usize = 16384;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AtlasLayout {
    pub(crate) pages: PageLayout,
    pub(crate) slots: u16,
    columns: usize,
    extent: [usize; 2],
}

impl AtlasLayout {
    /// Minimize wasted slots first and physical aspect ratio second. A texel
    /// or one entire BC block holds one independently replaceable table word.
    pub fn new(pages: PageLayout, slots: u16) -> io::Result<Self> {
        let n = usize::from(slots);
        if n == 0 || n > pages.page_count() || pages.pixels().iter().any(|&p| p > 65535) {
            return Err(invalid("invalid VT atlas capacity"));
        }
        let [w, h] = pages.extent().map(|n| n as usize);
        let edge = pages.format().block().0;
        let (columns, extent) = (1..=n.min(LIMIT / w))
            .filter_map(|cols| {
                let width = cols * w;
                let directory = (HEADER + pages.page_count()).div_ceil(width / edge) * edge;
                let height = n.div_ceil(cols) * h + directory;
                (height <= LIMIT).then_some((cols, [width, height]))
            })
            .min_by_key(|(_, [width, height])| (width * height, width.abs_diff(*height)))
            .ok_or_else(|| invalid("VT atlas exceeds 2D image limits"))?;
        Ok(Self {
            pages,
            slots,
            columns,
            extent,
        })
    }
    pub fn slots(self) -> u16 {
        self.slots
    }
    pub fn pages(self) -> PageLayout {
        self.pages
    }
    pub fn extent(self) -> [u32; 2] {
        self.extent.map(|v| v as u32)
    }
    pub fn bytes(self) -> usize {
        let (edge, stride) = self.pages.format().block();
        self.extent[0] / edge * (self.extent[1] / edge) * stride
    }
    pub fn origin(self, slot: u16) -> Option<[u32; 2]> {
        let slot = usize::from(slot);
        if slot >= usize::from(self.slots) {
            return None;
        }
        let [w, h] = self.pages.extent();
        Some([
            (slot % self.columns) as u32 * w,
            (slot / self.columns) as u32 * h,
        ])
    }
    pub fn entry(self, page: PageKey) -> io::Result<[u32; 2]> {
        Ok(self.word_origin(HEADER + self.pages.index(page)?))
    }
    fn word_origin(self, word: usize) -> [u32; 2] {
        let edge = self.pages.format().block().0;
        let [w, h] = self.extent;
        [
            (word * edge % w) as u32,
            (h - (word * edge / w + 1) * edge) as u32,
        ]
    }
    fn offset(self, [x, y]: [u32; 2]) -> usize {
        let (edge, stride) = self.pages.format().block();
        (y as usize / edge * (self.extent[0] / edge) + x as usize / edge) * stride
    }
    /// Index 0 means missing. Constant BC color endpoints are stored
    /// verbatim, so table edits never re-encode neighboring mappings.
    pub fn encode(self, value: u16) -> [u8; 16] {
        use ImageBlobFormat::*;
        let mut block = [0; 16];
        let bytes = value.to_le_bytes();
        match self.pages.format() {
            PageFormat::Image(Rgba8 | Rgba8Srgb | Bc1 | Bc1Srgb) => {
                block[..2].copy_from_slice(&bytes)
            }
            PageFormat::Image(Bc3 | Bc3Srgb) => block[8..10].copy_from_slice(&bytes),
            PageFormat::Image(Bc5) => {
                block[0] = bytes[0];
                block[8] = bytes[1];
            }
            PageFormat::Lightmap => block[..4].copy_from_slice(&f32::from(value).to_le_bytes()),
        }
        block
    }
    pub fn initialize(self, source: &dyn PageProducer) -> io::Result<Vec<u8>> {
        let l = self.pages;
        if source.layout() != l {
            return Err(invalid("VT source changed layout"));
        }
        let mut bytes = vec![0; self.bytes()];
        let mut root = vec![0; l.bytes()];
        source.produce(l.root(), &mut root)?;
        let (edge, stride) = l.format().block();
        let row = usize::from(l.side()) / edge * stride;
        let pitch = self.extent[0] / edge * stride;
        for (dest, source) in bytes.chunks_exact_mut(pitch).zip(root.chunks_exact(row)) {
            dest[..row].copy_from_slice(source);
        }
        for (pos, value) in [
            (self.word_origin(0), l.pixels()[0] as u16),
            (self.word_origin(1), l.pixels()[1] as u16),
            (self.entry(l.root())?, 1),
        ] {
            let index = self.offset(pos);
            bytes[index..index + stride].copy_from_slice(&self.encode(value)[..stride]);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn all_directory_blocks_are_disjoint_from_physical_slots() -> io::Result<()> {
        for format in [
            ImageBlobFormat::Bc1Srgb,
            ImageBlobFormat::Bc5,
            ImageBlobFormat::Rgba8,
        ] {
            let pages = PageLayout::image([30001, 7742], PageFormat::Image(format), [false; 2])?;
            let atlas = AtlasLayout::new(pages, 19)?;
            let mut unique = BTreeSet::new();
            for j in 0..pages.page_count() + HEADER {
                let [x, y] = atlas.word_origin(j);
                let edge = pages.format().block().0 as u32;
                assert!(x + edge <= atlas.extent()[0] && y + edge <= atlas.extent()[1]);
                assert!(unique.insert([x, y]));
                assert!(y >= atlas.origin(18).unwrap()[1] + 128);
            }
        }
        Ok(())
    }
}
