//! Software virtual textures. A virtual page address never contains an
//! allocation slot. A storage reader (SVT) and runtime rasterizer (RVT) can
//! be chained and share the caller's generation, upload and retirement gate.
mod atlas;
mod layers;
pub use atlas::{AtlasLayout, AtlasMapping, AtlasPatch};
pub use layers::{LayerStack, RuntimeLayer};
mod pack;
pub use pack::{ImageTiles, TilePack};
mod policy;
mod table;
use crate::{Digest, ImageBlobFormat, invalid};
pub use policy::{Residency, TexturePolicy};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};
pub use table::{PageTable, PageTicket, PageUse, PageView, PinnedPages};

/// Mip zero is the finest level. A parent covers four children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub mip: u8,
    pub xy: [u32; 2],
}

impl PageKey {
    pub fn leaf(xy: [u32; 2]) -> Self {
        Self { mip: 0, xy }
    }
    pub fn parent(self) -> Option<Self> {
        Some(Self {
            mip: self.mip.checked_add(1)?,
            xy: self.xy.map(|x| x / 2),
        })
    }
    fn filename(self) -> String {
        format!("{}-{}-{}.page", self.mip, self.xy[0], self.xy[1])
    }
}

/// Physical planes are stacked vertically, each including its own gutter.
/// Coordinates are measured in finest-level page units. Virtual dimensions
/// may end part way through the last page. Stored blocks never straddle pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageLayout {
    tiles: [u32; 2],
    side: u16,
    gutter: u8,
    planes: u8,
    pixels: [u32; 2],
    format: PageFormat,
    repeat: [bool; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageFormat {
    Image(ImageBlobFormat),
    /// Linear irradiance and exact 24-bit sky mask, sampled with integer loads.
    Lightmap,
}

impl PageFormat {
    /// Texels per block edge and bytes per block.
    pub fn block(self) -> (usize, usize) {
        use ImageBlobFormat::*;
        match self {
            Self::Image(Rgba8 | Rgba8Srgb) => (1, 4),
            Self::Image(Bc1 | Bc1Srgb) => (4, 8),
            Self::Image(Bc5 | Bc3 | Bc3Srgb) => (4, 16),
            Self::Lightmap => (1, 16),
        }
    }
}

impl PageLayout {
    pub fn new(tiles: [u32; 2], side: u16, gutter: u8, planes: u8) -> io::Result<Self> {
        if tiles.contains(&0)
            || !side.is_power_of_two()
            || side > 2048
            || gutter == 0
            || u16::from(gutter) * 2 >= side
            || !(1..=4).contains(&planes)
            || tiles.into_iter().any(|n| n > 65536)
        {
            return Err(invalid("invalid virtual texture layout"));
        }
        let layout = Self {
            tiles,
            side,
            gutter,
            planes,
            pixels: tiles.map(|t| t * u32::from(side - 2 * u16::from(gutter))),
            format: PageFormat::Image(ImageBlobFormat::Rgba8),
            repeat: [false; 2],
        };
        // A full 65536-square pyramid fits u64, but not a 32-bit host.
        let count = (0..=layout.root().mip)
            .map(|m| {
                let [w, h] = layout.dims(m);
                w as u64 * h as u64
            })
            .sum::<u64>();
        usize::try_from(count).map_err(|_| invalid("VT address exceeds this host"))?;
        Ok(layout)
    }
    /// Default physical page, including the full block of padding per edge.
    pub fn image(pixels: [u32; 2], format: PageFormat, repeat: [bool; 2]) -> io::Result<Self> {
        Self::image_with_side(pixels, format, repeat, 128)
    }
    pub fn image_with_side(
        pixels: [u32; 2],
        format: PageFormat,
        repeat: [bool; 2],
        side: u16,
    ) -> io::Result<Self> {
        if !matches!(side, 128 | 256) || pixels.contains(&0) {
            return Err(invalid("invalid VT page side or pixel extent"));
        }
        let tiles = pixels.map(|n| n.div_ceil(u32::from(side - 8)));
        let mut layout = Self::new(tiles, side, 4, 1)?;
        // Wrapping a partial compressed block changes the phase of all the
        // following texels. Require aligned mips, or use the RGBA cook path.
        if format.block().0 == 4
            && (0..=layout.root().mip).any(|mip| {
                (0..2).any(|i| repeat[i] && !(pixels[i] >> mip).max(1).is_multiple_of(4))
            })
        {
            return Err(invalid(
                "wrapped BC virtual texture requires block-aligned mips",
            ));
        }
        layout.pixels = pixels;
        layout.format = format;
        layout.repeat = repeat;
        Ok(layout)
    }
    pub fn format(self) -> PageFormat {
        self.format
    }
    pub fn repeat(self) -> [bool; 2] {
        self.repeat
    }
    pub fn pixels(self) -> [u32; 2] {
        self.pixels
    }
    pub fn tiles(self) -> [u32; 2] {
        self.tiles
    }
    pub fn inner(self) -> u16 {
        self.side - 2 * u16::from(self.gutter)
    }
    pub fn plane_count(self) -> u8 {
        self.planes
    }
    pub fn page_count(self) -> usize {
        (0..=self.root().mip)
            .map(|m| self.dims(m).into_iter().product::<usize>())
            .sum()
    }
    pub fn at_uv(self, uv: [f32; 2], mip: u8) -> Option<PageKey> {
        if mip > self.root().mip || uv.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let xy = std::array::from_fn(|i| {
            let coord = if self.repeat[i] {
                uv[i].rem_euclid(1.)
            } else {
                uv[i].clamp(0., 1.)
            };
            // The GPU and table both follow the exact ancestry of this
            // finest page, even when a mip floors an odd pixel extent.
            let n = self.pixels[i];
            let leaf = ((coord * n as f32) as u32).min(n - 1) / u32::from(self.inner());
            leaf >> mip
        });
        Some(PageKey { xy, mip })
    }
    pub fn side(self) -> u16 {
        self.side
    }
    pub fn gutter(self) -> u8 {
        self.gutter
    }
    pub fn extent(self) -> [u32; 2] {
        [
            u32::from(self.side),
            u32::from(self.side) * u32::from(self.planes),
        ]
    }
    pub fn bytes(self) -> usize {
        let (edge, bytes) = self.format.block();
        (usize::from(self.side) / edge).pow(2) * bytes * usize::from(self.planes)
    }
    pub fn root(self) -> PageKey {
        let span = self.tiles[0].max(self.tiles[1]).next_power_of_two();
        PageKey {
            mip: span.ilog2() as u8,
            xy: [0, 0],
        }
    }
    pub fn page_dimensions(self, mip: u8) -> Option<[usize; 2]> {
        (mip <= self.root().mip).then(|| self.dims(mip))
    }
    fn dims(self, mip: u8) -> [usize; 2] {
        self.tiles.map(|n| (n as usize).div_ceil(1usize << mip))
    }
    pub fn pages(self) -> impl Iterator<Item = PageKey> {
        (0..=self.root().mip).flat_map(move |mip| {
            let [w, h] = self.dims(mip);
            (0..h).flat_map(move |z| {
                (0..w).map(move |x| PageKey {
                    mip,
                    xy: [x as u32, z as u32],
                })
            })
        })
    }
    pub fn index(self, key: PageKey) -> io::Result<usize> {
        if key.mip > self.root().mip {
            return Err(invalid("invalid VT mip"));
        }
        let [x, z] = key.xy.map(|v| v as usize);
        let [w, h] = self.dims(key.mip);
        if x >= w || z >= h {
            return Err(invalid("invalid VT page"));
        }
        let before: usize = (0..key.mip)
            .map(|mip| self.dims(mip).into_iter().product::<usize>())
            .sum();
        Ok(before + z * w + x)
    }
    /// Find the most detailed published ancestor. Loading entries are not
    /// visible. The caller keeps the root alive for the lifetime of a view.
    pub fn resolve<T>(
        self,
        mut page: PageKey,
        mut published: impl FnMut(PageKey) -> Option<T>,
    ) -> Option<(PageKey, T)> {
        self.index(page).ok()?;
        loop {
            if let Some(value) = published(page) {
                return Some((page, value));
            }
            if page.mip == self.root().mip {
                return None;
            }
            page = page.parent()?;
        }
    }
    /// Map virtual XY to local sampler UV in a single plane, before stacking.
    pub fn transform(self, page: PageKey) -> io::Result<[f32; 4]> {
        self.index(page)?;
        let g = f32::from(self.gutter) / f32::from(self.side);
        let s = 1. - 2. * g;
        let scale = s / (1u32 << page.mip) as f32;
        Ok([
            scale,
            scale,
            g - page.xy[0] as f32 * s,
            g - page.xy[1] as f32 * s,
        ])
    }
    fn regular_lattice(self) -> bool {
        self.pixels == self.tiles.map(|n| n * u32::from(self.inner()))
            && !self.repeat.contains(&true)
    }
    /// Rasterize into caller-owned storage. Adjacent gutters and corners
    /// evaluate the same global integer texel, including at negative edges.
    pub fn compose(
        self,
        page: PageKey,
        out: &mut [u8],
        mut edit: impl FnMut([f32; 2], &mut [u8]),
    ) -> io::Result<()> {
        self.index(page)?;
        if out.len() != self.bytes() || self.format.block() != (1, 4) {
            return Err(invalid("VT page byte count"));
        }
        let side = usize::from(self.side);
        let stride = side * side * 4;
        let planes = usize::from(self.planes);
        let inner = i32::from(self.side) - i32::from(self.gutter) * 2;
        let size = self.pixels.map(|v| (v >> page.mip).max(1) as f32);
        let step = (1u32 << page.mip) as f32 / inner as f32;
        let regular = self.regular_lattice();
        let origin = page.xy.map(|v| v as i32 * inner - i32::from(self.gutter));
        let mut pixel = [0; 16];
        for y in 0..side {
            for x in 0..side {
                let index = (x + y * side) * 4;
                let values = &mut pixel[..planes * 4];
                for (i, p) in values.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let j = index + i * stride;
                    p.copy_from_slice(&out[j..j + 4]);
                }
                let xy = std::array::from_fn(|i| {
                    let texel = origin[i] + [x, y][i] as i32;
                    if regular {
                        // Preserve the world lattice even in the last partial mip.
                        return ((texel as f32 + 0.5) * step).clamp(0., self.tiles[i] as f32);
                    }
                    let uv = (texel as f32 + 0.5) / size[i];
                    let coord = if self.repeat[i] {
                        uv.rem_euclid(1.)
                    } else {
                        uv.clamp(0., 1.)
                    };
                    coord * self.pixels[i] as f32 / inner as f32
                });
                edit(xy, values);
                for (i, p) in values.as_chunks::<4>().0.iter().enumerate() {
                    let j = index + i * stride;
                    out[j..j + 4].copy_from_slice(p);
                }
            }
        }
        Ok(())
    }
}

