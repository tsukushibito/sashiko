//! Seekable page store. The manifest digest authenticates the file layout
//! and each tile, so the first visible tile needs only two bounded reads.
use super::{PageFormat, PageKey, PageLayout, PageProducer};
use crate::{Digest, ImageBlob, invalid};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::Mutex,
};

/// Retile an existing role-aware mip chain without decoding any BC block.
pub struct ImageTiles<'a> {
    layout: PageLayout,
    levels: Vec<&'a [u8]>,
}

impl<'a> ImageTiles<'a> {
    pub fn new(image: &'a ImageBlob, repeat: [bool; 2]) -> io::Result<Self> {
        let pixels = [image.width, image.height];
        let layout = PageLayout::image(pixels, PageFormat::Image(image.format), repeat)?;
        if image.mip_levels <= u32::from(layout.root().mip)
            || image.mip_levels > image.width.max(image.height).ilog2() + 1
        {
            return Err(invalid("VT input lacks a valid mip chain"));
        }
        let mut bytes = image.pixels.as_slice();
        let mut levels = Vec::with_capacity(image.mip_levels as usize);
        for mip in 0..image.mip_levels {
            let [w, h] = pixels.map(|n| (n >> mip).max(1));
            let size = image
                .format
                .level_bytes(w, h)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| invalid("VT mip size overflow"))?;
            let (mip, tail) = bytes
                .split_at_checked(size)
                .ok_or_else(|| invalid("short VT mip"))?;
            levels.push(mip);
            bytes = tail;
        }
        if !bytes.is_empty() {
            return Err(invalid("excess VT mip data"));
        }
        Ok(Self { layout, levels })
    }
}

impl PageProducer for ImageTiles<'_> {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, page: PageKey, out: &mut [u8]) -> io::Result<()> {
        let l = self.layout;
        l.index(page)?;
        if out.len() != l.bytes() {
            return Err(invalid("wrong VT block payload size"));
        }
        let level = self.levels[usize::from(page.mip)];
        let (edge, stride) = l.format().block();
        let blocks = l
            .pixels()
            .map(|n| ((n >> page.mip).max(1) as usize).div_ceil(edge));
        let first = page.xy.map(|p| {
            (usize::from(p) * usize::from(l.inner()) / edge) as i32
                - (usize::from(l.gutter()) / edge) as i32
        });
        let span = usize::from(l.side()) / edge;
        let address = |i: usize, offset: usize| {
            let n = blocks[i] as i32;
            let v = first[i] + offset as i32;
            (if l.repeat[i] {
                v.rem_euclid(n)
            } else {
                v.clamp(0, n - 1)
            }) as usize
        };
        for (row, line) in out.chunks_exact_mut(span * stride).enumerate() {
            let start = address(1, row) * blocks[0] * stride;
            let mut x = 0;
            while x < span {
                let src = address(0, x);
                let count = if !l.repeat[0] && first[0] + (x as i32) < 0 {
                    1
                } else {
                    (span - x).min(blocks[0] - src)
                };
                let offset = start + src * stride;
                line[x * stride..(x + count) * stride]
                    .copy_from_slice(&level[offset..offset + count * stride]);
                x += count;
            }
        }
        Ok(())
    }
}

const FOOTER: &[u8; 8] = b"SVTPACK1";
const MAX_DIRECTORY: usize = 16 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    pixels: [u32; 2],
    format: PageFormat,
    repeat: [bool; 2],
    hashes: Vec<Digest>,
}

/// One open descriptor per revision. The file cursor is serialized only
/// for seek/read, never for hashing, decompression or runtime overlays.
pub struct TilePack {
    file: Mutex<File>,
    layout: PageLayout,
    hashes: Vec<Digest>,
}

