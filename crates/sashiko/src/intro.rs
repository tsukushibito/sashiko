//! Resolution-independent intro shared by native startup and offline export.
use glam::Vec2;
use std::time::Duration;
use zeno::{Fill, Mask, Transform};

pub const DURATION: Duration = Duration::from_millis(2800);

#[derive(serde::Deserialize)]
struct Thread([f32; 2], [f32; 2], u32, u16);

#[derive(serde::Deserialize)]
struct Artwork {
    stitches: Vec<Thread>,
    letters: Vec<String>,
}

/// Prepared CPU surface. Pixels are opaque BGRX in memory on Windows.
pub struct Intro {
    extent: glam::UVec2,
    pixels: Vec<u32>,
    scale: f32,
    origin: Vec2,
    stitches: Vec<Thread>,
    letters: Vec<(usize, u8)>,
}

// CSS cubic-bezier(x1, 0, x2, 1).
fn ease(t: f32, x1: f32, x2: f32) -> f32 {
    if !(0.0..1.0).contains(&t) || t == 0. {
        return t.clamp(0., 1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..14 {
        let u = (lo + hi) * 0.5;
        let v = 1. - u;
        if u * (3. * v * (v * x1 + u * x2) + u * u) < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    lo * lo * (3. - 2. * lo)
}

fn blend(base: u32, ink: u32, a: f32) -> u32 {
    let channel = |shift: u32| {
        let b = ((base >> shift) & 255) as f32;
        let i = ((ink >> shift) & 255) as f32;
        ((b + (i - b) * a).round() as u32) << shift
    };
    0xff000000 | channel(16) | channel(8) | channel(0)
}

impl Intro {
    /// Only allocate at startup and on changes of resolution.
    pub fn new([w, h]: [u32; 2]) -> Self {
        let art: Artwork =
            serde_json::from_str(include_str!("intro/logo.json")).expect("baked intro");
        let scale = (w as f32 / 1536.).min(h as f32 / 1024.);
        let origin = (Vec2::new(w as f32, h as f32) - Vec2::new(1536., 1024.) * scale) * 0.5;
        let mut letters = Vec::new();
        for letter in art.letters {
            let (mask, pos) = Mask::new(letter.as_str())
                .style(Fill::EvenOdd)
                .transform(Some(Transform::new(
                    scale, 0., 0., scale, origin.x, origin.y,
                )))
                .render();
            for (i, a) in mask.into_iter().enumerate().filter(|(_, a)| *a != 0) {
                let x = pos.left + (i as u32 % pos.width) as i32;
                let y = pos.top + (i as u32 / pos.width) as i32;
                if (x as u32) < w && (y as u32) < h {
                    letters.push(((y as usize * w as usize) + x as usize, a));
                }
            }
        }
        Self {
            extent: glam::UVec2::new(w, h),
            pixels: vec![0xff000000; w as usize * h as usize],
            scale,
            origin,
            stitches: art.stitches,
            letters,
        }
    }

    pub fn draw(&mut self, elapsed: Duration) -> &[u32] {
        let ms = elapsed.as_secs_f32() * 1000.;
        let fade = |start, duration| ease((ms - start) / duration, 0.42, 0.58);
        let opacity = 1. - fade(2450., 350.);
        let cloth = blend(0, 0x02264b, opacity * fade(0., 300.));
        let tl = (self.origin + self.scale * Vec2::new(474., 71.))
            .round()
            .as_uvec2();
        let br = (self.origin + self.scale * Vec2::new(1062., 659.))
            .round()
            .as_uvec2();
        for y in tl.y..br.y {
            let row = y as usize * self.extent.x as usize;
            self.pixels[row + tl.x as usize..row + br.x as usize].fill(cloth);
        }
        for &Thread(from, to, color, start) in &self.stitches {
            let t = (ms - start as f32) / 140.;
            if t <= 0. {
                continue;
            }
            let a = self.origin + Vec2::from(from) * self.scale;
            let delta = Vec2::from(to) - Vec2::from(from);
            let length = (24. * ease(t, 0.3, 0.35)).min(delta.length());
            let axis = delta.normalize();
            let b = a + axis * (length * self.scale);
            let radius = self.scale * 6.5 + 0.5;
            let min = (a.min(b) - radius).as_uvec2();
            let max = (a.max(b) + radius).ceil().as_uvec2().min(self.extent);
            let alpha = ease(4. * t, 0.3, 0.35);
            let ink = blend(0, color, opacity);
            for y in min.y..max.y {
                for x in min.x..max.x {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - a;
                    let d = p - axis * p.dot(axis).clamp(0., length * self.scale);
                    let coverage = (radius - d.length()).clamp(0., 1.);
                    if coverage > 0. {
                        let pixel =
                            &mut self.pixels[y as usize * self.extent.x as usize + x as usize];
                        *pixel = blend(*pixel, ink, coverage * alpha);
                    }
                }
            }
        }
        let alpha = opacity * fade(1700., 400.) / 255.;
        for &(idx, coverage) in &self.letters {
            self.pixels[idx] = blend(0, 0xfff0d5, alpha * coverage as f32);
        }
        &self.pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animation_can_seek_and_ends_on_black() {
        let mut intro = Intro::new([768, 512]);
        assert_eq!(intro.stitches.len(), 84);
        let frame = intro.draw(Duration::from_millis(2200));
        assert!(frame[350 * 768..].contains(&0xfffff0d5));
        assert!(frame.contains(&0xffff5018));
        assert!(
            intro.draw(Duration::from_millis(900))[350 * 768..]
                .iter()
                .all(|p| *p == 0xff000000)
        );
        for time in [DURATION, Duration::ZERO] {
            assert!(intro.draw(time).iter().all(|p| *p == 0xff000000));
        }
    }
}
