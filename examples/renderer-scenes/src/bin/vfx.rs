//! Orthographic wall, moving trail and spray, or a UI-only composition.
//! Only the benchmark waits for each completion and samples one output pixel.
use sashiko_renderer::{
    core::{
        capacity::Preparation,
        graph::*,
        profiling::GpuTiming,
        runtime::{Runtime, RuntimeConfig},
    },
    pbr::{Projection, ViewInput},
    vfx::{VfxLayer, VfxPrograms, VfxTarget},
};
use sashiko_vfx::*;
use std::{error::Error, num::NonZeroUsize, path::Path, time::Duration};

#[cfg(feature = "memory-profiling")]
use sashiko_renderer::core::measurement::{CountingAllocator, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOC: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const W: u32 = 1920;
const H: u32 = 1080;

fn build(count: u32, ui: bool) -> Result<(VfxLayer, VfxHandle)> {
    let dot = Emitter {
        sprite: "flare".into(),
        blend: Blend::Additive,
        lifetime: 1200,
        color: [[0.13, 0.65, 1., 0.78]; 2],
        size: [9., 4.],
        ..Default::default()
    };
    let radius = if ui { 120. } else { 0.25 };
    let sources = [
        (
            "mist",
            Emitter {
                count,
                spread: [810., 415., radius],
                scatter: [21., 32., 0.],
                wind: [12., -27., 0.],
                drag: 0.46,
                softness: 0.3,
                ..dot.clone()
            },
        ),
        (
            "trail",
            Emitter {
                kind: Kind::Ribbon,
                sprite: "streak".into(),
                interval: 1,
                lifetime: 86,
                size: [24., 1.],
                color: [[1., 0.49, 0.11, 1.], [1., 0.1, 0.05, 0.]],
                ..dot.clone()
            },
        ),
        (
            "halo",
            Emitter {
                kind: Kind::Decal,
                normal: [0., 0., -1.],
                depth: 0.1,
                blend: Blend::Alpha,
                size: [645.; 2],
                color: [[0.45, 0.12, 0.08, 0.94]; 2],
                ..dot
            },
        ),
    ];
    let asset = VfxAsset {
        atlas: "test".into(),
        sprites: [
            (
                "flare".into(),
                Sprite {
                    rect: [0., 0., 0.5, 1.],
                    frames: 1,
                },
            ),
            (
                "streak".into(),
                Sprite {
                    rect: [0.5, 0., 0.5, 1.],
                    frames: 1,
                },
            ),
        ]
        .into(),
        effects: sources
            .into_iter()
            .map(|(n, e)| (n.into(), VfxDefinition { emitters: vec![e] }))
            .collect(),
    };
    let mut w = VfxWorld::new(
        VfxLibrary::new(asset)?.into(),
        VfxCapacity {
            instances: 3,
            particles: count + 100,
            batches: 88,
        },
        60.try_into()?,
    );
    if !ui {
        w.play("halo", 1, [960., 540., 5.], 0)?;
    }
    w.play("mist", 2, [960., 540., 4.75], 2026)?;
    let trail = w.play("trail", 3, point(0), 0)?;
    Ok((VfxLayer::new(w)?, trail))
}

fn point(i: usize) -> [f32; 3] {
    let t = i as f32 * 0.043;
    [960. + 510. * t.cos(), 540. + 235. * (2. * t).sin(), 4.]
}

fn shot(file: &str, data: &[u8]) -> Result<()> {
    let mut png = png::Encoder::new(std::fs::File::create(file)?, W, H);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    let mut rgb = Vec::with_capacity((W * H * 3) as usize);
    for pixel in data.as_chunks::<8>().0 {
        for pair in pixel[..6].as_chunks::<2>().0 {
            let c = half::f16::from_le_bytes(*pair).to_f32().max(0.);
            rgb.push((255. * (c / (1. + c)).powf(1. / 2.2)) as u8);
        }
    }
    png.write_header()?.write_image_data(&rgb)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let value = |flag: &str| {
        args.windows(2)
            .find(|a| a[0] == flag)
            .map(|a| a[1].as_str())
    };
    let ui = args.iter().any(|a| a == "--screen");
    let count = value("--particles").unwrap_or("10000").parse::<u32>()?;
    if !(1..=100_000).contains(&count) {
        return Err("use 1 to 100000 particles".into());
    }
    let capture = value("--shot");
    let mut config = if args.iter().any(|a| a == "--d3d12") {
        #[cfg(all(windows, feature = "d3d12"))]
        {
            RuntimeConfig::D3D12(Default::default())
        }
        #[cfg(not(all(windows, feature = "d3d12")))]
        return Err("enable d3d12 on Windows".into());
    } else {
        RuntimeConfig::Vulkan(Default::default())
    };
    let fmt = config.shader_format();
    let (mut layer, handle) = build(count, ui)?;
    let cap = layer.world.capacity();
    let programs = VfxPrograms::import(
        fmt,
        |name| -> Result<_> {
            Ok(std::fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../crates/sashiko-renderer/standard-shaders")
                    .join(fmt.asset_directory())
                    .join(format!("{name}.{}", fmt.extension())),
            )?)
        },
        (!ui).then_some(cap),
        if ui { std::slice::from_ref(&cap) } else { &[] },
    )?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    programs.reserve(&mut prep, SampleCount::X1)?;
    let hdr = ImageDesc::rgba16_float(W, H);
    let depth = ImageDesc::depth32(W, H);
    let tex = ImageDesc::rgba8(64, 32);
    let pixel = ImageDesc::rgba16_float(1, 1);
    for desc in [hdr, tex, pixel] {
        prep.reserve_image(desc, 1)?;
    }
    if !ui {
        prep.reserve_image(depth, 1)?;
    }
    let limits = prep.runtime_limits(Default::default())?;
    config.fit_preparation(
        &prep,
        prep.graph_requirements().upload_bytes as u64 + 8192,
        if capture.is_some() {
            u64::from(W * H) * 8
        } else {
            256
        },
    )?;
    let mut pool = GraphPool::new(limits.graph, 1)?;
    let mut rt = Runtime::new(config, limits, prep.working_set())?;
    rt.set_profiling(true)?;
    let view = ViewInput::new(
        [
            [2. / W as f32, 0., 0., 0.],
            [0., 2. / H as f32, 0., 0.],
            [0., 0., 0.125, 0.],
            [-1., -1., -0.125, 1.],
        ],
        [0.; 3],
        [0., 0., 1.],
        [1., 9.],
        Projection::Orthographic,
    )?;
    let atlas = std::array::from_fn::<_, 2048, _>(|i| {
        let x = if i % 64 < 32 {
            (i % 32) as f32 - 15.5
        } else {
            0.
        };
        let y = (i / 64) as f32 - 15.5;
        [
            255,
            255,
            255,
            (255. * (-(x * x + y * y) * 0.016).exp()) as u8,
        ]
    });
    let mut samples = [0u64; 240];
    #[cfg(feature = "memory-profiling")]
    let mut start = Snapshot::default();
    for i in 0..360 + usize::from(capture.is_some()) {
        #[cfg(feature = "memory-profiling")]
        if i == 120 {
            start = Snapshot::now();
        }
        layer.world.set_transform(handle, point(i));
        layer.world.tick();
        let mut g = pool.begin()?;
        let sheet = g.image("atlas", tex)?;
        g.upload_image("atlas", sheet, atlas.as_flattened())?;
        let color = g.image("scene", hdr)?;
        let wall = if ui {
            None
        } else {
            Some(g.image("wall", depth)?)
        };
        g.attachment_pass(
            "base",
            RasterAttachments {
                colors: &[Attachment {
                    view: g.image_view(color, 0, 0)?,
                    load: LoadOp::Clear([0.004, 0.009, 0.024, 1.]),
                    store: StoreOp::Store,
                }],
                color_resolves: &[],
                depth: if let Some(d) = wall {
                    Some(Attachment {
                        view: g.image_view(d, 0, 0)?,
                        load: LoadOp::Clear(0.5),
                        store: StoreOp::Store,
                    })
                } else {
                    None
                },
            },
        )?;
        let target = VfxTarget {
            color,
            atlas: g.image_view(sheet, 0, 0)?,
            extent: [W, H],
            clip: None,
        };
        if let Some(d) = wall {
            layer.draw_world(&mut g, &programs, target, d, view)?;
        } else {
            layer.draw_screen(&mut g, &programs, target, 0)?;
        }
        let image = if i == 360 {
            color
        } else {
            let sample = g.image("sample", pixel)?;
            g.copy_image_region(
                "sample",
                color,
                ImageRegion {
                    origin: [W / 2, H / 2],
                    extent: [1, 1],
                    mip_level: 0,
                },
                sample,
                0,
                [0; 2],
            )?;
            sample
        };
        let read = g.readback_image("result", image)?;
        let submission = rt.submit(&g.compile()?)?;
        let mut result = rt
            .wait_for_frame(submission.id(), Duration::from_secs(20))?
            .ok_or("VFX timeout")?;
        if i == 360 {
            let mut bytes = vec![0; (W * H * 8) as usize];
            result.readback_into(read, &mut bytes)?;
            shot(capture.unwrap(), &bytes)?;
        } else {
            result.readback_into(read, &mut [0; 8])?;
            if i >= 120 {
                let GpuTiming::Available { elapsed, .. } =
                    result.metrics().ok_or("missing profile")?.gpu
                else {
                    return Err("unavailable timestamps".into());
                };
                samples[i - 120] = elapsed.as_nanos() as u64;
            }
        }
        drop(result);
        drop(submission);
        #[cfg(feature = "memory-profiling")]
        if i == 359 {
            let delta = Snapshot::now().since(start);
            println!("240 frames {delta:?}");
        }
    }
    samples.sort_unstable();
    println!(
        "particles={count} screen={ui} pages={} median={:.4}ms p95={:.4}ms dropped={}",
        layer.recorded_pages(),
        (samples[119] + samples[120]) as f64 / 2e6,
        samples[227] as f64 / 1e6,
        layer.world.stats().dropped
    );
    let strict = cfg!(feature = "development-validation");
    if let Some(vk) = rt.as_vulkan() {
        let memory = vk.memory_stats()?;
        println!("VMA bytes={}", memory.vma_allocation_bytes);
        let monitor = vk.validation_monitor();
        drop(rt);
        let report = monitor.report();
        if !report.is_clean()
            || strict
                && (report.core_validation != Some(true)
                    || report.synchronization_validation != Some(true))
        {
            return Err(format!("{report:?}").into());
        }
        return Ok(());
    }
    #[cfg(all(windows, feature = "d3d12"))]
    if let Some(dx) = rt.as_d3d12() {
        let memory = dx.memory_stats()?;
        println!("cached bytes={}", memory.cached_logical_bytes);
        let monitor = dx.validation_monitor();
        drop(rt);
        let r = monitor.snapshot();
        if !r.is_clean()
            || strict
                && !(r.debug_layer_enabled && r.gpu_based_validation_enabled && r.teardown_checked)
        {
            return Err(format!("{r:?}").into());
        }
    }
    Ok(())
}