impl TilePack {
    /// Write into a new staging file. Publish the file and returned digest together.
    pub fn cook(file: &Path, source: &impl PageProducer) -> io::Result<Digest> {
        let layout = source.layout();
        let mut index = Index {
            pixels: layout.pixels(),
            format: layout.format(),
            repeat: layout.repeat(),
            hashes: Vec::with_capacity(layout.page_count()),
        };
        if layout != PageLayout::image(index.pixels, index.format, index.repeat)? {
            return Err(invalid("expected a single VT image plane"));
        }
        let mut writer = io::BufWriter::new(File::create_new(file)?);
        let mut page = vec![0; layout.bytes()];
        for key in layout.pages() {
            page.fill(0);
            source.produce(key, &mut page)?;
            index.hashes.push(Digest::of(&page));
            writer.write_all(&page)?;
        }
        let bytes = serde_json::to_vec(&index)?;
        if bytes.len() > MAX_DIRECTORY {
            return Err(invalid("VT directory overflow"));
        }
        writer.write_all(&bytes)?;
        writer.write_all(&(bytes.len() as u32).to_le_bytes())?;
        writer.write_all(FOOTER)?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        Ok(Digest::of(&bytes))
    }
    pub fn open(path: &Path, expected: Digest) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let end = file.seek(SeekFrom::End(-12))?;
        let mut footer = [0; 12];
        file.read_exact(&mut footer)?;
        let len = u32::from_le_bytes(footer[..4].try_into().unwrap()) as usize;
        if &footer[4..] != FOOTER || len > MAX_DIRECTORY || len as u64 > end {
            return Err(invalid("invalid VT footer"));
        }
        let payload = end - len as u64;
        file.seek(SeekFrom::Start(payload))?;
        let mut bytes = vec![0; len];
        file.read_exact(&mut bytes)?;
        if Digest::of(&bytes) != expected {
            return Err(invalid("corrupt VT manifest"));
        }
        let index: Index = serde_json::from_slice(&bytes)?;
        let layout = PageLayout::image(index.pixels, index.format, index.repeat)?;
        if index.hashes.len() != layout.page_count()
            || payload != layout.bytes() as u64 * index.hashes.len() as u64
        {
            return Err(invalid("invalid VT pack length"));
        }
        Ok(Self {
            file: Mutex::new(file),
            layout,
            hashes: index.hashes,
        })
    }
}

impl PageProducer for TilePack {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, page: PageKey, out: &mut [u8]) -> io::Result<()> {
        let i = self.layout.index(page)?;
        if out.len() != self.layout.bytes() {
            return Err(invalid("wrong VT output size"));
        }
        {
            let mut reader = self.file.lock().unwrap_or_else(|e| e.into_inner());
            reader.seek(SeekFrom::Start(i as u64 * out.len() as u64))?;
            reader.read_exact(out)?;
        }
        if Digest::of(out) != self.hashes[i] {
            return Err(invalid("VT page digest mismatch"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImageBlobFormat;
    fn image(format: ImageBlobFormat) -> ImageBlob {
        let mut pixels = Vec::new();
        let (edge, bytes) = PageFormat::Image(format).block();
        for mip in 0..3 {
            for y in 0..(256usize >> mip).div_ceil(edge) {
                for x in 0..(256usize >> mip).div_ceil(edge) {
                    pixels.extend([x as u8, y as u8, mip, 255].repeat(bytes / 4));
                }
            }
        }
        ImageBlob {
            format,
            width: 256,
            height: 256,
            mip_levels: 3,
            pixels,
        }
    }
    #[test]
    fn retile_preserves_native_blocks_across_corners_and_wraps() -> io::Result<()> {
        use ImageBlobFormat::*;
        for f in [Rgba8, Rgba8Srgb, Bc1, Bc1Srgb, Bc3, Bc3Srgb, Bc5] {
            let input = image(f);
            let src = ImageTiles::new(&input, [true, false])?;
            let l = src.layout();
            let (edge, len) = l.format().block();
            let mut out = vec![0; l.bytes()];
            for p in l.pages() {
                src.produce(p, &mut out)?;
                let n = ((256 >> p.mip) / edge) as i32;
                for (i, b) in out.chunks_exact(len).enumerate() {
                    let xy = [i % (128 / edge), i / (128 / edge)];
                    let coord = |j: usize| {
                        ((usize::from(p.xy[j]) * 120 / edge + xy[j]) as i32) - (4 / edge) as i32
                    };
                    assert_eq!(
                        b[..4],
                        [
                            coord(0).rem_euclid(n) as u8,
                            coord(1).clamp(0, n - 1) as u8,
                            p.mip,
                            255
                        ]
                    );
                }
            }
        }
        Ok(())
    }
    #[test]
    fn corrupt_detail_is_isolated_and_the_root_remains_readable() -> io::Result<()> {
        let path = std::env::temp_dir().join(format!(
            "sashiko-tile-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let image = image(ImageBlobFormat::Bc5);
        let src = ImageTiles::new(&image, [false; 2])?;
        let digest = TilePack::cook(&path, &src)?;
        File::options().write(true).open(&path)?.write_all(&[33])?;
        assert!(TilePack::open(&path, Digest::of(b"wrong")).is_err());
        let pack = TilePack::open(&path, digest)?;
        let mut out = vec![0; pack.layout().bytes()];
        pack.produce(pack.layout().root(), &mut out)?;
        assert!(pack.produce(PageKey::leaf([0, 0]), &mut out).is_err());
        drop(pack);
        std::fs::remove_file(path)
    }
}
