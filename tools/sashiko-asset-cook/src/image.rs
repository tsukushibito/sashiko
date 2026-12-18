use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub(crate) enum ImageRole {
    Color,
    Normal,
    Orm,
    Scalar,
}

impl ImageRole {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::Normal => "normal",
            Self::Orm => "orm",
            Self::Scalar => "scalar",
        }
    }
}

use png::{ColorType, Decoder, Transformations};
use sashiko_asset::ImageBlob;
use sashiko_material_cook::mip::{self, Filter, srgb_to_linear};
use std::{error::Error, io::Cursor};

pub(crate) struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    source: ColorType,
}

impl Decoded {
    /// PBRT's float PNG map selects RGBA alpha when any texel is below one, otherwise the
    /// mean of the linear RGB channels. Gray/gray-alpha use luminance alone.
    pub fn pbrt_scalar(&self) -> Vec<u8> {
        let pixels = self.rgba.as_chunks::<4>().0;
        let alpha = self.source == ColorType::Rgba && pixels.iter().any(|p| p[3] != 255);
        let linear: [f64; 256] = std::array::from_fn(|v| 255. * srgb_to_linear(v as f64 / 255.));
        pixels
            .iter()
            .map(|p| {
                if alpha {
                    linear[p[3] as usize].round() as u8
                } else {
                    ((linear[p[0] as usize] + linear[p[1] as usize] + linear[p[2] as usize]) / 3.)
                        .round() as u8
                }
            })
            .collect()
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Decoded, Box<dyn Error>> {
    if bytes.starts_with(&[0xff, 0xd8]) {
        use jpeg_decoder::{Decoder, PixelFormat};
        let mut decoder = Decoder::new(bytes);
        decoder.read_info()?;
        let info = decoder.info().ok_or("missing JPEG header")?;
        let (source, channels) = match info.pixel_format {
            PixelFormat::L8 => (ColorType::Grayscale, 1),
            PixelFormat::RGB24 => (ColorType::Rgb, 3),
            _ => return Err("glTF JPEG textures require 8-bit grayscale or RGB".into()),
        };
        let count = usize::from(info.width) * usize::from(info.height);
        let size = count.checked_mul(4).ok_or("RGBA image size overflow")?;
        decoder.set_max_decoding_buffer_size(size);
        let pixels = decoder.decode()?;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(size)?;
        for pixel in pixels.chunks_exact(channels) {
            rgba.extend(match pixel {
                [g] => [*g, *g, *g, 255],
                [r, g, b] => [*r, *g, *b, 255],
                _ => unreachable!("8-bit grayscale or RGB"),
            });
        }
        return Ok(Decoded {
            width: info.width.into(),
            height: info.height.into(),
            rgba,
            source,
        });
    }
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let source = reader.info().color_type;
    if reader.info().animation_control.is_some() {
        return Err("animated PNG is unsupported for static glTF textures".into());
    }
    let size = reader.output_buffer_size().ok_or("PNG size overflow")?;
    let mut decoded = Vec::new();
    decoded.try_reserve_exact(size)?;
    decoded.resize(size, 0);
    let frame = reader.next_frame(&mut decoded)?;
    reader.finish()?;
    let width = frame.width as usize;
    let height = frame.height as usize;
    let rgba = match frame.color_type {
        ColorType::Rgba => decoded,
        ColorType::Indexed => return Err("PNG palette was not expanded".into()),
        ty => {
            let length = width
                .checked_mul(height)
                .and_then(|n| n.checked_mul(4))
                .ok_or("RGBA image size overflow")?;
            let mut rgba = Vec::new();
            rgba.try_reserve_exact(length)?;
            for pixel in decoded[..frame.buffer_size()].chunks_exact(ty.samples()) {
                rgba.extend(match pixel {
                    [g] => [*g, *g, *g, 255],
                    [g, a] => [*g, *g, *g, *a],
                    [r, g, b] => [*r, *g, *b, 255],
                    _ => unreachable!("expanded 8-bit grayscale, grayscale/alpha or RGB"),
                });
            }
            rgba
        }
    };
    Ok(Decoded {
        width: frame.width,
        height: frame.height,
        rgba,
        source,
    })
}

pub(crate) fn cook_rgba(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    role: ImageRole,
) -> Result<Vec<u8>, Box<dyn Error>> {
    Ok(pyramid(width, height, rgba, role, false).encode()?)
}

pub(crate) fn cook_cutout(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
) -> Result<Vec<u8>, Box<dyn Error>> {
    Ok(pyramid(width, height, rgba, ImageRole::Color, true).encode()?)
}

pub(super) fn pyramid(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    role: ImageRole,
    cutout: bool,
) -> ImageBlob {
    let filter = match role {
        ImageRole::Color if cutout => Filter::Cutout,
        ImageRole::Color => Filter::Color,
        ImageRole::Normal => Filter::Normal,
        ImageRole::Orm | ImageRole::Scalar => Filter::Linear,
    };
    let mut blob = ImageBlob {
        width,
        height,
        mip_levels: 1,
        format: if role == ImageRole::Color {
            sashiko_asset::ImageBlobFormat::Rgba8Srgb
        } else {
            sashiko_asset::ImageBlobFormat::Rgba8
        },
        pixels: rgba,
    };
    let (mut w, mut h) = (width as usize, height as usize);
    let mut start = 0;
    while w > 1 || h > 1 {
        let next = mip::downsample(blob.pixels[start..].as_chunks::<4>().0, w, h, filter);
        start = blob.pixels.len();
        blob.pixels.extend_from_slice(next.as_flattened());
        blob.mip_levels += 1;
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    if cutout {
        let base = (width as usize) * (height as usize);
        let target = blob.pixels[..4 * base]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] >= 128)
            .count() as f64
            / base as f64;
        let (mut w, mut h) = (width, height);
        let mut rest = &mut blob.pixels[4 * base..];
        while w > 1 || h > 1 {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            let (level, tail) = rest.split_at_mut(w as usize * h as usize * 4);
            preserve_coverage(level, target);
            rest = tail;
        }
    }
    blob
}

/// Choose the nearest representable covered texel count. Prefer no change
/// when several thresholds tie. Leave fully transparent texels transparent.
fn preserve_coverage(level: &mut [u8], target: f64) {
    let pixels = level.as_chunks_mut::<4>().0;
    let mut histogram = [0usize; 256];
    for p in pixels.iter() {
        histogram[p[3] as usize] += 1;
    }
    let goal = (target * pixels.len() as f64).round() as usize;
    let mut above = 0usize;
    let mut best = (usize::MAX, usize::MAX, 128);
    for cutoff in (1usize..=256).rev() {
        if cutoff < 256 {
            above += histogram[cutoff];
        }
        best = best.min((above.abs_diff(goal), cutoff.abs_diff(128), cutoff));
    }
    let cutoff = best.2;
    if cutoff != 128 {
        for p in pixels {
            p[3] = ((usize::from(p[3]) * 128 / cutoff).min(255)) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gltf_jpeg_expands_rgb_and_grayscale_with_opaque_alpha() {
        let rgb = decode(include_bytes!("../tests/fixtures/rgb.jpg")).unwrap();
        assert_eq!((rgb.width, rgb.height, rgb.source), (2, 1, ColorType::Rgb));
        for pixel in rgb.rgba.as_chunks::<4>().0 {
            assert!(
                pixel
                    .iter()
                    .zip([64, 128, 192, 255])
                    .all(|(a, b)| a.abs_diff(b) <= 1)
            );
            assert_eq!(pixel[3], 255);
        }
        let gray = decode(include_bytes!("../tests/fixtures/gray.jpg")).unwrap();
        assert_eq!(
            (gray.width, gray.height, gray.source),
            (1, 2, ColorType::Grayscale)
        );
        assert_eq!(gray.rgba, [64, 64, 64, 255, 64, 64, 64, 255]);
        assert!(decode(&[0xff, 0xd8, 0xff]).is_err());
    }

    #[test]
    fn scalar_png_uses_the_source_channels_and_transfer_function() {
        let mut image = Decoded {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 128, 0, 255, 0, 255],
            source: ColorType::Rgba,
        };
        assert_eq!(image.pbrt_scalar(), [55, 255]);
        image.rgba[3] = 255;
        assert_eq!(image.pbrt_scalar(), [85, 85]);
        image.source = ColorType::GrayscaleAlpha;
        image.rgba = vec![128, 128, 128, 0, 255, 255, 255, 0];
        assert_eq!(image.pbrt_scalar(), [55, 255]);
    }

    #[test]
    fn cutout_mips_keep_covered_color_and_the_closest_threshold_count() {
        let pixels = [255, 0, 0, 0, 0, 255, 0, 255];
        assert_eq!(
            pyramid(2, 1, pixels.into(), ImageRole::Color, true).pixels[8..],
            [0, 255, 0, 128]
        );
        let mut level: Vec<_> = [255, 100, 60, 0]
            .into_iter()
            .flat_map(|a| [0, 0, 0, a])
            .collect();
        preserve_coverage(&mut level, 0.5);
        let covered: Vec<_> = level
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3] >= 128)
            .collect();
        assert_eq!(covered, [true, true, false, false]);
        assert_eq!(level[15], 0);
    }

    #[test]
    fn png_cook_averages_srgb_in_linear_light_and_preserves_linear_alpha() {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 2, 1);
        encoder.set_color(ColorType::GrayscaleAlpha);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[0, 0, 255, 255]).unwrap();
        writer.finish().unwrap();
        let image = decode(&png).unwrap();
        let encoded = cook_rgba(image.width, image.height, image.rgba, ImageRole::Color).unwrap();
        let image = ImageBlob::decode(&encoded).unwrap();
        assert_eq!(image.mip_levels, 2);
        assert!(image.format.is_srgb());
        assert_eq!(
            image.pixels,
            [0, 0, 0, 0, 255, 255, 255, 255, 188, 188, 188, 128]
        );
    }
}
