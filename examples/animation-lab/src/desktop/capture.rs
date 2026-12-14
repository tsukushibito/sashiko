//! Explicit offline diagnostics. Readback waits, file I/O and PNG encoding
//! never run during interactive playback or the memory exercise.
use super::{Result, WindowRenderer};
use std::{ffi::OsString, fs, io::BufWriter, path::PathBuf, time::Duration};

pub(super) struct Output {
    path: PathBuf,
    sequence: bool,
    extent: [u32; 2],
    srgb: [u8; 256],
    pixels: Vec<u8>,
}

impl Output {
    pub fn new(
        shot: Option<&OsString>,
        sequence: Option<&OsString>,
        extent: [u32; 2],
    ) -> Result<Option<Self>> {
        let Some(path) = shot.or(sequence) else {
            return Ok(None);
        };
        if sequence.is_some() {
            fs::create_dir(path)?;
        }
        let srgb = std::array::from_fn(|value| {
            let x = value as f32 / 255.;
            let y = if x < 0.0031308 {
                x * 12.92
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            (255. * y).round() as u8
        });
        Ok(Some(Self {
            path: path.into(),
            sequence: sequence.is_some(),
            extent,
            srgb,
            pixels: vec![0; extent[0] as usize * extent[1] as usize * 4],
        }))
    }

    pub fn write(&mut self, renderer: &mut WindowRenderer, frame: u64) -> Result<()> {
        if !renderer.wait_idle(Duration::from_secs(15))? {
            return Err("readback timed out".into());
        }
        let shot = renderer.take_capture()?.ok_or("missing readback")?;
        if shot.tag != frame || shot.extent != self.extent {
            return Err("unexpected frame or window size during capture".into());
        }
        for (pixel, &[r, g, b, _]) in self
            .pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(shot.bytes.as_chunks::<4>().0)
        {
            *pixel = [
                self.srgb[r as usize],
                self.srgb[g as usize],
                self.srgb[b as usize],
                255,
            ];
        }
        let path = if self.sequence {
            self.path.join(format!("{frame:06}.png"))
        } else {
            self.path.clone()
        };
        let mut png = png::Encoder::new(
            BufWriter::new(fs::File::create_new(path)?),
            shot.extent[0],
            shot.extent[1],
        );
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.set_compression(png::Compression::Fast);
        let mut writer = png.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(())
    }
}
