//! Derive runtime maps from pinned photographs or generated artwork at cook time.
//! The four foliage quadrants are filtered in isolation, with a transparent gutter.
mod atlas;
mod leaf;
use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufWriter, Cursor, Write},
    path::Path,
};

/// Single cutoff for exported materials, preview, software sheets and mip coverage.
pub use sashiko_vegetation::cooked::ALPHA_CUTOFF as TWIG_CUTOFF;
pub const TWIG_ALPHA: u8 = (TWIG_CUTOFF * 255.).ceil() as u8;

pub struct Maps {
    pub bark: Image,
    pub twigs: Image,
    pub detail: Image,
    pub normal: Image,
    pub orm: Image,
}

pub struct Image {
    pub side: usize,
    pub pixels: Vec<[u8; 4]>,
}

impl Image {
    fn source(root: &Path, name: &str, alpha: bool) -> Result<Self> {
        let path = root.join(name);
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if bytes.starts_with(b"version https://git-lfs") {
            return Err(format!("{name}: fetch Git LFS material originals first").into());
        }
        if root.join("SHA256SUMS").is_file() {
            let manifest = fs::read_to_string(root.join("SHA256SUMS"))?;
            let line = format!("{:x}  {name}", Sha256::digest(&bytes));
            if !manifest.lines().any(|l| l == line) {
                return Err(format!("{name}: material hash mismatch").into());
            }
        }
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let mut reader = decoder.read_info()?;
        let info = reader.info();
        if !(128..=4096).contains(&info.width) || info.width != info.height {
            return Err(format!("{name}: expected a square RGB[A] texture (128 to 4096)").into());
        }
        let side = info.width as usize;
        let mut buf = vec![0; side * side * 4];
        let frame = reader.next_frame(&mut buf)?;
        if frame.color_type != png::ColorType::Rgba {
            return Err("expected RGB or RGBA".into());
        }
        let pixels = buf.as_chunks::<4>().0.to_vec();
        if alpha && !(pixels.iter().any(|p| p[3] < 32) && pixels.iter().any(|p| p[3] > 200)) {
            return Err(format!("{name}: foliage must have an alpha mask").into());
        }
        Ok(Self { side, pixels })
    }

    pub fn build(side: usize, f: impl Fn(usize, usize) -> [u8; 4]) -> Self {
        let pixels = (0..side * side).map(|i| f(i % side, i / side)).collect();
        Self { side, pixels }
    }

    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.pixels[y * self.side + x]
    }

    /// Overlap the positive edge with the negative edge on both axes.
    fn tiled(&self, side: usize) -> Self {
        let sample = |i: usize| {
            let margin = self.side / 12;
            let t = i * (self.side - margin) / side;
            let fade = (t as f32 / margin as f32).min(1.);
            (
                t,
                (self.side - margin + t) % self.side,
                fade * fade * (3. - 2. * fade),
            )
        };
        Self::build(side, |x, y| {
            let (x0, x1, u) = sample(x);
            let (y0, y1, v) = sample(y);
            let mix = |a: [u8; 4], b: [u8; 4], t: f32| {
                std::array::from_fn(|i| (a[i] as f32 * t + b[i] as f32 * (1. - t)).round() as u8)
            };
            mix(
                mix(self.at(x0, y0), self.at(x1, y0), u),
                mix(self.at(x0, y1), self.at(x1, y1), u),
                v,
            )
        })
    }

    fn downsample(&self, masked: bool) -> Self {
        let mut mip = Self::build(self.side / 2, |x, y| {
            let samples = [
                self.at(2 * x, 2 * y),
                self.at(2 * x + 1, 2 * y),
                self.at(2 * x, 2 * y + 1),
                self.at(2 * x + 1, 2 * y + 1),
            ];
            let alpha = samples.iter().map(|p| p[3] as u32).sum::<u32>();
            let mut out = std::array::from_fn(|c| {
                if alpha == 0 {
                    return samples[0][c];
                }
                (samples
                    .iter()
                    .map(|p| p[c] as u32 * p[3] as u32)
                    .sum::<u32>()
                    / alpha) as u8
            });
            out[3] = ((alpha + 2) / 4) as u8;
            out
        });
        if masked && mip.side >= 4 {
            mip.filter_sprays(self);
        }
        mip
    }

    pub fn mips(&self, masked: bool) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(6 * self.side * self.side);
        bytes.extend_from_slice(self.pixels.as_flattened());
        if self.side > 1 {
            let mut mip = self.downsample(masked);
            loop {
                bytes.extend_from_slice(mip.pixels.as_flattened());
                if mip.side == 1 {
                    break;
                }
                mip = mip.downsample(masked);
            }
        }
        bytes
    }

    pub fn save_png(&self, path: &Path) -> Result<()> {
        save_png(path, self.side, self.side, self.pixels.as_flattened())
    }
}

