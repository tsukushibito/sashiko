//! Software virtual textures. A virtual page address never contains an
//! allocation slot. A storage reader (SVT) and runtime rasterizer (RVT) can
//! be chained and share the caller's generation, upload and retirement gate.
use crate::{Digest, invalid};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

/// Mip zero is the finest level. A parent covers four children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub mip: u8,
    pub xy: [u16; 2],
}

impl PageKey {
    pub fn leaf(xy: [u16; 2]) -> Self {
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

/// Physical images are RGBA8 planes stacked vertically, each including
/// its own gutter. Coordinates are measured in finest-level page units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageLayout {
    tiles: [u16; 2],
    side: u16,
    gutter: u8,
    planes: u8,
}

impl PageLayout {
    pub fn new(tiles: [u16; 2], side: u16, gutter: u8, planes: u8) -> io::Result<Self> {
        if tiles.contains(&0)
            || !side.is_power_of_two()
            || side > 2048
            || gutter == 0
            || u16::from(gutter) * 2 >= side
            || !(1..=4).contains(&planes)
            || u32::from(tiles[0]) * u32::from(tiles[1]) > 65536
        {
            return Err(invalid("invalid virtual texture layout"));
        }
        Ok(Self {
            tiles,
            side,
            gutter,
            planes,
        })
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
        usize::from(self.side).pow(2) * 4 * usize::from(self.planes)
    }
    pub fn root(self) -> PageKey {
        let span = u32::from(self.tiles[0].max(self.tiles[1])).next_power_of_two();
        PageKey {
            mip: span.ilog2() as u8,
            xy: [0, 0],
        }
    }
    fn dims(self, mip: u8) -> [usize; 2] {
        self.tiles.map(|n| usize::from(n).div_ceil(1usize << mip))
    }
    fn pages(self) -> impl Iterator<Item = PageKey> {
        (0..=self.root().mip).flat_map(move |mip| {
            let [w, h] = self.dims(mip);
            (0..h).flat_map(move |z| {
                (0..w).map(move |x| PageKey {
                    mip,
                    xy: [x as u16, z as u16],
                })
            })
        })
    }
    fn index(self, key: PageKey) -> io::Result<usize> {
        if key.mip > self.root().mip {
            return Err(invalid("invalid VT mip"));
        }
        let [x, z] = key.xy.map(usize::from);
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
            g - f32::from(page.xy[0]) * s,
            g - f32::from(page.xy[1]) * s,
        ])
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
        if out.len() != self.bytes() {
            return Err(invalid("VT page byte count"));
        }
        let side = usize::from(self.side);
        let stride = side * side * 4;
        let planes = usize::from(self.planes);
        let inner = i32::from(self.side) - i32::from(self.gutter) * 2;
        let step = (1u32 << page.mip) as f32 / inner as f32;
        let origin = page
            .xy
            .map(|v| i32::from(v) * inner - i32::from(self.gutter));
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
                    ((texel as f32 + 0.5) * step).clamp(0., f32::from(self.tiles[i]))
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

/// Called by the owner's I/O workers. Producers never own native resources.
pub trait PageProducer {
    fn layout(&self) -> PageLayout;
    fn produce(&self, page: PageKey, output: &mut [u8]) -> io::Result<()>;
}

/// Read a baked tile and rasterize the runtime layer directly into it.
/// The input and the overlay must belong to the same immutable generation.
/// The owner's cache holds the result until invalidated or evicted.
pub struct RuntimePages<'a, S, F> {
    pub source: &'a S,
    pub overlay: F,
}

impl<S: PageProducer, F: Fn([f32; 2], &mut [u8])> PageProducer for RuntimePages<'_, S, F> {
    fn layout(&self) -> PageLayout {
        self.source.layout()
    }
    fn produce(&self, page: PageKey, output: &mut [u8]) -> io::Result<()> {
        self.source.produce(page, output)?;
        self.layout().compose(page, output, &self.overlay)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Directory {
    version: u8,
    tiles: [u16; 2],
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
    #[cfg(feature = "world-cook")]
    pub fn cook(root: &Path, source: &impl PageProducer) -> io::Result<Digest> {
        let layout = source.layout();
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
