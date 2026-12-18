#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]

#[allow(dead_code)]
#[path = "../../sashiko-renderer/tests/support/frame_canvas.rs"]
mod shaders;
#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;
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
                binding_sets: None,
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
    drop(result);
    validation::check_validation(runtime)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan device"]
fn vulkan_targets() -> Result<(), Box<dyn std::error::Error>> {
    check_targets(RuntimeConfig::Vulkan(Default::default()))
}

fn check_atlas(config: RuntimeConfig) -> Result<(), Box<dyn std::error::Error>> {
    use sashiko_ui::{ImageId, text::TextEngine};
    use sashiko_ui_renderer::atlas::GlyphAtlas;
    let font = include_bytes!("../../../crates/sashiko-ui/fonts/NotoSansJP-Regular.otf");
    let mut text = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
    let label = text
        .prepare("回復", "Noto Sans JP", 16., 24., None)
        .unwrap();
    let digits = text.prepare("10", "Noto Sans JP", 16., 24., None).unwrap();
    let image = shaders::canvas(
        config.shader_format(),
        ImageFormat::Rgba8Unorm,
        CanvasFragment::Image,
    )?;
    let screen = ImageDesc::rgba8(40, 24);
    let mut runtime = Runtime::new(
        config,
        Default::default(),
        WorkingSet {
            samplers: &[sashiko_renderer::canvas::IMAGE_SAMPLER],
            resources: &[screen, ImageDesc::rgba8(40, 32)]
                .map(|desc| ResourceClass::Image { desc, count: 2 }),
            raster: &[image.clone().into()],
            compute: &[],
        },
    )?;
    let mut pool = GraphPool::new(Default::default(), 2)?;
    let mut renderer = UiRenderer::with_capacity(2);
    let mut list = DisplayList::with_capacity(2);
    // Crop the left side of the first glyph. Its remaining pixels keep their original UVs.
    list.replace(&label.draws([-4., 0.], None).collect::<Vec<_>>())
        .unwrap();
    let mut pending = Vec::new();
    for layouts in [[&label, &digits], [&digits, &label]] {
        let atlas = GlyphAtlas::prepare(40, 32, layouts).unwrap();
        let mut graph = pool.begin()?;
        let view = atlas.upload(&mut graph)?;
        let output = graph.image("text output", screen)?;
        renderer
            .record(
                &mut graph,
                Target {
                    image: output,
                    viewport: RasterRect::new(0, 0, 40, 24),
                    logical_size: [40., 24.],
                    load: LoadOp::Clear([0.; 4]),
                },
                &list,
                Programs {
                    image: Some(&image),
                    fill: None,
                },
                |id| match id {
                    ImageId::Glyph(g) => atlas.resolve(view, g),
                    _ => None,
                },
            )
            .unwrap();
        let capture = graph.readback_image("text capture", output)?;
        let submitted = runtime.submit(&graph.compile()?)?;
        pending.push((submitted.id(), capture));
    }
    let mut expected = vec![[0u8; 4]; 40 * 24];
    for glyph in label.glyphs() {
        let width = glyph.mask.size()[0] as usize;
        for (i, &coverage) in glyph.mask.coverage().iter().enumerate() {
            let x = glyph.origin[0] as isize - 4 + (i % width) as isize;
            let y = glyph.origin[1] as isize + (i / width) as isize;
            if (0..40).contains(&x) && (0..24).contains(&y) {
                expected[(y * 40 + x) as usize] = [coverage; 4];
            }
        }
    }
    assert!(expected.iter().any(|p| p[0] > 0));
    for (frame, capture) in pending {
        let mut result = runtime
            .wait_for_frame(frame, std::time::Duration::from_secs(15))?
            .ok_or("glyph frame timed out")?;
        let mut actual = vec![0; 40 * 24 * 4];
        result.readback_into(capture, &mut actual)?;
        assert_eq!(actual.as_chunks::<4>().0, expected);
    }
    validation::check_validation(runtime)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan device"]
fn vulkan_repacked_glyphs() -> Result<(), Box<dyn std::error::Error>> {
    check_atlas(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 device"]
fn d3d12_repacked_glyphs() -> Result<(), Box<dyn std::error::Error>> {
    check_atlas(RuntimeConfig::D3D12(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 device"]
fn d3d12_targets() -> Result<(), Box<dyn std::error::Error>> {
    check_targets(RuntimeConfig::D3D12(Default::default()))
}
