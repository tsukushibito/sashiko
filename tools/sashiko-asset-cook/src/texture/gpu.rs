mod batch;
use super::{BatchLimits, GpuTimings};
use batch::{Request, run_batches};
use block_compression::{CompressionVariant, GpuBlockCompressor};
use sashiko_asset::ImageBlob;
use std::{
    borrow::Cow,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) struct Gpu {
    worker: Option<Worker>,
    max_dimension: u32,
    max_output: u64,
    pub identity: String,
}

struct Worker {
    requests: mpsc::Sender<Request>,
    thread: thread::JoinHandle<GpuTimings>,
}

struct DeviceEncoder {
    device: wgpu::Device,
    queue: wgpu::Queue,
    compressor: GpuBlockCompressor,
}

// Device errors can surface at pipeline creation, submission, or readback.
fn checked<T>(
    device: &wgpu::Device,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let result = work();
    let errors = [validation, internal, oom].map(|scope| pollster::block_on(scope.pop()));
    match errors.into_iter().flatten().next() {
        Some(error) => Err(error.to_string()),
        None => result,
    }
}

impl Gpu {
    pub fn open(batch: BatchLimits) -> Result<Self, String> {
        let (mut encoder, identity) = DeviceEncoder::open()?;
        let limits = encoder.device.limits();
        let max_output = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size)
            .min(u64::from(u32::MAX));
        let (sender, receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("scene-bc-encoder".into())
            .spawn(move || {
                run_batches(receiver, batch, max_output, |jobs, size, stats| {
                    encoder.encode_batch(jobs, size, stats)
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            worker: Some(Worker {
                requests: sender,
                thread: worker,
            }),
            max_dimension: limits.max_texture_dimension_2d,
            max_output,
            identity,
        })
    }

    pub fn encode(
        &self,
        image: &mut ImageBlob,
        format: texpresso::Format,
    ) -> Result<Vec<u8>, String> {
        let variant = match format {
            texpresso::Format::Bc1 => CompressionVariant::BC1,
            texpresso::Format::Bc3 => CompressionVariant::BC3,
            texpresso::Format::Bc5 => CompressionVariant::BC5,
            _ => return Err("unsupported GPU block format".into()),
        };
        if image.width > self.max_dimension || image.height > self.max_dimension {
            return Err("image exceeds the GPU texture dimension limit".into());
        }
        let (reply, result) = mpsc::channel();
        let job = Request::new(
            ImageBlob {
                pixels: std::mem::take(&mut image.pixels),
                ..*image
            },
            variant,
            reply,
        );
        if job.output_size > self.max_output {
            return Err("mip chain exceeds the GPU storage buffer limit".into());
        }
        // Each CPU worker has at most one outstanding image and keeps its own cache reservation.
        self.worker
            .as_ref()
            .expect("active GPU encoder")
            .requests
            .send(job)
            .map_err(|_| "GPU encoder worker stopped")?;
        result.recv().map_err(|_| "GPU encoder worker stopped")?
    }

    pub fn finish(&mut self) -> Result<GpuTimings, String> {
        let Some(worker) = self.worker.take() else {
            return Ok(GpuTimings::default());
        };
        drop(worker.requests);
        worker
            .thread
            .join()
            .map_err(|_| "GPU encoder worker panicked".into())
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

impl DeviceEncoder {
    fn open() -> Result<(Self, String), String> {
        // Naga 30 emits illegal ArrayStride decorations on this encoder's Vulkan
        // function-local arrays (VUID-StandaloneSpirv-None-10684, wgpu#7696).
        let supported = wgpu::Backends::DX12 | wgpu::Backends::METAL | wgpu::Backends::GL;
        let backends =
            supported.with_env() & wgpu::Instance::enabled_backend_features() & supported;
        if backends.is_empty() {
            return Err("no enabled native compute backend".into());
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::default().with_env(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let mut adapters = pollster::block_on(instance.enumerate_adapters(backends));
        adapters.sort_by_key(|adapter| {
            let info = adapter.get_info();
            (
                match info.device_type {
                    wgpu::DeviceType::DiscreteGpu => 0,
                    wgpu::DeviceType::IntegratedGpu => 1,
                    _ => 2,
                },
                info.backend == wgpu::Backend::Gl,
            )
        });
        let mut reason = "no hardware compute adapter".to_string();
        for adapter in adapters {
            let info = adapter.get_info();
            if info.device_type == wgpu::DeviceType::Cpu {
                continue;
            }
            let device = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                ..Default::default()
            }));
            let (device, queue) = match device {
                Ok(pair) => pair,
                Err(e) => {
                    reason = e.to_string();
                    continue;
                }
            };
            let compressor = checked(&device, || {
                Ok(GpuBlockCompressor::new(device.clone(), queue.clone()))
            });
            match compressor {
                Ok(compressor) => {
                    let identity = format!(
                        "wgpu-bc15/{:?}/{:x}:{:x}/{}/{}/{}",
                        info.backend,
                        info.vendor,
                        info.device,
                        info.name,
                        info.driver,
                        info.driver_info
                    );
                    return Ok((
                        Self {
                            device,
                            queue,
                            compressor,
                        },
                        identity,
                    ));
                }
                Err(e) => reason = e,
            }
        }
        Err(reason)
    }

    fn encode_batch(
        &mut self,
        batch: &[Request],
        size: u64,
        stats: &mut GpuTimings,
    ) -> Result<Vec<Vec<u8>>, String> {
        checked(&self.device, || {
            let buffer = |usage| {
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let blocks = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
            let readback = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
            let mut offset = 0;
            for job in batch {
                let mut pixels = job.image.pixels.as_slice();
                for level in 0..job.image.mip_levels {
                    let w = (job.image.width >> level).max(1);
                    let h = (job.image.height >> level).max(1);
                    let (mip, rest) = pixels.split_at(w as usize * h as usize * 4);
                    pixels = rest;
                    let width = w.next_multiple_of(4);
                    let height = h.next_multiple_of(4);
                    let extent = wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    };
                    let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                        label: None,
                        size: extent,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    self.queue.write_texture(
                        texture.as_image_copy(),
                        &pad_block_edges(mip, w, h),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(width * 4),
                            rows_per_image: None,
                        },
                        extent,
                    );
                    self.compressor.add_compression_task(
                        job.variant,
                        &texture.create_view(&Default::default()),
                        width,
                        height,
                        &blocks,
                        None,
                        Some(offset as u32),
                    );
                    offset += job.variant.blocks_byte_size(w, h);
                }
            }
            let mut encoder = self.device.create_command_encoder(&Default::default());
            self.compressor
                .compress(&mut encoder.begin_compute_pass(&Default::default()));
            encoder.copy_buffer_to_buffer(&blocks, 0, &readback, 0, size);
            let submission = self.queue.submit([encoder.finish()]);
            stats.submissions += 1;
            *stats.images_per_submission.entry(batch.len()).or_default() += 1;
            let wait = Instant::now();
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
            self.device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(Duration::from_secs(60)),
                })
                .map_err(|e| e.to_string())?;
            rx.try_recv()
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            stats.readback_wait_s += wait.elapsed().as_secs_f64();
            let mapped = readback
                .slice(..)
                .get_mapped_range()
                .map_err(|e| e.to_string())?;
            let mut data = &mapped[..];
            let mut result = Vec::with_capacity(batch.len());
            for job in batch {
                let (bytes, rest) = data.split_at(job.output_size as usize);
                result.push(bytes.to_vec());
                data = rest;
            }
            drop(mapped);
            readback.unmap();
            Ok(result)
        })
    }
}

fn pad_block_edges(pixels: &[u8], w: u32, h: u32) -> Cow<'_, [u8]> {
    let (width, height) = (w.next_multiple_of(4), h.next_multiple_of(4));
    if (width, height) == (w, h) {
        return Cow::Borrowed(pixels);
    }
    let mut padded = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let offset = y.min(h - 1) as usize * w as usize * 4;
        let row = &pixels[offset..offset + w as usize * 4];
        padded.extend_from_slice(row);
        for _ in w..width {
            padded.extend_from_slice(&row[row.len() - 4..]);
        }
    }
    padded.into()
}
