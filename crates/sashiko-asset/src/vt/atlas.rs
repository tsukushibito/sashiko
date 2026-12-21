//! Physical layout shared by the uploader and the PBR shader. Keeping the
//! directory in the final rows of the sampled image leaves the material ABI
//! and descriptor count unchanged, even for the 16-texture lighting variants.
use super::{PageFormat, PageKey, PageLayout, PageProducer};
use crate::{ImageBlobFormat, invalid};
use std::io;

mod mapping;
pub use mapping::{AtlasMapping, AtlasPatch};

const HEADER: usize = 4;
const NODE: usize = 256;
const BITS: u32 = 4;

// Inline the top 1..16 rows and columns of every mip. Additional levels
// consume one node per distinct group of 16x16 child addresses, never more
// than one path per physical page. Nodes are addressed in absolute blocks.
fn shape(pages: PageLayout, mip: u8) -> (u32, [usize; 2]) {
    let depth = u32::from((pages.root().mip - mip).saturating_sub(1)) / BITS;
    let extent = pages.dims(mip).map(|n| n.div_ceil(1 << (BITS * depth)));
    (depth, extent)
}
fn directory_size(pages: PageLayout) -> usize {
    let root = pages.root().mip;
    HEADER
        + usize::from(root)
        + 1
        + (0..=root)
            .map(|mip| shape(pages, mip).1.into_iter().product::<usize>())
            .sum::<usize>()
}
fn level_start(pages: PageLayout, mip: u8) -> usize {
    HEADER
        + usize::from(pages.root().mip)
        + 1
        + (0..mip)
            .map(|m| shape(pages, m).1.into_iter().product::<usize>())
            .sum::<usize>()
}
const LIMIT: usize = 16384;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AtlasLayout {
    pages: PageLayout,
    slots: u16,
    member: u16,
    directory: u32,
    columns: usize,
    first_node: usize,
    nodes: usize,
    words: usize,
    max_depth: usize,
    extent: [usize; 2],
}

impl AtlasLayout {
    /// Minimize wasted slots first and physical aspect ratio second. A texel
    /// or one entire BC block holds one independently replaceable table word.
    pub fn new(pages: PageLayout, slots: u16) -> io::Result<Self> {
        Self::fit(&[pages], slots)
    }
    /// Independent directories in the same physical texture. Root pages
    /// occupy the first N slots, which are never eviction candidates.
    pub fn lightmaps(layouts: &[PageLayout], slots: u16) -> io::Result<Vec<Self>> {
        if layouts
            .iter()
            .any(|l| l.format() != PageFormat::Lightmap || l.repeat() != [false; 2])
        {
            return Err(invalid("invalid lightmap group"));
        }
        let common = Self::fit(layouts, slots)?;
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
                directory += directory_size(pages) as u32;
                part
            })
            .collect())
    }
    fn fit(layouts: &[PageLayout], slots: u16) -> io::Result<Self> {
        let n = usize::from(slots);
        let Some(&pages) = layouts.first() else {
            return Err(invalid("empty VT pool"));
        };
        if layouts.len() > n
            || !matches!(pages.side(), 128 | 256)
            || pages.gutter() != 4
            || layouts.iter().any(|l| {
                l.extent() != pages.extent() || l.format() != pages.format() || l.gutter() != 4
            })
            || slots as u64 > layouts.iter().map(|l| l.page_count() as u64).sum::<u64>()
        {
            return Err(invalid("invalid VT atlas capacity or page shape"));
        }
        let mut inline = 0usize;
        let mut max_depth = 0;
        let mut possible = 0u64;
        for &l in layouts {
            inline += directory_size(l);
            let depth = shape(l, 0).0;
            max_depth = max_depth.max(depth as usize);
            for mip in 0..=l.root().mip {
                for d in 1..=shape(l, mip).0 {
                    let [x, y] = l.dims(mip).map(|n| n.div_ceil(1 << (d * BITS)) as u64);
                    possible += x * y;
                }
            }
        }
        let nodes = possible.min(((n - layouts.len()) * max_depth) as u64) as usize;
        let first_node = inline.div_ceil(NODE);
        if nodes != 0 && first_node + nodes > 65536 || inline >= 1 << 28 {
            return Err(invalid("VT directory does not fit this pool"));
        }
        let words = if nodes == 0 {
            inline
        } else {
            (first_node + nodes) * NODE
        };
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
        // Initialization owns the complete physical image. Even a legal GPU
        // extent can exceed the maximum contiguous vector on a 32-bit host.
        let blocks = (extent[0] / edge) * (extent[1] / edge);
        if blocks > isize::MAX as usize / pages.format().block().1 {
            return Err(invalid("VT atlas exceeds host allocation limit"));
        }
        Ok(Self {
            pages,
            slots,
            member: 0,
            directory: 0,
            columns,
            first_node,
            nodes,
            words,
            max_depth,
            extent,
        })
    }
    pub fn member(self) -> u16 {
        self.member
    }
    pub fn directory(self) -> u32 {
        self.directory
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
    /// Physical bytes reserved for directory rows, including row padding.
    pub fn directory_bytes(self) -> usize {
        let (edge, stride) = self.pages.format().block();
        let row = self.extent[0] / edge;
        self.words.div_ceil(row) * row * stride
    }
    pub fn max_patches(self) -> usize {
        self.max_depth + 1
    }
    fn head(self, page: PageKey) -> io::Result<(usize, u32)> {
        self.pages.index(page)?;
        let (depth, [width, _]) = shape(self.pages, page.mip);
        let [x, y] = page.xy.map(|n| (n >> (depth * BITS)) as usize);
        Ok((
            self.directory as usize + level_start(self.pages, page.mip) + y * width + x,
            depth,
        ))
    }
    /// Fixed location for a directly indexed page (including every root).
    /// Deeper leaves acquire a physical address only when published.
    pub fn entry(self, page: PageKey) -> io::Result<[u32; 2]> {
        let (word, depth) = self.head(page)?;
        if depth != 0 {
            return Err(invalid("page uses dynamic VT directory nodes"));
        }
        Ok(self.absolute_origin(word))
    }
    fn word_origin(self, word: usize) -> [u32; 2] {
        self.absolute_origin(word + self.directory as usize)
    }
    fn absolute_origin(self, word: usize) -> [u32; 2] {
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
    pub fn initialize_member(self, source: &dyn PageProducer, bytes: &mut [u8]) -> io::Result<()> {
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
        let mut write = |pos, value| {
            let i = self.offset(pos);
            bytes[i..i + stride].copy_from_slice(&self.encode(value)[..stride]);
        };
        let [w, h] = l.pixels();
        let flags = u16::from(l.root().mip)
            | (u16::from(l.side() == 256) << 5)
            | (u16::from(l.plane_count() - 1) << 6);
        for (i, word) in [
            w as u16,
            h as u16,
            ((w >> 16) | ((h >> 16) << 8)) as u16,
            flags,
        ]
        .into_iter()
        .enumerate()
        {
            write(self.word_origin(i), word);
        }
        for mip in 0..=l.root().mip {
            let (depth, _) = shape(l, mip);
            let head = level_start(l, mip) as u16 | ((depth as u16) << 14);
            write(self.word_origin(HEADER + usize::from(mip)), head);
        }
        write(self.entry(l.root())?, self.member + 1);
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
            for w in 0..directory_size(layouts[i]) {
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
            for j in 0..atlas.words {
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
