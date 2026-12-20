#[cfg(all(windows, feature = "desktop"))]
use super::Filter;
use super::{Image, Result};
use sashiko_vegetation_cook::grass::{GrassDesign, leaf};
pub struct Maps {
    pub color: Image,
    pub detail: Image,
    pub orm: Image,
}
impl Maps {
    pub fn bake(d: &GrassDesign, source: &Image, cancel: impl Fn() -> bool) -> Result<Self> {
        let n = 2048;
        let mut maps: [Image; 3] = std::array::from_fn(|_| Image {
            side: n,
            pixels: Vec::with_capacity(n * n),
        });
        for y in 0..n {
            if y % 64 == 0 && cancel() {
                return Err("cancelled".into());
            }
            for x in 0..n {
                let tile = x / 128;
                let u = (x % 128) as f32 / 127.;
                let v = y as f32 / 2047.;
                let ink = source.at(x * source.side / n, y * source.side / n);
                for (image, pixel) in
                    maps.iter_mut()
                        .zip(leaf::texel(&d.plants[tile / 8], tile, u, v, ink))
                {
                    image.pixels.push(pixel)
                }
            }
        }
        let [color, detail, orm] = maps;
        Ok(Self { color, detail, orm })
    }
    #[cfg(all(windows, feature = "desktop"))]
    pub fn soil(path: &std::path::Path) -> Result<Self> {
        let color = Image::source(path, "soil.png", false)?;
        let normal = Image::source(path, "soil_normal.png", false)?;
        if normal.side != 2048 || color.side != 2048 {
            return Err("expected 2048px trial soil".into());
        }
        let detail = Image::build(normal.side, |x, y| {
            let [r, g, _, _] = normal.at(x, y);
            [r, g, 240, 0]
        });
        let orm = Image::build(normal.side, |x, y| {
            [240, normal.at(x, y)[3].clamp(128, 225), 172, 255]
        });
        Ok(Self { color, detail, orm })
    }
    #[cfg(all(windows, feature = "desktop"))]
    pub fn levels(&self, index: usize) -> Vec<u8> {
        let (img, filter) = match index {
            0 => (&self.color, Filter::Cutout),
            1 => (&self.detail, Filter::Linear),
            _ => (&self.orm, Filter::Linear),
        };
        // Stop before narrow strips can sample adjacent species.
        let mut data = img.pixels.as_flattened().to_vec();
        let mut prev = img;
        let mut mip;
        let cutout = index == 0 && img.pixels.iter().any(|p| p[3] == 0);
        for _ in 1..5 {
            let mut next = prev.half(filter);
            if cutout {
                next.preserve_coverage::<16>(prev, 4);
            }
            mip = next;
            data.extend_from_slice(mip.pixels.as_flattened());
            prev = &mip;
        }
        data
    }
}
