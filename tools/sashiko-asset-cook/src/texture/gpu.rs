use block_compression::{CompressionVariant, GpuBlockCompressor};
use sashiko_asset::ImageBlob;
use std::{borrow::Cow, sync::Mutex, time::Duration};

pub(super) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    compressor: Mutex<GpuBlockCompressor>,
    pub identity: String,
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
    pub fn open() -> Result<Self, String> {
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
                    return Ok(Self {
                        device,
                        queue,
                        compressor: Mutex::new(compressor),
                        identity: format!(
                            "wgpu-bc15/{:?}/{:x}:{:x}/{}/{}/{}",
                            info.backend,
                            info.vendor,
                            info.device,
                            info.name,
                            info.driver,
                            info.driver_info
                        ),
                    });
                }
                Err(e) => reason = e,
            }
        }
        Err(reason)
    }

    pub fn encode(&self, image: &ImageBlob, format: texpresso::Format) -> Result<Vec<u8>, String> {
        let variant = match format {
            texpresso::Format::Bc1 => CompressionVariant::BC1,
            texpresso::Format::Bc3 => CompressionVariant::BC3,
            texpresso::Format::Bc5 => CompressionVariant::BC5,
            _ => return Err("unsupported GPU block format".into()),
        };
        let limits = self.device.limits();
        if image.width > limits.max_texture_dimension_2d
            || image.height > limits.max_texture_dimension_2d
        {
            return Err("image exceeds the GPU texture dimension limit".into());
        }
        let mut levels = Vec::new();
        let mut offset = 0usize;
        let mut pixels = image.pixels.as_slice();
        for level in 0..image.mip_levels {
            let (w, h) = (
                (image.width >> level).max(1),
                (image.height >> level).max(1),
            );
            let (mip, rest) = pixels.split_at(w as usize * h as usize * 4);
            levels.push((w, h, mip, offset));
            offset += variant.blocks_byte_size(w, h);
            pixels = rest;
        }
        let size = offset as u64;
        if size
            > limits
                .max_storage_buffer_binding_size
                .min(limits.max_buffer_size)
                .min(u64::from(u32::MAX))
        {
            return Err("mip chain exceeds the GPU storage buffer limit".into());
        }
        let mut compressor = self
            .compressor
            .lock()
            .map_err(|_| "GPU encoder lock poisoned")?;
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
            for (w, h, mip, offset) in levels {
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
                compressor.add_compression_task(
                    variant,
                    &texture.create_view(&Default::default()),
                    width,
                    height,
                    &blocks,
                    None,
                    Some(offset as u32),
                );
            }
            let mut encoder = self.device.create_command_encoder(&Default::default());
            compressor.compress(&mut encoder.begin_compute_pass(&Default::default()));
            encoder.copy_buffer_to_buffer(&blocks, 0, &readback, 0, size);
            let submission = self.queue.submit([encoder.finish()]);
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
            let result = readback
                .slice(..)
                .get_mapped_range()
                .map_err(|e| e.to_string())?
                .to_vec();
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
