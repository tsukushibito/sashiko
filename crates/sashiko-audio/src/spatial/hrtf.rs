//! MIT KEMAR compact measurements by Bill Gardner & Keith Martin. See ../../NOTICE.
use crate::Frame;
use glam::Vec4;
use sashiko_math::Vec3;
const N: usize = 140;
const DATA: &[u8; 14 * 19 * N * 4] = include_bytes!("kemar.bin");
pub(crate) struct Filter {
    direction: Option<Vec3>,
    coeff: [[Vec4; 2]; N / 4],
    history: [f32; N * 2],
    index: usize,
}
impl Filter {
    pub fn new() -> Self {
        Self {
            direction: None,
            coeff: [[Vec4::ZERO; 2]; N / 4],
            history: [0.; N * 2],
            index: 0,
        }
    }
    pub fn reset(&mut self) {
        self.history.fill(0.);
        self.index = 0;
    }
    pub fn aim(&mut self, dir: Vec3) {
        if self.direction == Some(dir) {
            return;
        }
        self.direction = Some(dir);
        let az = dir.x().abs().atan2(dir.z()).to_degrees() / 10.;
        let el = (dir.y().clamp(-1., 1.).asin().to_degrees() / 10. + 4.).clamp(0., 13.);
        let flip = usize::from(dir.x() < 0.);
        for k in 0..N {
            let coef = &mut self.coeff[k / 4];
            for (ch, dst) in coef.iter_mut().enumerate() {
                let read = |a: usize, e: usize| {
                    let i = ((e.min(13) * 19 + a.min(18)) * N + k) * 4 + (ch ^ flip) * 2;
                    f32::from(i16::from_le_bytes([DATA[i], DATA[i + 1]])) / 32768.
                };
                let a = az as usize;
                let e = el as usize;
                let line = |j| read(a, j) * (1. - az.fract()) + read(a + 1, j) * az.fract();
                dst[k % 4] = line(e) * (1. - el.fract()) + line(e + 1) * el.fract();
            }
        }
    }
    pub fn apply(&mut self, s: f32) -> Frame {
        self.index = if self.index == 0 {
            N - 1
        } else {
            self.index - 1
        };
        self.history[self.index] = s;
        self.history[self.index + N] = s;
        let mut sum = [Vec4::ZERO; 2];
        let window = &self.history[self.index..self.index + N];
        for (coef, &x) in self.coeff.iter().zip(window.as_chunks::<4>().0) {
            let samples = Vec4::from_array(x);
            sum[0] += samples * coef[0];
            sum[1] += samples * coef[1];
        }
        sum.map(Vec4::element_sum)
    }
}
