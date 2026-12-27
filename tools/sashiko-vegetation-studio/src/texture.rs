//! Derive runtime maps from pinned photographs or generated artwork at cook time.
//! The four foliage quadrants are filtered in isolation, with a transparent gutter.
mod atlas;
mod bark;
pub mod grass;
pub mod herb;
mod leaf;
pub mod pine;
mod relief;
use crate::Result;
use sashiko_material_cook::mip::{self, Filter};
use sashiko_vegetation_cook::cooked::TreeMap;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufWriter, Cursor, Write},
    path::Path,
};

/// Single cutoff for exported materials, preview, software sheets and mip coverage.
pub use sashiko_vegetation_cook::cooked::ALPHA_CUTOFF as TWIG_CUTOFF;
pub const TWIG_ALPHA: u8 = (TWIG_CUTOFF * 255.).ceil() as u8;

pub struct Maps {
    pub woodland: bool,
    pub bark: Image,
    pub twigs: Image,
    pub detail: Image,
    pub normal: Image,
    pub orm: Image,
}

pub struct Image {
    /// Row width in pixels. Source tiles are square, baked wood can be taller.
    pub side: usize,
    pub pixels: Vec<[u8; 4]>,
}

impl Image {
    pub(crate) fn source(root: &Path, name: &str, alpha: bool) -> Result<Self> {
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

    pub fn build(side: usize, f: impl FnMut(usize, usize) -> [u8; 4]) -> Self {
        Self::build_rect(side, side, f)
    }

    fn build_rect(width: usize, height: usize, mut f: impl FnMut(usize, usize) -> [u8; 4]) -> Self {
        let pixels = (0..width * height)
            .map(|i| f(i % width, i / width))
            .collect();
        Self {
            side: width,
            pixels,
        }
    }

    pub fn height(&self) -> usize {
        self.pixels.len() / self.side
    }

    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.pixels[y * self.side + x]
    }

    /// Overlap the positive edge with the negative edge on both axes.
    fn tiled(&self, side: usize) -> Self {
        let sample = |i: usize| {
            let margin = self.side / 12;
            let t = i * (self.side - margin) / side;
            let fade = (t as f64 / margin as f64).min(1.);
            (
                t,
                (self.side - margin + t) % self.side,
                fade * fade * (3. - 2. * fade),
            )
        };
        Self::build(side, |x, y| {
            let (x0, x1, u) = sample(x);
            let (y0, y1, v) = sample(y);
            if u == 1. && v == 1. {
                return self.at(x0, y0);
            }
            let samples = [
                (self.at(x0, y0), u * v),
                (self.at(x1, y0), (1. - u) * v),
                (self.at(x0, y1), u * (1. - v)),
                (self.at(x1, y1), (1. - u) * (1. - v)),
            ];
            std::array::from_fn(|i| {
                let mut sum = 0.;
                for (p, w) in samples {
                    let v = f64::from(p[i]) / 255.;
                    sum += w * if i == 3 { v } else { mip::srgb_to_linear(v) };
                }
                let v = if i == 3 {
                    sum
                } else {
                    mip::linear_to_srgb(sum)
                };
                (v * 255.).round() as u8
            })
        })
    }

    fn half(&self, filter: Filter) -> Self {
        Self {
            side: (self.side / 2).max(1),
            pixels: mip::downsample(&self.pixels, self.side, self.height(), filter),
        }
    }

    fn downsample(&self, filter: Filter) -> Self {
        let mut mip = self.half(filter);
        if filter == Filter::Cutout && mip.side >= 4 {
            mip.filter_sprays(self);
        }
        mip
    }

