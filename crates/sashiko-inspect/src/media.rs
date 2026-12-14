//! Tick-indexed, bounded capture for an inspector host. A sequence owns the
//! input clock until the last requested image has been read back.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

/// Total input ticks, not the mutable game clock (which may stop in a menu).
pub const HZ: u32 = 60;
pub const MAX_TICKS: u32 = 5 * HZ;
pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 360;
const RGB_BYTES: usize = WIDTH * HEIGHT * 3;
const CAPACITY: usize = (MAX_TICKS / 2) as usize;

#[derive(Clone, Copy, Debug)]
pub struct Sequence {
    stride: u32,
    count: u32,
}

impl Sequence {
    /// Zero ticks samples the current image without advancing the simulation.
    pub fn new(ticks: u32, fps: u32) -> Result<Self, &'static str> {
        if !matches!(fps, 15 | 30) || ticks > MAX_TICKS || !ticks.is_multiple_of(HZ / fps) {
            return Err("BAD_SEQUENCE");
        }
        let stride = HZ / fps;
        Ok(Self {
            stride: if ticks == 0 { 0 } else { stride },
            count: (ticks / stride).max(1),
        })
    }
    pub fn stride(self) -> u32 {
        self.stride
    }
    pub fn count(self) -> u32 {
        self.count
    }
}

struct Image {
    tick: u64,
    tag: u64,
    rgb: Box<[u8]>,
}

/// A fixed allocation for one host, outside the normal presentation path.
/// IDs are never reused: referring to overwritten pixels is an error.
pub struct Media {
    images: Vec<Image>,
    next: u64,
    len: usize,
    srgb: [u8; 256],
}

impl Media {
    pub fn prepare() -> Self {
        Self::with_capacity(CAPACITY)
    }

    fn with_capacity(capacity: usize) -> Self {
        let images = (0..capacity)
            .map(|_| Image {
                tick: 0,
                tag: 0,
                rgb: vec![0; RGB_BYTES].into_boxed_slice(),
            })
            .collect();
        let srgb = std::array::from_fn(|i| {
            let f = i as f32 / 255.;
            (255.
                * if f <= 0.0031308 {
                    12.92 * f
                } else {
                    1.055 * f.powf(1. / 2.4) - 0.055
                })
            .round() as u8
        });
        Self {
            images,
            next: 0,
            len: 0,
            srgb,
        }
    }

    pub fn next_frame(&self) -> u64 {
        self.next
    }

    pub fn begin(&mut self) {
        self.len = 0;
    }

    /// The renderer lends completed linear RGBA8 pixels only until it reuses
    /// its readback slot. Store a fit-to-window sRGB image of them immediately.
    pub fn push(
        &mut self,
        tick: u64,
        tag: u64,
        [width, height]: [u32; 2],
        rgba: &[u8],
    ) -> Result<(), &'static str> {
        let (w, h) = (width as usize, height as usize);
        if w > 16_384
            || h > 16_384
            || w == 0
            || h == 0
            || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len())
        {
            return Err("BAD_FRAME");
        }
        if self.len == self.images.len() {
            return Err("CAPACITY");
        }
        let next = self.next.checked_add(1).ok_or("CAPACITY")?;
        let image = &mut self.images[self.len];
        let scale = (WIDTH as f64 / w as f64).min(HEIGHT as f64 / h as f64);
        let cols = ((w as f64 * scale).round() as usize).clamp(1, WIDTH);
        let rows = ((h as f64 * scale).round() as usize).clamp(1, HEIGHT);
        if (cols, rows) != (WIDTH, HEIGHT) {
            image.rgb.fill(0);
        }
        // Average in linear space before the sRGB transfer. The usual small
        // window has exactly two source pixels per axis per output texel.
        for y in 0..rows {
            let y0 = y * h / rows;
            let y1 = ((y + 1) * h / rows).max(y0 + 1);
            for x in 0..cols {
                let x0 = x * w / cols;
                let x1 = ((x + 1) * w / cols).max(x0 + 1);
                let mut sum = [0usize; 3];
                for row in y0..y1 {
                    for p in rgba[4 * (row * w + x0)..4 * (row * w + x1)]
                        .as_chunks::<4>()
                        .0
                    {
                        for c in 0..3 {
                            sum[c] += usize::from(p[c]);
                        }
                    }
                }
                let n = (x1 - x0) * (y1 - y0);
                let dst = 3 * ((y + (HEIGHT - rows) / 2) * WIDTH + x + (WIDTH - cols) / 2);
                for (c, total) in sum.into_iter().enumerate() {
                    image.rgb[dst + c] = self.srgb[(total + n / 2) / n];
                }
            }
        }
        image.tick = tick;
        image.tag = tag;
        self.next = next;
        self.len += 1;
        Ok(())
    }

    pub(crate) fn read(&self, id: u64) -> Result<Value, &'static str> {
        let index = id
            .checked_sub(self.next - self.len as u64)
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < self.len)
            .ok_or("FRAME_EXPIRED")?;
        let image = &self.images[index];
        Ok(
            json!({"id":id.to_string(),"tick":image.tick.to_string(),"frame":image.tag.to_string(),
            "size":[WIDTH,HEIGHT],"rgb24":STANDARD.encode(&image.rgb)}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_limits_and_current_tick_stills() {
        for (ticks, fps) in [(1, 15), (300, 0), (304, 15), (8, 60), (0, 10)] {
            assert!(Sequence::new(ticks, fps).is_err());
        }
        assert_eq!(Sequence::new(300, 30).unwrap().count(), 150);
        assert_eq!(Sequence::new(60, 15).unwrap().stride(), 4);
        let still = Sequence::new(0, 15).unwrap();
        assert_eq!((still.count(), still.stride()), (1, 0));
    }
    #[test]
    fn invalid_input_does_not_publish_or_replace_an_image() {
        let mut m = Media::with_capacity(1);
        let pixel = [255, 0, 0, 255];
        m.push(4, 9, [1, 1], &pixel).unwrap();
        assert!(m.push(5, 10, [2, 2], &pixel).is_err());
        let p = m.read(0).unwrap();
        assert_eq!(p["tick"], "4");
        assert_eq!(p["frame"], "9");
        let rgb = STANDARD.decode(p["rgb24"].as_str().unwrap()).unwrap();
        assert_eq!(&rgb[..3], &[0, 0, 0]);
        assert_eq!(&rgb[WIDTH * 3 / 2..][..3], &[255, 0, 0]);
        assert!(m.read(u64::MAX).is_err());
        m.begin();
        m.push(6, 12, [1, 1], &pixel).unwrap();
        assert_eq!(m.read(0), Err("FRAME_EXPIRED"));
        assert_eq!(m.read(1).unwrap()["tick"], "6");
    }
}
