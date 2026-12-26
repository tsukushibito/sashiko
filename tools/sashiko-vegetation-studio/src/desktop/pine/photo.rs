//! Repeated, frozen studio exposures. Jitter the sub-pixel position and
//! aperture independently. Resolve display-linear values before sRGB encoding.
use super::{Editor, Framing, Result, SCALE};
use sashiko_renderer_pbr::{
    pbr::{Projection, ViewInput},
    view::CameraView,
};
use sashiko_vegetation_cook::Vec3;
use std::path::Path;

pub struct Exposure {
    pub samples: u64,
    sum: Vec<[u16; 3]>,
    extent: [u32; 2],
}

fn radical(mut x: u64, base: u64) -> f32 {
    let mut w = 1.;
    let mut s = 0.;
    while x > 0 {
        w /= base as f32;
        s += (x % base) as f32 * w;
        x /= base;
    }
    s
}

impl Exposure {
    pub fn new(samples: u64) -> Self {
        Self {
            samples,
            sum: vec![],
            extent: [0; 2],
        }
    }
    pub fn camera(&self, mut view: CameraView, e: &Editor, frame: u64) -> Result<CameraView> {
        if self.samples == 1 {
            return Ok(view);
        }
        let i = frame % self.samples;
        let crate::studio::Preview::Pine(p) = e.shown().as_ref() else {
            return Err("photo requires a pine master".into());
        };
        let c = view.camera;
        let mut matrix = c.clip_from_world();
        let (_, right, up) = e.orbit.axes();
        let (target, _) = e.orbit.framing.target(&p.model);
        let mut focus = (target * SCALE - Vec3::from(c.eye())).length();
        if e.orbit.framing == Framing::Bark {
            focus -= p.design.diameter_cm * 0.005 * SCALE;
        }
        // A 2.8 mm entrance pupil at model scale. Focus the ray bundle
        // at the selected organ instead of blurring the finished frame.
        let (sin, cos) = (std::f32::consts::TAU * radical(i, 5)).sin_cos();
        let delta = (right * cos + up * sin) * (0.0014 * SCALE * radical(i + 1, 3).sqrt());
        let jitter = [
            (i as f32 + 0.5) / self.samples as f32 - 0.5,
            radical(i, 2) - 0.5 + 0.5 / self.samples as f32,
        ];
        for row in 0..2 {
            let shift = delta.x() * matrix[0][row]
                + delta.y() * matrix[1][row]
                + delta.z() * matrix[2][row];
            matrix[3][row] -= shift;
            let centre = shift / focus.max(0.001) + 2. * jitter[row] / view.extent[row] as f32;
            for column in &mut matrix {
                column[row] += centre * column[3];
            }
        }
        let eye = Vec3::from(c.eye()) + delta;
        view.camera = ViewInput::new(
            matrix,
            eye.into(),
            c.forward(),
            c.near_far(),
            Projection::Perspective,
        )?;
        Ok(view)
    }

    pub fn record(
        &mut self,
        path: &Path,
        extent: [u32; 2],
        bytes: &[u8],
        frame: u64,
    ) -> Result<()> {
        let i = frame % self.samples;
        if i == 0 {
            self.extent = extent;
            self.sum.resize(bytes.len() / 4, [0; 3]);
            self.sum.fill([0; 3]);
        }
        if self.extent != extent || self.sum.len() * 4 != bytes.len() {
            return Err("resized during a still exposure".into());
        }
        for (v, p) in self.sum.iter_mut().zip(bytes.as_chunks::<4>().0) {
            for j in 0..3 {
                v[j] += u16::from(p[j]);
            }
        }
        if i + 1 == self.samples {
            let mut rgba = Vec::with_capacity(bytes.len());
            for &pixel in &self.sum {
                rgba.extend(pixel.map(|n| {
                    let x = n as f32 / (255. * self.samples as f32);
                    let v = if x <= 0.0031308 {
                        12.92 * x
                    } else {
                        1.055 * x.powf(1. / 2.4) - 0.055
                    };
                    (v * 255.).round() as u8
                }));
                rgba.push(255);
            }
            crate::texture::save_png(path, extent[0] as usize, extent[1] as usize, &rgba)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
