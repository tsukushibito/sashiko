//! Tick-indexed, bounded capture for an inspector host. A sequence owns the
//! input clock until the last requested image has been read back.
use base64::{Engine, engine::general_purpose::STANDARD};
use sashiko_input::automation::Event as DeviceEvent;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::VecDeque;

/// Total input ticks, not the mutable game clock (which may stop in a menu).
pub const HZ: u32 = 60;
pub const MAX_TICKS: u32 = 5 * HZ;
pub const AUDIO_RATE: u32 = 48_000;
pub const SAMPLES_PER_TICK: usize = (AUDIO_RATE / HZ) as usize;
pub const MAX_SAMPLES: usize = SAMPLES_PER_TICK * 4;
pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 360;
const RGB_BYTES: usize = WIDTH * HEIGHT * 3;
const CAPACITY: usize = (MAX_TICKS / 2) as usize;

#[derive(Clone, Copy, Debug)]
pub struct Sequence {
    ticks: u32,
    fps: u32,
}

impl Sequence {
    /// Zero ticks samples the current image without advancing the simulation.
    pub fn new(ticks: u32, fps: u32) -> Result<Self, &'static str> {
        if !matches!(fps, 15 | 30) || ticks > MAX_TICKS || !ticks.is_multiple_of(HZ / fps) {
            return Err("BAD_SEQUENCE");
        }
        Ok(Self { ticks, fps })
    }
    pub fn ticks(self) -> u32 {
        self.ticks
    }
    pub fn fps(self) -> u32 {
        self.fps
    }
    pub fn stride(self) -> u32 {
        if self.ticks == 0 { 0 } else { HZ / self.fps }
    }
    pub fn count(self) -> u32 {
        (self.ticks * self.fps / HZ).max(1)
    }
}

/// Object-safe view so a World can keep device events in its native action type.
pub trait Source {
    fn read(&self, id: u64) -> Result<Value, &'static str>;
    fn history(&self) -> Value;
    fn clip(&self, start: u64, end: u64, trace: bool) -> Result<Value, &'static str>;
    fn clear(&mut self);
}

const TRACE_LIMIT: usize = 8192;

enum Marker<A> {
    Input(DeviceEvent<A>),
    Game { kind: &'static str, subject: u64 },
}

struct Image {
    id: Option<u64>,
    start: u64,
    tick: u64,
    tag: u64,
    rgb: Box<[u8]>,
    audio: Vec<u8>,
    clipped: usize,
}

impl Image {
    fn new() -> Self {
        Self {
            id: None,
            start: 0,
            tick: 0,
            tag: 0,
            rgb: vec![0; RGB_BYTES].into_boxed_slice(),
            audio: Vec::with_capacity(MAX_SAMPLES * 4),
            clipped: 0,
        }
    }

    fn write_pixels(&mut self, w: usize, h: usize, rgba: &[u8], srgb: &[u8; 256]) {
        let scale = (WIDTH as f64 / w as f64).min(HEIGHT as f64 / h as f64);
        let cols = ((w as f64 * scale).round() as usize).clamp(1, WIDTH);
        let rows = ((h as f64 * scale).round() as usize).clamp(1, HEIGHT);
        if (cols, rows) != (WIDTH, HEIGHT) {
            self.rgb.fill(0);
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
                    self.rgb[dst + c] = srgb[(total + n / 2) / n];
                }
            }
        }
    }

    fn write_audio(&mut self, pcm: &[[f32; 2]]) {
        self.audio.clear();
        self.clipped = 0;
        for &s in pcm.as_flattened() {
            self.clipped += usize::from(s.abs() > 1.);
            // Rust's float -> integer cast saturates, including +1 at 32767.
            self.audio
                .extend_from_slice(&((s * 32768.).round() as i16).to_le_bytes());
        }
    }

    fn descriptor(&self) -> Value {
        json!({"id":self.id.unwrap().to_string(),"start":self.start.to_string(),
            "tick":self.tick.to_string(),"frame":self.tag.to_string()})
    }
}

