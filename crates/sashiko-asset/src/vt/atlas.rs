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
    pub(super) member: u16,
    pub(super) directory: u32,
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
        Self::fit(pages, slots, HEADER + pages.page_count())
    }

    /// Independent directories in the same physical texture. Root pages
    /// occupy the first N slots, which are never eviction candidates.
    #[cfg(any(test, all(feature = "renderer", not(target_arch = "wasm32"))))]
    pub(super) fn lightmaps(layouts: &[PageLayout], slots: u16) -> io::Result<Vec<Self>> {
        if layouts.is_empty()
            || layouts.len() > usize::from(slots)
            || layouts.len() > 4095
            || layouts
                .iter()
                .any(|l| l.format() != PageFormat::Lightmap || l.repeat() != [false; 2])
        {
            return Err(invalid("invalid lightmap group or root capacity"));
        }
        let count = layouts.iter().map(|l| l.page_count()).sum::<usize>();
        if usize::from(slots) > count {
            return Err(invalid("more slots than lightmap pages"));
        }
        let common = Self::fit(layouts[0], slots, count + HEADER * layouts.len())?;
        let mut directory = 0;
        Ok(layouts
            .iter()
            .enumerate()
            .map(|(member, &pages)| {
                let part = Self {
                    pages,
                    member: member as u16,
                    directory,
                    ..common
                };
                directory += (HEADER + pages.page_count()) as u32;
                part
            })
            .collect())
    }

    fn fit(pages: PageLayout, slots: u16, words: usize) -> io::Result<Self> {
        let n = usize::from(slots);
        let [w, h] = pages.extent().map(|n| n as usize);
        let edge = pages.format().block().0;
        let (columns, extent) = (1..=n.min(LIMIT / w))
            .filter_map(|cols| {
                let width = cols * w;
                let directory = words.div_ceil(width / edge) * edge;
                let height = n.div_ceil(cols) * h + directory;
                (height <= LIMIT).then_some((cols, [width, height]))
            })
            .min_by_key(|(_, [width, height])| (width * height, width.abs_diff(*height)))
            .ok_or_else(|| invalid("VT atlas exceeds 2D image limits"))?;
        Ok(Self {
            pages,
            slots,
            member: 0,
            directory: 0,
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
        let word = word + self.directory as usize;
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
        let mut bytes = vec![0; self.bytes()];
        self.initialize_member(source, &mut bytes)?;
        Ok(bytes)
    }
    pub(super) fn initialize_member(
        self,
        source: &dyn PageProducer,
        bytes: &mut [u8],
    ) -> io::Result<()> {
        let l = self.pages;
        if source.layout() != l || self.bytes() != bytes.len() {
            return Err(invalid("VT source changed layout"));
        }
        let mut root = vec![0; l.bytes()];
        source.produce(l.root(), &mut root)?;
        let (edge, stride) = l.format().block();
        let row = usize::from(l.side()) / edge * stride;
        let pitch = self.extent[0] / edge * stride;
        let offset = self.offset(self.origin(self.member).unwrap());
        for (dest, source) in bytes[offset..]
            .chunks_mut(pitch)
            .zip(root.chunks_exact(row))
        {
            dest[..row].copy_from_slice(source);
        }
        for (pos, value) in [
            (self.word_origin(0), l.pixels()[0] as u16),
            (self.word_origin(1), l.pixels()[1] as u16),
            (self.entry(l.root())?, self.member + 1),
        ] {
            let index = self.offset(pos);
            bytes[index..index + stride].copy_from_slice(&self.encode(value)[..stride]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn chart_directories_and_pinned_pixels_do_not_overlap() -> io::Result<()> {
        struct Chart(PageLayout, u8);
        impl PageProducer for Chart {
            fn layout(&self) -> PageLayout {
                self.0
            }
            fn produce(&self, key: PageKey, output: &mut [u8]) -> io::Result<()> {
                assert_eq!(key, self.0.root());
                output.fill(self.1);
                Ok(())
            }
        }
        let layouts = [[480, 240], [300, 300], [1024, 2048]]
            .map(|size| PageLayout::image(size, PageFormat::Lightmap, [false; 2]).unwrap());
        assert!(AtlasLayout::lightmaps(&layouts, 2).is_err());
        let parts = AtlasLayout::lightmaps(&layouts, 12)?;
        let mut data = vec![0; parts[0].bytes()];
        let mut occupied = BTreeSet::new();
        for (i, &part) in parts.iter().enumerate() {
            part.initialize_member(&Chart(layouts[i], i as u8 + 1), &mut data)?;
            for w in 0..HEADER + layouts[i].page_count() {
                assert!(occupied.insert(part.word_origin(w)));
            }
        }
        for (i, &part) in parts.iter().enumerate() {
            let base = part.offset(part.origin(i as u16).unwrap());
            for y in 0..128 {
                let start = base + y * part.extent[0] * 16;
                assert!(
                    data[start..start + 128 * 16]
                        .iter()
                        .all(|&v| v == i as u8 + 1)
                );
            }
            let at = part.offset(part.entry(layouts[i].root())?);
            assert_eq!(data[at..at + 16], part.encode(i as u16 + 1));
        }
        Ok(())
    }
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
