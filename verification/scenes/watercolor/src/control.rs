//! UV0 artist masks. PNG alpha is pigment concentration, not opacity.
use sashiko_renderer::PipelineResult;
#[cfg(not(target_arch = "wasm32"))]
use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::Path,
};

pub mod wash;

pub struct Map {
    pub size: [u32; 2],
    pub bytes: Vec<u8>,
}

impl Map {
    /// A petal study: reserve paper on the raised fold and lay a wetter,
    /// pooling stroke along part of the tip. Each effect has a distinct shape.
    pub fn petals() -> Self {
        let side = 256u32;
        let at = |i: u32| (i as f32 + 0.5) / side as f32;
        let channel = |v: f32| v.round().clamp(0., 255.) as u8;
        let mut bytes = Vec::with_capacity((side * side * 4) as usize);
        for j in 0..side {
            for i in 0..side {
                let u = at(i);
                let v = at(j);
                let q = u - 0.52 - 0.093 * (v * 6.).sin();
                let rim = v + 0.05 * (u * 11.).cos();
                let fold = (-q * q * 96.).exp();
                let pool = (-((rim - 0.87) * 6.).powi(2) - ((u - 0.76) * 3.).powi(2)).exp();
                let vein = (u * 47. + v * 5. + (v * 13.).sin()).sin();
                bytes.extend([
                    channel(77. + 79. * v + 47. * pool),
                    channel(108. + 77. * pool + 17. * vein),
                    channel(46. + 142. * pool + 59. * v),
                    channel(175. - 59. * v - 56. * fold + 38. * pool + 10. * vein),
                ]);
            }
        }
        Self {
            size: [side, side],
            bytes,
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(path: &Path) -> PipelineResult<Self> {
        Self::decode(BufReader::new(File::open(path)?))
    }
    pub fn decode(reader: impl std::io::BufRead + std::io::Seek) -> PipelineResult<Self> {
        let mut decoder = png::Decoder::new(reader).read_info()?;
        let info = decoder.info();
        let size = [info.width, info.height];
        if info.color_type != png::ColorType::Rgba
            || info.bit_depth != png::BitDepth::Eight
            || info.animation_control.is_some()
            || size.into_iter().any(|n| n > 4096)
        {
            return Err("control map must be a single RGBA8 PNG up to 4096 x 4096".into());
        }
        let mut bytes = vec![
            0;
            decoder
                .output_buffer_size()
                .ok_or("control image too large")?
        ];
        decoder.next_frame(&mut bytes)?;
        Ok(Self { size, bytes })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self, path: &Path) -> PipelineResult<()> {
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(path)?),
            self.size[0],
            self.size[1],
        );
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.bytes)?;
        writer.finish()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