/// Provision all storage once. The ring stays in chronological order, even
/// when an independent still consumes an ID between successive recordings.
pub struct Media<A> {
    images: VecDeque<Image>,
    still: Image,
    tick: u64,
    next: u64,
    trace: VecDeque<(u64, Marker<A>)>,
    lost_through: u64,
    srgb: [u8; 256],
}

impl<A> Media<A> {
    pub fn prepare() -> Self {
        Self::with_capacity(CAPACITY)
    }

    fn with_capacity(capacity: usize) -> Self {
        let images = (0..capacity).map(|_| Image::new()).collect();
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
            still: Image::new(),
            tick: 0,
            next: 0,
            trace: VecDeque::with_capacity(TRACE_LIMIT),
            lost_through: 0,
            srgb,
        }
    }

    pub fn next_frame(&self) -> u64 {
        self.next
    }

    fn cutoff(&self) -> u64 {
        self.tick.saturating_sub(u64::from(MAX_TICKS))
    }

    /// Called even for ordinary steps that produce no images. Do not let
    /// stale images survive simply because the client stopped requesting them.
    pub fn advance(&mut self, tick: u64) -> Result<(), &'static str> {
        if tick < self.tick {
            return Err("PAST_TICK");
        }
        self.tick = tick;
        while self.trace.front().is_some_and(|(t, _)| *t <= self.cutoff()) {
            self.trace.pop_front();
        }
        Ok(())
    }

    fn mark(&mut self, marker: Marker<A>) {
        if self.trace.len() == TRACE_LIMIT {
            self.lost_through = self.trace.pop_front().unwrap().0;
        }
        self.trace.push_back((self.tick, marker));
    }

    pub fn input(&mut self, event: DeviceEvent<A>) {
        self.mark(Marker::Input(event));
    }

    pub fn event(&mut self, kind: &'static str, subject: u64) {
        self.mark(Marker::Game { kind, subject });
    }

    fn available(&self) -> impl Iterator<Item = &Image> {
        self.images
            .iter()
            .filter(|i| i.id.is_some() && i.start >= self.cutoff())
    }

    /// The renderer lends completed linear RGBA8 pixels only until it reuses
    /// its readback slot. Store a fit-to-window sRGB image of them immediately.
    pub fn push(
        &mut self,
        tick: u64,
        tag: u64,
        [width, height]: [u32; 2],
        rgba: &[u8],
        pcm: &[[f32; 2]],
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
        let stride = pcm.len() / SAMPLES_PER_TICK;
        if !matches!(stride, 0 | 2 | 4)
            || !pcm.len().is_multiple_of(SAMPLES_PER_TICK)
            || stride as u64 > tick
            || !pcm.as_flattened().iter().all(|s| s.is_finite())
        {
            return Err("BAD_AUDIO");
        }
        let start = tick - stride as u64;
        if tick != self.tick
            || (stride != 0
                && self
                    .images
                    .back()
                    .is_some_and(|i| i.id.is_some() && start < i.tick))
        {
            return Err("BAD_INTERVAL");
        }
        let next = self.next.checked_add(1).ok_or("CAPACITY")?;
        let image = if stride == 0 {
            &mut self.still
        } else {
            self.images.rotate_left(1);
            self.images.back_mut().unwrap()
        };
        image.id = Some(self.next);
        image.start = start;
        image.write_pixels(w, h, rgba, &self.srgb);
        image.write_audio(pcm);
        image.tick = tick;
        image.tag = tag;
        self.next = next;
        Ok(())
    }
}