pub fn save_png(path: &Path, width: usize, height: usize, rgba: &[u8]) -> Result<()> {
    let mut out = BufWriter::new(fs::File::create(path)?);
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    out.flush()?;
    Ok(())
}

impl Maps {
    pub fn load(dir: &Path, key: &str) -> Result<Self> {
        let bark = Image::source(dir, &format!("{key}_bark.png"), false)?.tiled(512);
        let twigs = Image::source(dir, &format!("{key}_twigs.png"), true)?.atlas(1024);
        let n = bark.side;
        let height = |x: usize, y: usize| {
            let [r, g, b, _] = bark.at(x % n, y % n);
            (f32::from(r) + 2. * f32::from(g) + f32::from(b)) / 1020.
                + 0.021 * (std::f32::consts::TAU * (x % n) as f32 * 49. / n as f32).sin()
        };
        let normal = Image::build(n, |x, y| {
            let dx = height(x + n - 1, y) - height(x + 1, y);
            let dy = height(x, y + n - 1) - height(x, y + 1);
            let unit = (dx * dx + dy * dy + 0.16).sqrt();
            let encode = |t: f32| ((t / unit + 1.) * 127.5).round() as u8;
            [encode(dx), encode(dy), encode(0.4), 255]
        });
        let orm = Image::build(n, |x, y| [255, (232. - height(x, y) * 44.) as u8, 0, 255]);
        Ok(Self {
            detail: leaf::bake(&twigs),
            bark,
            twigs,
            normal,
            orm,
        })
    }

    pub fn layers(&self) -> [Layer<'_>; 5] {
        [
            Layer::new("bark", &self.bark, Filter::Color),
            Layer::new("bark-normal", &self.normal, Filter::Linear),
            Layer::new("bark-orm", &self.orm, Filter::Linear),
            Layer::new("twigs", &self.twigs, Filter::Mask),
            Layer::new("twigs-detail", &self.detail, Filter::Detail(&self.twigs)),
        ]
    }

    pub fn valley(&self, path: &Path, key: &str) -> Result<()> {
        for layer in self.layers() {
            let mut w = BufWriter::new(fs::File::create(
                path.join(format!("{key}-{}.rgba", layer.name)),
            )?);
            let side = layer.image.side as u32;
            for field in [side, side, side.ilog2() + 1] {
                w.write_all(&field.to_le_bytes())?;
            }
            w.write_all(&layer.mips())?;
            w.flush()?;
        }
        Ok(())
    }
}

enum Filter<'a> {
    Linear,
    Color,
    Mask,
    Detail(&'a Image),
}

pub struct Layer<'a> {
    name: &'static str,
    pub image: &'a Image,
    filter: Filter<'a>,
}

impl<'a> Layer<'a> {
    fn new(name: &'static str, image: &'a Image, filter: Filter<'a>) -> Self {
        Self {
            name,
            image,
            filter,
        }
    }

    #[cfg(all(windows, feature = "desktop"))]
    pub fn is_srgb(&self) -> bool {
        matches!(self.filter, Filter::Color | Filter::Mask)
    }

    pub fn mips(&self) -> Vec<u8> {
        match self.filter {
            Filter::Detail(atlas) => leaf::mips(self.image, atlas),
            Filter::Mask => self.image.mips(true),
            _ => self.image.mips(false),
        }
    }
}