pub type Source = std::sync::Arc<dyn PageProducer + Send + Sync>;

/// Called by the owner's I/O workers. Producers never own native resources.
/// A revision has an immutable layout. A successful read must fill the
/// entire page, including gutters. The caller reuses the output buffer.
pub trait PageProducer {
    fn layout(&self) -> PageLayout;
    fn produce(&self, page: PageKey, output: &mut [u8]) -> io::Result<()>;
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Directory {
    version: u8,
    tiles: [u32; 2],
    side: u16,
    gutter: u8,
    planes: u8,
    hashes: Vec<Digest>,
}

/// The address of the generation directory is fixed at open. Fine pages
/// are verified on demand rather than being read for every frame.
#[derive(Debug)]
pub struct PageArchive {
    root: PathBuf,
    layout: PageLayout,
    hashes: Vec<Digest>,
}

impl PageArchive {
    #[cfg(feature = "world-encode")]
    pub fn cook(root: &Path, source: &impl PageProducer) -> io::Result<Digest> {
        let layout = source.layout();
        if layout != PageLayout::new(layout.tiles, layout.side, layout.gutter, layout.planes)? {
            return Err(invalid("world archive requires complete RGBA8 planes"));
        }
        std::fs::create_dir(root)?;
        let mut buf = vec![0; layout.bytes()];
        let mut hashes = Vec::new();
        for page in layout.pages() {
            buf.fill(0);
            source.produce(page, &mut buf)?;
            hashes.push(Digest::of(&buf));
            std::fs::write(root.join(page.filename()), &buf)?;
        }
        let dir = Directory {
            version: 1,
            tiles: layout.tiles,
            side: layout.side,
            gutter: layout.gutter,
            planes: layout.planes,
            hashes,
        };
        let bytes = serde_json::to_vec(&dir)?;
        std::fs::write(root.join("pages.json"), &bytes)?;
        Ok(Digest::of(&bytes))
    }
    pub fn open(root: &Path, expected: Digest) -> io::Result<Self> {
        let mut bytes = Vec::new();
        File::open(root.join("pages.json"))?
            .take(16 << 20)
            .read_to_end(&mut bytes)?;
        if Digest::of(&bytes) != expected {
            return Err(invalid("corrupt VT directory"));
        }
        let dir: Directory = serde_json::from_slice(&bytes)?;
        let layout = PageLayout::new(dir.tiles, dir.side, dir.gutter, dir.planes)?;
        if dir.version != 1 || dir.hashes.len() != layout.pages().count() {
            return Err(invalid("invalid VT directory"));
        }
        Ok(Self {
            root: root.to_owned(),
            layout,
            hashes: dir.hashes,
        })
    }
    /// Use during staging/publish, not in the frame path.
    pub fn verify(&self) -> io::Result<()> {
        let mut buf = vec![0; self.layout.bytes()];
        for key in self.layout.pages() {
            self.produce(key, &mut buf)?;
        }
        Ok(())
    }
}

impl PageProducer for PageArchive {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, page: PageKey, out: &mut [u8]) -> io::Result<()> {
        let index = self.layout.index(page)?;
        if out.len() != self.layout.bytes() {
            return Err(invalid("VT destination size"));
        }
        let mut file = File::open(self.root.join(page.filename()))?;
        file.read_exact(out)?;
        if file.read(&mut [0])? != 0 || Digest::of(out) != self.hashes[index] {
            return Err(invalid(format!("corrupt virtual page {page:?}")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_last_row_resolves_only_published_ancestors() {
        let layout = PageLayout::new([5, 3], 128, 2, 2).unwrap();
        let root = layout.root();
        assert_eq!(root.mip, 3);
        let leaf = PageKey::leaf([4, 2]);
        let parent = leaf.parent().unwrap();
        let lookup = |ready| {
            layout.resolve(leaf, |k| {
                if k == root {
                    Some(3)
                } else if k == parent && ready {
                    Some(1)
                } else {
                    None
                }
            })
        };
        assert_eq!(lookup(false), Some((root, 3)));
        assert_eq!(lookup(true), Some((parent, 1)));
        assert!(layout.resolve(PageKey::leaf([5, 2]), |_| Some(0)).is_none());
        assert_eq!(layout.bytes(), 131072);
    }
    #[test]
    fn runtime_composition_agrees_across_both_seams_and_all_four_corners() -> io::Result<()> {
        let layout = PageLayout::new([2, 2], 8, 1, 2)?;
        let mut seen = std::collections::BTreeMap::new();
        for key in layout.pages().filter(|k| k.mip == 0) {
            let mut buf = vec![1; layout.bytes()];
            let transform = layout.transform(key)?;
            let mut pos = 0;
            layout.compose(key, &mut buf, |xy, p| {
                p[4] = (xy[0] * 31. + xy[1] * 51.) as u8;
                let uv = xy[0] * transform[0] + transform[2];
                if xy[0] > 0. && xy[0] < 2. {
                    assert!((uv - ((pos % 8) as f32 + 0.5) / 8.).abs() < 1e-6);
                }
                pos += 1;
                if let Some(prev) = seen.insert(xy.map(f32::to_bits), p[4]) {
                    assert_eq!(prev, p[4]);
                }
            })?;
            assert!(buf[256..].iter().any(|&v| v > 1));
        }
        assert_eq!(seen.len(), 14 * 14);
        Ok(())
    }
}