impl<A: Serialize> Source for Media<A> {
    fn read(&self, id: u64) -> Result<Value, &'static str> {
        let image = self
            .available()
            .chain(std::iter::once(&self.still))
            .find(|i| i.id == Some(id) && i.start >= self.cutoff())
            .ok_or("FRAME_EXPIRED")?;
        Ok(
            json!({"id":id.to_string(),"tick":image.tick.to_string(),"frame":image.tag.to_string(),
            "size":[WIDTH,HEIGHT],"rgb24":STANDARD.encode(&image.rgb),
            "rate":AUDIO_RATE,"pcm_s16le":STANDARD.encode(&image.audio),"clipped":image.clipped}),
        )
    }

    fn history(&self) -> Value {
        json!({"tick":self.tick.to_string(),"max_ticks":MAX_TICKS,
            "frames":self.available().map(Image::descriptor).collect::<Vec<_>>()})
    }

    /// The half-open interval (start, end] must contain complete samples.
    /// Never splice over omitted steps or return only part of the trace.
    fn clip(&self, start: u64, end: u64, trace: bool) -> Result<Value, &'static str> {
        if start >= end || end > self.tick {
            return Err("BAD_RANGE");
        }
        if start < self.cutoff() {
            return Err("HISTORY_EXPIRED");
        }
        let mut frames = Vec::new();
        let mut cursor = start;
        let mut fps = 0;
        for frame in self.available().filter(|f| f.tick > start && f.start < end) {
            if frame.start > cursor {
                return Err("MEDIA_GAP");
            }
            if frame.start != cursor || frame.tick > end {
                return Err("BAD_BOUNDARY");
            }
            frames.push(frame.id.unwrap().to_string());
            fps = fps.max(u64::from(HZ) / (frame.tick - frame.start));
            cursor = frame.tick;
        }
        if cursor != end {
            return Err("MEDIA_GAP");
        }
        let mut result =
            json!({"start":start.to_string(),"end":end.to_string(),"fps":fps,"frames":frames});
        if trace {
            if start < self.lost_through {
                return Err("TRACE_EXPIRED");
            }
            let mut inputs = Vec::new();
            let mut events = Vec::new();
            for (tick, marker) in self.trace.iter().filter(|(t, _)| start < *t && *t <= end) {
                match marker {
                    Marker::Input(event) => {
                        inputs.push(json!({"tick":tick.to_string(),"event":event}))
                    }
                    Marker::Game { kind, subject } => events.push(
                        json!({"tick":tick.to_string(),"kind":kind,"subject":subject.to_string()}),
                    ),
                }
            }
            result["inputs"] = Value::Array(inputs);
            result["events"] = Value::Array(events);
        }
        Ok(result)
    }

    fn clear(&mut self) {
        for image in self
            .images
            .iter_mut()
            .chain(std::iter::once(&mut self.still))
        {
            image.id = None;
            image.rgb.fill(0);
            image.audio.fill(0);
        }
        self.trace.clear();
        self.lost_through = self.tick;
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
        let mut m = Media::<u8>::with_capacity(1);
        let pixel = [255, 0, 0, 255];
        m.advance(4).unwrap();
        m.push(4, 9, [1, 1], &pixel, &[]).unwrap();
        assert!(m.push(5, 10, [2, 2], &pixel, &[]).is_err());
        let p = m.read(0).unwrap();
        assert_eq!(p["tick"], "4");
        assert_eq!(p["frame"], "9");
        let rgb = STANDARD.decode(p["rgb24"].as_str().unwrap()).unwrap();
        assert_eq!(&rgb[..3], &[0, 0, 0]);
        assert_eq!(&rgb[WIDTH * 3 / 2..][..3], &[255, 0, 0]);
        assert!(m.read(u64::MAX).is_err());
        m.advance(6).unwrap();
        m.push(6, 12, [1, 1], &pixel, &[]).unwrap();
        assert_eq!(m.read(0), Err("FRAME_EXPIRED"));
        assert_eq!(m.read(1).unwrap()["tick"], "6");
    }

    #[test]
    fn stereo_is_interleaved_little_endian_and_never_partly_published() {
        let mut m = Media::<u8>::with_capacity(1);
        m.advance(2).unwrap();
        let pixel = [0; 4];
        let mut pcm = vec![[0.; 2]; 2 * SAMPLES_PER_TICK];
        pcm[0] = [-1., 1.];
        pcm[1] = [0.5, -2.];
        assert_eq!(m.push(2, 1, [1, 1], &pixel, &pcm[1..]), Err("BAD_AUDIO"));
        pcm[2][1] = f32::NAN;
        assert_eq!(m.push(2, 1, [1, 1], &pixel, &pcm), Err("BAD_AUDIO"));
        assert_eq!(m.next_frame(), 0);
        pcm[2][1] = 0.;
        m.push(2, 1, [1, 1], &pixel, &pcm).unwrap();
        let frame = m.read(0).unwrap();
        let audio = STANDARD
            .decode(frame["pcm_s16le"].as_str().unwrap())
            .unwrap();
        assert_eq!(frame["rate"], 48_000);
        assert_eq!(frame["clipped"], 1);
        assert_eq!(audio.len(), 4 * pcm.len());
        assert_eq!(&audio[..8], &[0, 128, 255, 127, 0, 64, 0, 128]);
    }

    fn picture(m: &mut Media<u8>, tick: u64, stride: usize) {
        m.advance(tick).unwrap();
        let audio = [[0.; 2]; MAX_SAMPLES];
        m.push(
            tick,
            tick * 3,
            [1, 1],
            &[255; 4],
            &audio[..stride * SAMPLES_PER_TICK],
        )
        .unwrap();
    }

    #[test]
    fn stills_do_not_evict_a_clip_and_reused_slots_never_alias() {
        let mut m = Media::<u8>::with_capacity(2);
        m.advance(1).unwrap();
        m.input(DeviceEvent::Key {
            key: 26,
            down: true,
        });
        picture(&mut m, 4, 4);
        picture(&mut m, 4, 0);
        m.advance(5).unwrap();
        m.event("landed", 1);
        picture(&mut m, 6, 2);
        let clip = m.clip(0, 6, true).unwrap();
        assert_eq!(clip["frames"], json!(["0", "2"]));
        assert_eq!(clip["fps"], 30);
        assert_eq!(clip["events"][0]["tick"], "5");
        assert_eq!(clip["inputs"][0]["event"]["key"], 26);
        assert_eq!(m.clip(4, 6, true).unwrap()["inputs"], json!([]));
        assert!(m.clip(0, 6, false).unwrap().get("events").is_none());
        assert_eq!(m.clip(2, 6, false), Err("BAD_BOUNDARY"));
        assert_eq!(m.clip(0, 5, false), Err("BAD_BOUNDARY"));
        picture(&mut m, 8, 2);
        assert_eq!(m.read(0), Err("FRAME_EXPIRED"));
        assert_eq!(m.read(1).unwrap()["tick"], "4");
        assert_eq!(m.history()["frames"][0]["id"], "2");
        m.clear();
        assert_eq!(m.history()["frames"], json!([]));
        assert_eq!(m.read(1), Err("FRAME_EXPIRED"));
        picture(&mut m, 10, 2);
        assert_eq!(m.clip(8, 10, true).unwrap()["frames"], json!(["4"]));
    }

    #[test]
    fn gaps_old_ranges_and_trace_overflow_are_explicit() {
        let mut m = Media::<u8>::with_capacity(2);
        picture(&mut m, 4, 4);
        for _ in 0..=TRACE_LIMIT {
            m.event("collision", 1);
        }
        assert_eq!(m.clip(0, 4, true), Err("TRACE_EXPIRED"));
        assert!(m.clip(0, 4, false).is_ok());
        picture(&mut m, 10, 2);
        assert_eq!(m.clip(0, 10, true), Err("MEDIA_GAP"));
        m.advance(301).unwrap();
        assert_eq!(m.clip(0, 4, true), Err("HISTORY_EXPIRED"));
        assert_eq!(m.read(0), Err("FRAME_EXPIRED"));
        assert!(m.clip(8, 10, true).is_ok());
        assert_eq!(m.advance(4), Err("PAST_TICK"));
        assert_eq!(m.read(0), Err("FRAME_EXPIRED"));
        m.advance(311).unwrap();
        assert_eq!(m.history()["frames"], json!([]));
    }
}