    pub(crate) fn mips(&self, filter: Filter) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(6 * self.pixels.len());
        bytes.extend_from_slice(self.pixels.as_flattened());
        let mut prev = self;
        let mut mip;
        while prev.pixels.len() > 1 {
            mip = prev.downsample(filter);
            bytes.extend_from_slice(mip.pixels.as_flattened());
            prev = &mip;
        }
        bytes
    }

    pub fn save_png(&self, path: &Path) -> Result<()> {
        save_png(path, self.side, self.height(), self.pixels.as_flattened())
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
    /// Projected opaque fraction of each trimmed card in the cooked atlas.
    pub fn shadow_coverage(&self) -> [f32; 4] {
        let cell = self.twigs.side / 2;
        let height = (cell as f32 * sashiko_vegetation_cook::tree::STEM_V).round() as usize;
        std::array::from_fn(|i| {
            let start = i % 2 * cell + i / 2 * cell * self.twigs.side;
            let count = (0..height)
                .map(|y| {
                    let row = start + y * self.twigs.side;
                    self.twigs.pixels[row..row + cell]
                        .iter()
                        .filter(|p| p[3] >= TWIG_ALPHA)
                        .count()
                })
                .sum::<usize>();
            count as f32 / (cell * height) as f32
        })
    }

    pub fn woodland(species: sashiko_vegetation_cook::tree::woodland::Species) -> Self {
        let bank = sashiko_vegetation_cook::tree::woodland::surface::bake(species);
        let layer = |kind: TreeMap, pixels| Image {
            side: kind.side(),
            pixels,
        };
        Self {
            woodland: true,
            bark: layer(TreeMap::Bark, bank.bark),
            normal: layer(TreeMap::BarkNormal, bank.normal),
            orm: layer(TreeMap::BarkOrm, bank.orm),
            twigs: layer(TreeMap::Twigs, bank.twigs),
            detail: layer(TreeMap::TwigDetail, bank.detail),
        }
    }

    pub fn load(dir: &Path, key: &str) -> Result<Self> {
        let mut bark =
            Image::source(dir, &format!("{key}_bark.png"), false)?.tiled(TreeMap::Bark.side());
        let twigs =
            Image::source(dir, &format!("{key}_twigs.png"), true)?.atlas(TreeMap::Twigs.side());
        let (normal, orm) = bark::bake(&bark);
        if key == "sugi" {
            bark::weather_cedar(&mut bark);
        }
        Ok(Self {
            woodland: false,
            detail: leaf::bake(&twigs, relief::Atlas::Sprays),
            bark,
            twigs,
            normal,
            orm,
        })
    }

    pub fn surfaces(&self) -> [sashiko_vegetation_cook::cook::Surface; 2] {
        let surface = |image: &Image, cutoff| sashiko_vegetation_cook::cook::Surface {
            extent: [image.side as u32; 2],
            rgba: image.pixels.as_flattened().into(),
            factor: [1.; 4],
            cutoff,
        };
        [
            surface(&self.bark, None),
            surface(&self.twigs, Some(TWIG_CUTOFF as f32)),
        ]
    }

    pub fn layers(&self) -> [Layer<'_>; TreeMap::ALL.len()] {
        TreeMap::ALL.map(|kind| Layer { kind, maps: self })
    }

    pub fn valley(&self, path: &Path, key: &str) -> Result<()> {
        for layer in self.layers() {
            let mut w = BufWriter::new(fs::File::create(
                path.join(format!("{}.rgba", layer.kind.name(key))),
            )?);
            let side = layer.image().side as u32;
            for field in [side, side, side.ilog2() + 1] {
                w.write_all(&field.to_le_bytes())?;
            }
            w.write_all(&layer.mips())?;
            w.flush()?;
        }
        Ok(())
    }
}

pub struct Layer<'a> {
    pub kind: TreeMap,
    maps: &'a Maps,
}

impl Layer<'_> {
    pub fn image(&self) -> &Image {
        match self.kind {
            TreeMap::Bark => &self.maps.bark,
            TreeMap::BarkNormal => &self.maps.normal,
            TreeMap::BarkOrm => &self.maps.orm,
            TreeMap::Twigs => &self.maps.twigs,
            TreeMap::TwigDetail => &self.maps.detail,
        }
    }

    pub fn mips(&self) -> Vec<u8> {
        match self.kind {
            TreeMap::BarkNormal => bark::mips(self.image()),
            TreeMap::TwigDetail => leaf::mips(self.image(), &self.maps.twigs),
            TreeMap::Twigs if self.maps.woodland => {
                let mut chain = Vec::with_capacity(self.kind.mip_bytes());
                let mut top = self.image();
                let mut stored;
                loop {
                    chain.extend_from_slice(top.pixels.as_flattened());
                    if top.side == 1 {
                        break;
                    }
                    let mut next = top.half(Filter::Cutout);
                    if next.side >= 4 {
                        next.preserve_woodland(top);
                    }
                    stored = next;
                    top = &stored;
                }
                chain
            }
            TreeMap::Twigs => self.image().mips(Filter::Cutout),
            TreeMap::Bark => self.image().mips(Filter::Color),
            TreeMap::BarkOrm => self.image().mips(Filter::Linear),
        }
    }
}
