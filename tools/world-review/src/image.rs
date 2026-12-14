//! RGBA8 display images. All edits address the original top-left pixel grid.
use crate::{Result, invalid};
use std::{
    fs,
    io::{BufWriter, Cursor},
    path::Path,
};

#[derive(Clone, Debug)]
pub struct Image {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let mut reader = decoder.read_info().map_err(invalid)?;
        let info = reader.info();
        let size = [info.width, info.height];
        if size.into_iter().any(|v| !(1..=8192).contains(&v)) {
            return Err(invalid("unsupported image size"));
        }
        let mut rgba = vec![
            0;
            reader
                .output_buffer_size()
                .ok_or_else(|| invalid("invalid PNG length"))?
        ];
        let frame = reader.next_frame(&mut rgba).map_err(invalid)?;
        if [frame.width, frame.height] != size
            || frame.bit_depth != png::BitDepth::Eight
            || frame.color_type != png::ColorType::Rgba
            || frame.buffer_size() != rgba.len()
        {
            return Err(invalid("expected an RGB or RGBA image"));
        }
        Ok(Self { size, rgba })
    }
    pub fn open(path: &Path) -> Result<Self> {
        Self::decode(&fs::read(path)?)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut output = png::Encoder::new(
            BufWriter::new(fs::File::create(path)?),
            self.size[0],
            self.size[1],
        );
        output.set_color(png::ColorType::Rgba);
        output.set_depth(png::BitDepth::Eight);
        let mut writer = output.write_header().map_err(invalid)?;
        writer.write_image_data(&self.rgba).map_err(invalid)?;
        writer.finish().map_err(invalid)
    }
    pub fn difference(&self, after: &Self) -> Result<Self> {
        if after.size != self.size {
            return Err(invalid("comparison dimensions differ"));
        }
        let mut out = self.clone();
        for (a, b) in out
            .rgba
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(after.rgba.as_chunks::<4>().0)
        {
            for i in 0..3 {
                a[i] = a[i].abs_diff(b[i]).saturating_mul(4);
            }
            a[3] = 255;
        }
        Ok(out)
    }
    pub fn thumbnail(&self, width: u32) -> Self {
        let [w, h] = self.size;
        let width = width.clamp(1, w);
        let height = (h * width / w).max(1);
        let mut rgba = Vec::with_capacity((4 * width * height) as usize);
        for y in 0..height {
            for x in 0..width {
                let i = ((y * h / height * w + x * w / width) * 4) as usize;
                rgba.extend_from_slice(&self.rgba[i..i + 4]);
            }
        }
        Self {
            size: [width, height],
            rgba,
        }
    }
}
