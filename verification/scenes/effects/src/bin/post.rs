//! HDR calibration chart with a bright point, moving bars and a glossy plane.
//! Odd dimensions exercise every pyramid edge, including the final partial tile.
use half::f16;
use sashiko_renderer_pbr::{
    core::{
        capacity::{GraphRequirements, Preparation},
        graph::*,
        runtime::{Runtime, RuntimeConfig},
    },
    passes::post::*,
    pbr::{Projection, Sun, ViewInput},
};
use std::{error::Error, num::NonZeroUsize, path::Path, time::Duration};

#[cfg(feature = "memory-profiling")]
use sashiko_renderer_pbr::core::measurement::{CountingAllocator, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOC: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const W: u32 = 641;
const H: u32 = 359;
#[path = "shared/capture.rs"]
mod capture;

fn chart(channel: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity((W * H * 8) as usize);
    for y in 0..H {
        for x in 0..W {
            let moving = (80..240).contains(&y);
            let color = match channel {
                1 => [0., 0., -1., 0.25],
                2 => [0.02, 0.03, 0.05, 1.],
                3 => [0.01, 0.01, 0.01, 0.05],
                4 => [if moving { 16. } else { 0. }, 0., 8., 8.],
                _ if x.abs_diff(W / 2) < 5 && y.abs_diff(H / 2) < 5 => [25., 12., 5., 1.],
                _ if moving && (x / 14) % 2 == 1 => [0.14, 0.48, 0.76, 1.],
                _ => [0.02 + x as f32 / W as f32 * 0.1, 0.03, 0.05, 1.],
            };
            data.extend(
                color
                    .into_iter()
                    .flat_map(|c| f16::from_f32(c).to_le_bytes()),
            );
        }
    }
    data
}

fn render(mut config: RuntimeConfig, off: bool, sky: bool, shot: Option<&str>) -> Result<()> {
    let format = config.shader_format();
    let settings = if off {
        PostProcessSettings::default()
    } else {
        PostProcessSettings {
            quality: PostProcessQuality::High,
            grade: ColorGrade {
                kelvin: 5900.,
                saturation: 1.1,
                ..Default::default()
            },
            bloom: 0.25,
            gtao: 0.8,
            ssr: 0.7,
            sharpen: 0.6,
            object_blur: 1.,
            camera_blur: 0.2,
            max_coc_pixels: 6.,
            focus_m: 1.5,
            f_stop: 1.8,
            sun_flare: 0.4,
            grain: 0.02,
            chromatic_pixels: 1.2,
            vignette: 0.45,
            ..Default::default()
        }
    };
    let profile = PostProcessProfile::new(settings, vec![])?;
    let programs = PostProcessPrograms::import(&profile, format, |name| -> Result<_> {
        Ok(std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../crates/sashiko-renderer-pbr/standard-shaders")
                .join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    })?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    programs.reserve(&mut prep, PostProcessExtents::native([W, H]))?;
    let hdr = ImageDesc::rgba16_float(W, H);
    let depth = ImageDesc::depth32(W, H);
    prep.reserve_image(hdr, 5)?;
    prep.reserve_image(depth, 1)?;
    let bytes = (W * H * 8) as usize;
    prep.add_graph_requirements(GraphRequirements {
        resources: 6,
        passes: 7,
        accesses: 7,
        attachments: 1,
        name_bytes: 256,
        upload_bytes: bytes * 5,
        ..Default::default()
    })?;
    // D3D12 footprints pad rows to 256 bytes and offsets to 512 bytes.
    let footprint = (u64::from(W) * 8).next_multiple_of(256) * u64::from(H);
    config.fit_preparation(&prep, 5 * footprint.next_multiple_of(512) + 8192, footprint)?;
    let limits = prep.runtime_limits(Default::default())?;
    let mut pool = GraphPool::new(limits.graph, 1)?;
    let mut rt = Runtime::new(config, limits, prep.working_set())?;
    let a = 100. / 99.;
    let view = ViewInput::new(
        [
            [H as f32 / W as f32, 0., 0., 0.],
            [0., -1., 0., 0.],
            [0., 0., a, 1.],
            [0., 0., -a, 0.],
        ],
        [0.; 3],
        [0., 0., 1.],
        [1., 100.],
        Projection::Perspective,
    )?;
    let sun = Sun::from_rgb_lux([0.6, 0., 0.8], [5.; 3])?;
    let inputs: [Vec<u8>; 5] = std::array::from_fn(chart);
    let mut data = vec![0; bytes];
    let frames = if cfg!(feature = "memory-profiling") {
        256
    } else {
        1
    };
    #[cfg(feature = "memory-profiling")]
    let mut start = Snapshot::now();
    for i in 0..frames {
        #[cfg(feature = "memory-profiling")]
        if i == 16 {
            start = Snapshot::now();
        }
        let mut g = pool.begin()?;
        let mut upload = |channel: usize| -> Result<_> {
            let input = g.image("chart", hdr)?;
            g.upload_image("chart", input, &inputs[channel])?;
            Ok(input)
        };
        let scene = upload(0)?;
        let normal = upload(1)?;
        let diffuse = upload(2)?;
        let specular = upload(3)?;
        let motion = upload(4)?;
        let z = g.image("plane", depth)?;
        g.attachment_pass(
            "plane",
            RasterAttachments {
                colors: &[],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: g.image_view(z, 0, 0)?,
                    load: LoadOp::Clear(if sky { 1. } else { a - a / 8. }),
                    store: StoreOp::Store,
                }),
            },
        )?;
        let p = programs.begin(
            &mut g,
            profile.camera(view.eye()),
            view,
            sun,
            CameraMotion {
                previous: Some(view),
                frame_index: i + 1,
                ..Default::default()
            },
        )?;
        let color = p.gtao(&mut g, scene, z, normal, diffuse)?;
        let color = p.reflections(&mut g, color, z, normal, specular)?;
        let color = p.optics(&mut g, color, Some(z), Some(motion))?;
        let color = p.hdr(&mut g, color)?;
        let color = p.display(&mut g, color)?;
        let read = g.readback_image("chart", color)?;
        let submission = rt.submit(&g.compile()?)?;
        let mut result = rt
            .wait_for_frame(submission.id(), Duration::from_secs(20))?
            .ok_or("post timeout")?;
        result.readback_into(read, &mut data)?;
    }
    #[cfg(feature = "memory-profiling")]
    println!("240 frames {:?}", Snapshot::now().since(start));
    if !data
        .as_chunks::<2>()
        .0
        .iter()
        .all(|b| f16::from_le_bytes(*b).is_finite())
    {
        return Err("nonfinite output".into());
    }
    if off {
        assert_eq!(data, inputs[0]);
    } else {
        let red = |x: u32, y: u32| {
            let i = ((y * W + x) * 8) as usize;
            f16::from_le_bytes([data[i], data[i + 1]]).to_f32()
        };
        let glint = red(W / 2, H / 2);
        let flare = red(W * 71 / 100, H / 2);
        let corner = red(0, 0);
        println!("center={glint:.4} sun={flare:.4} corner={corner:.4}");
        assert!(glint > 0.8 && corner < 0.05);
        if sky {
            assert!(flare > 0.8);
        } else {
            assert!(flare < 0.5);
        }
    }
    if let Some(file) = shot {
        capture::shot(file, &data)?;
    }
    capture::finish(rt)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let file = args
        .windows(2)
        .find(|a| a[0] == "--shot")
        .map(|a| a[1].as_str());
    let config = if has("--d3d12") {
        #[cfg(all(windows, feature = "d3d12"))]
        {
            RuntimeConfig::D3D12(Default::default())
        }
        #[cfg(not(all(windows, feature = "d3d12")))]
        return Err("enable d3d12 on Windows".into());
    } else {
        RuntimeConfig::Vulkan(Default::default())
    };
    render(config, has("--off"), has("--sky"), file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires Vulkan and the requested validation layers"]
    fn vulkan_post() -> Result<()> {
        for (off, sky) in [(true, false), (false, false), (false, true)] {
            render(RuntimeConfig::Vulkan(Default::default()), off, sky, None)?;
        }
        Ok(())
    }
    #[cfg(all(windows, feature = "d3d12"))]
    #[test]
    #[ignore = "requires D3D12 and the requested validation layers"]
    fn d3d12_post() -> Result<()> {
        for (off, sky) in [(true, false), (false, false), (false, true)] {
            render(RuntimeConfig::D3D12(Default::default()), off, sky, None)?;
        }
        Ok(())
    }
}
