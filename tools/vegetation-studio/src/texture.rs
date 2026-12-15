//! Derive runtime maps from pinned photographs or generated artwork at cook time.
//! The four foliage quadrants are filtered in isolation, with a transparent gutter.
use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufWriter, Cursor, Write},
    path::Path,
};

/// Single cutoff for exported materials, preview, software sheets and mip coverage.
pub const TWIG_CUTOFF: f64 = 0.33;
pub const TWIG_ALPHA: u8 = (TWIG_CUTOFF * 255.).ceil() as u8;

pub struct Maps {
    pub bark: Image,
    pub twigs: Image,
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

    fn atlas(&self, side: usize) -> Self {
        let half = side / 2;
        let gutter = half / 48;
        let local = |i: usize| {
            let k = i % half;
            let start = i / half * (self.side / 2);
            let t = k.saturating_sub(gutter).min(half - 2 * gutter - 1);
            let coord = start + t * (self.side / 2) / (half - 2 * gutter);
            (coord, k < gutter || k >= half - gutter)
        };
        Self::build(side, |x, y| {
            let (px, u) = local(x);
            let (py, v) = local(y);
            let mut color = self.at(px, py);
            if u || v {
                color[3] = 0;
            }
            if color[3] < 12 {
                // A transparent border with a plausible underlying hue
                // avoids black fringes in bilinearly sampled leaf cards.
                color = if x >= half && y >= half {
                    [95, 68, 45, 0]
                } else {
                    [66, 101, 29, 0]
                };
            }
            color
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
            // Match parent coverage at the same cutoff as the valley shader.
            let wanted = self.pixels.iter().filter(|p| p[3] >= TWIG_ALPHA).count() / 4;
            let mut histogram = [0usize; 256];
            for p in &mip.pixels {
                histogram[p[3] as usize] += 1;
            }
            let mut sum = 0;
            for threshold in (1..=255).rev() {
                sum += histogram[threshold];
                if sum >= wanted {
                    let factor = (f32::from(TWIG_ALPHA) / threshold as f32).clamp(0.65, 1.65);
                    for pixel in &mut mip.pixels {
                        pixel[3] = (pixel[3] as f32 * factor).round() as u8;
                    }
                    break;
                }
            }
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

    fn valley(&self, path: &Path, masked: bool) -> Result<()> {
        let mut w = BufWriter::new(fs::File::create(path)?);
        for field in [self.side as u32, self.side as u32, self.side.ilog2() + 1] {
            w.write_all(&field.to_le_bytes())?;
        }
        w.write_all(&self.mips(masked))?;
        w.flush()?;
        Ok(())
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
            bark,
            twigs,
            normal,
            orm,
        })
    }

    pub fn valley(&self, path: &Path, key: &str) -> Result<()> {
        for (name, image) in [
            ("bark", &self.bark),
            ("bark-normal", &self.normal),
            ("bark-orm", &self.orm),
            ("twigs", &self.twigs),
        ] {
            image.valley(&path.join(format!("{key}-{name}.rgba")), name == "twigs")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masking_ignores_hidden_rgb_and_pads_all_cells() {
        let mut leaf = Image::build(128, |_, _| [60, 125, 32, 255]);
        leaf.pixels[0] = [255, 0, 0, 0];
        assert_eq!(leaf.downsample(false).pixels[0], [60, 125, 32, 191]);
        let atlas = leaf.atlas(256);
        assert_eq!(atlas.at(127, 55)[3], 0);
        assert_eq!(atlas.at(129, 55)[3], 0);
        assert_eq!(atlas.at(132, 55)[3], 255);
        assert_eq!(atlas.mips(true).len(), (256 * 256 * 4 - 1) / 3 * 4);
    }
}
