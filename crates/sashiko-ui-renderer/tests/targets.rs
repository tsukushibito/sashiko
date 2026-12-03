#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]

#[allow(dead_code)]
#[path = "../../sashiko-renderer/tests/support/frame_canvas.rs"]
mod shaders;
use sashiko_renderer::{
    canvas::CanvasFragment,
    core::{
        ImageFormat,
        graph::{GraphPool, ImageDesc, LoadOp, RasterRect, SampleCount},
        program::RasterPipelineRequest,
        runtime::{ResourceClass, Runtime, RuntimeConfig, WorkingSet},
    },
};
use sashiko_ui::{DisplayList, Draw, Paint, Rect};
use sashiko_ui_renderer::{Programs, Target, UiRenderer};

fn check_targets(config: RuntimeConfig) -> Result<(), Box<dyn std::error::Error>> {
    let program = shaders::canvas(
        config.shader_format(),
        ImageFormat::Rgba8Unorm,
        CanvasFragment::Fill,
    )?;
    let desc = ImageDesc::rgba8(4, 1);
    let mut runtime = Runtime::new(
        config,
        Default::default(),
        WorkingSet {
            samplers: &[],
            resources: &[ResourceClass::Image { desc, count: 2 }],
            raster: &[RasterPipelineRequest {
                program: program.clone(),
                sample_count: SampleCount::X1,
            }],
            compute: &[],
        },
    )?;
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let mut graph = pool.begin()?;
    let mut list = DisplayList::with_capacity(1);
    list.replace(&[Draw {
        bounds: Rect {
            min: [0., 0.],
            max: [2., 1.],
        },
        clip: Some(Rect {
            min: [1., 0.],
            max: [2., 1.],
        }),
        paint: Paint::Fill([0.5, 0., 0., 0.5]),
    }])
    .unwrap();
    let mut renderer = UiRenderer::with_capacity(1);
    let hud = graph.image("hud", desc)?;
    graph.upload_image("background", hud, &[0, 0, 255, 255].repeat(4))?;
    let panel = graph.image("terminal", desc)?;
    for (image, load) in [(hud, LoadOp::Load), (panel, LoadOp::Clear([0.; 4]))] {
        renderer
            .record(
                &mut graph,
                Target {
                    image,
                    viewport: RasterRect::new(0, 0, 4, 1),
                    logical_size: [2., 1.],
                    load,
                },
                &list,
                Programs {
                    image: None,
                    fill: Some(&program),
                },
                |_| None,
            )
            .unwrap();
    }
    let hud = graph.readback_image("hud pixels", hud)?;
    let panel = graph.readback_image("terminal pixels", panel)?;
    let frame = runtime.submit(&graph.compile()?)?;
    let mut result = runtime
        .wait_for_frame(frame.id(), std::time::Duration::from_secs(15))?
        .ok_or("UI frame timed out")?;
    for (capture, left, right) in [
        (hud, [0, 0, 255, 255], [128, 0, 127, 255]),
        (panel, [0, 0, 0, 0], [128, 0, 0, 128]),
    ] {
        let mut pixels = [0; 16];
        result.readback_into(capture, &mut pixels)?;
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let expected = if index < 2 { left } else { right };
            assert!(
                pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                "{pixel:?} vs {expected:?}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan device"]
fn vulkan_targets() -> Result<(), Box<dyn std::error::Error>> {
    check_targets(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 device"]
fn d3d12_targets() -> Result<(), Box<dyn std::error::Error>> {
    check_targets(RuntimeConfig::D3D12(Default::default()))
}
