//! CPAL owns the renderer until the stream is destroyed. No control-side edits in the callback.
use crate::{AudioRenderer, Frame, RATE, status::Status};
use cpal::{
    FromSample, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use std::{
    sync::{atomic::AtomicBool, mpsc},
    time::Duration,
};
type DeviceResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct AudioOutput {
    stream: Option<cpal::Stream>,
    renderer: Option<AudioRenderer>,
    back: Option<mpsc::Receiver<AudioRenderer>>,
    lost: Arc<AtomicBool>,
    name: String,
    status: Arc<Status>,
}
struct Driver {
    renderer: Option<AudioRenderer>,
    tx: mpsc::SyncSender<AudioRenderer>,
    phase: f64,
    step: f64,
    prev: Frame,
    next: Frame,
    buffer: [Frame; 128],
    index: usize,
}
impl Drop for Driver {
    fn drop(&mut self) {
        if let Some(r) = self.renderer.take() {
            let _ = self.tx.try_send(r);
        }
    }
}
impl Driver {
    fn fill<T: SizedSample + FromSample<f32>>(
        &mut self,
        out: &mut [T],
        channels: usize,
        info: &cpal::OutputCallbackInfo,
    ) {
        let r = self.renderer.as_mut().unwrap();
        let times = info.timestamp();
        if let Some(d) = times.playback.duration_since(&times.callback) {
            r.status.latency.store(
                (d.as_secs_f64() * RATE as f64) as u64 + (128 - self.index) as u64,
                Relaxed,
            )
        }
        for frame in out.chunks_exact_mut(channels) {
            while self.phase >= 1. {
                if self.index == 128 {
                    r.render(&mut self.buffer);
                    self.index = 0
                }
                self.prev = self.next;
                self.next = self.buffer[self.index];
                self.index += 1;
                self.phase -= 1.;
            }
            let [l, h] = std::array::from_fn(|i| {
                self.prev[i] + (self.next[i] - self.prev[i]) * self.phase as f32
            });
            self.phase += self.step;
            if channels == 1 {
                frame[0] = T::from_sample((l + h) * 0.5)
            } else {
                frame[0] = T::from_sample(l);
                frame[1] = T::from_sample(h);
                frame[2..].fill(T::from_sample(0.))
            }
        }
    }
    fn build<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        lost: Arc<AtomicBool>,
    ) -> DeviceResult<cpal::Stream> {
        let ch = config.channels as usize;
        Ok(device.build_output_stream(
            config,
            move |out: &mut [T], info| {
                #[cfg(feature = "metrics")]
                let start = std::time::Instant::now();
                self.fill(out, ch, info);
                #[cfg(feature = "metrics")]
                {
                    let status = &self.renderer.as_ref().unwrap().status;
                    let ns = start.elapsed().as_nanos() as u64;
                    status.callback_ns.store(ns, Relaxed);
                    status.callbacks.fetch_add(1, Relaxed);
                    status.total_callback_ns.fetch_add(ns, Relaxed);
                    status.max_callback_ns.fetch_max(ns, Relaxed);
                    if ns as f64 > out.len() as f64 / ch as f64 * self.step * 1e9 / RATE as f64 {
                        status.late.fetch_add(1, Relaxed);
                    }
                }
            },
            move |_| lost.store(true, Relaxed),
            None,
        )?)
    }
}
impl AudioOutput {
    pub fn new(r: AudioRenderer) -> Self {
        Self {
            status: r.status.clone(),
            renderer: Some(r),
            stream: None,
            back: None,
            lost: Arc::new(AtomicBool::new(false)),
            name: String::new(),
        }
    }
    pub fn devices() -> DeviceResult<Vec<String>> {
        Ok(cpal::default_host()
            .output_devices()?
            .filter_map(|d| d.name().ok())
            .collect())
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn disconnected(&self) -> bool {
        self.stream.is_none() || self.lost.load(Relaxed)
    }
    pub fn latency_frames(&self) -> u64 {
        self.status.latency.load(Relaxed)
    }
    pub fn close(&mut self) -> DeviceResult<()> {
        self.stream = None;
        if let Some(rx) = &self.back {
            self.renderer = Some(rx.recv_timeout(Duration::from_secs(3))?);
            self.back = None
        }
        Ok(())
    }
    /// Call periodically on the control thread to follow changes of the default endpoint.
    pub fn follow_default(&mut self) -> DeviceResult<()> {
        if self.disconnected()
            || cpal::default_host()
                .default_output_device()
                .and_then(|d| d.name().ok())
                .as_deref()
                != Some(&self.name)
        {
            self.connect(None)?
        }
        Ok(())
    }
    pub fn connect(&mut self, name: Option<&str>) -> DeviceResult<()> {
        let host = cpal::default_host();
        let device = match name {
            None => host.default_output_device(),
            Some(n) => host
                .output_devices()?
                .find(|d| d.name().ok().as_deref() == Some(n)),
        }
        .ok_or("no matching audio endpoint")?;
        let format = device.default_output_config()?;
        let config = format.config();
        if config.channels == 0 || config.sample_rate.0 == 0 {
            return Err("invalid audio endpoint".into());
        }
        let label = device.name()?;
        self.close()?;
        self.lost.store(false, Relaxed);
        let (tx, rx) = mpsc::sync_channel(1);
        self.back = Some(rx);
        let driver = Driver {
            renderer: self.renderer.take(),
            tx,
            phase: 2.,
            step: f64::from(RATE) / f64::from(config.sample_rate.0),
            prev: [0.; 2],
            next: [0.; 2],
            buffer: [[0.; 2]; 128],
            index: 128,
        };
        let lost = self.lost.clone();
        let stream = match format.sample_format() {
            cpal::SampleFormat::F32 => driver.build::<f32>(&device, &config, lost)?,
            cpal::SampleFormat::I16 => driver.build::<i16>(&device, &config, lost)?,
            cpal::SampleFormat::U16 => driver.build::<u16>(&device, &config, lost)?,
            cpal::SampleFormat::I32 => driver.build::<i32>(&device, &config, lost)?,
            _ => return Err("unsupported audio endpoint".into()),
        };
        stream.play()?;
        self.name = label;
        self.stream = Some(stream);
        Ok(())
    }
}
