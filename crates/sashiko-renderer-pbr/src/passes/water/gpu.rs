//! The reviewed water interface on a horizontal test card, independent
//! of terrain, post processing, weather and exposure.
use super::*;
use crate::core::{
    graph::GraphPool,
    runtime::{Runtime, RuntimeConfig},
};
use std::{error::Error, num::NonZeroUsize, time::Duration};

fn tank(config: RuntimeConfig) -> Result<(), Box<dyn Error>> {
    let program = programs::tank(config.shader_format())?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    let desc = ImageDesc::rgba16_float(5, 9);
    let uniform = BufferDesc { size: 64 };
    prep.reserve_buffer(uniform, 1)?;
    prep.reserve_raster_pass("tank", SampleCount::X1, |pass| {
        pass.transient_attachment("test card", desc)?;
        pass.draws(&program, 1)
    })?;
    let mut runtime = Runtime::new(config, Default::default(), prep.working_set())?;
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let optics = WaterOptics::default();
    let mut worst = 0f64;
    for mud in [0f32, 0.7] {
        let row = |[r, g, b]: [f32; 3], w| [r, g, b, w];
        let constants = [
            row(optics.absorption, optics.refractive_index),
            row(optics.scattering, mud),
            row(optics.sediment_absorption, 0.),
            row(optics.sediment_scattering, 0.),
        ]
        .map(|r| r.map(f32::to_le_bytes));
        let mut graph = pool.begin()?;
        let image = graph.image("test card", desc)?;
        let view = graph.image_view(image, 0, 0)?;
        let buffer = graph.buffer("coefficients", uniform)?;
        graph.upload_buffer(
            "fixture",
            buffer,
            0,
            constants.as_flattened().as_flattened(),
        )?;
        graph.raster(
            "tank",
            RasterAttachments {
                colors: &[Attachment {
                    view,
                    load: LoadOp::Clear([0.; 4]),
                    store: StoreOp::Store,
                }],
                depth: None,
                color_resolves: &[],
            },
            |pass| {
                pass.draw_fullscreen(
                    &program,
                    &[Binding {
                        group: 0,
                        binding: 0,
                        resource: BindingResource::Buffer {
                            buffer,
                            offset: 0,
                            size: 64,
                        },
                    }],
                    RasterConstants::default(),
                )
            },
        )?;
        let read = graph.readback_image("reference", image)?;
        let submit = runtime.submit(&graph.compile()?)?;
        let mut result = runtime
            .wait_for_frame(submit.id(), Duration::from_secs(20))?
            .ok_or("water reference timed out")?;
        let mut bytes = [0; 5 * 9 * 8];
        result.readback_into(read, &mut bytes)?;
        // Scalar Snell angles, geometric path and s/p Fresnel at a planar
        // interface. Pin the selected wavelengths independently of the GPU.
        for (i, angle) in [0f64, 50., 82.].into_iter().enumerate() {
            let a = angle.to_radians();
            let b = (a.sin() / 1.333).asin();
            let f = if i == 0 {
                ((1.333f64 - 1.) / (1.333 + 1.)).powi(2)
            } else {
                0.5 * (((a - b).sin() / (a + b).sin()).powi(2)
                    + ((a - b).tan() / (a + b).tan()).powi(2))
            };
            for (j, y) in [0., 0.005, 0.05, 0.29, 1.5].into_iter().enumerate() {
                let sigma = [0.342, 0.0605, 0.01722];
                let silt = [1.47, 1.46, 1.78];
                let t = |k: usize| (-(sigma[k] + silt[k] * f64::from(mud)) * y / b.cos()).exp();
                // Independently obtain the projected solid angle ratio from
                // Snell's angles. Use the normal-incidence limit at zero.
                let ratio = if i == 0 {
                    1. / f64::from(optics.refractive_index)
                } else {
                    b.sin() / a.sin()
                };
                let gain = (1. - f) * ratio.powi(2);
                for (r, expected) in [
                    [t(0), t(1), t(2), f],
                    [b.sin(), -b.cos(), 0., y * b.tan()],
                    [t(0) * gain, t(1) * gain, t(2) * gain, gain],
                ]
                .into_iter()
                .enumerate()
                {
                    for (channel, target) in expected.into_iter().enumerate() {
                        let k = 8 * (5 * (3 * i + r) + j) + 2 * channel;
                        let value = half::f16::from_le_bytes([bytes[k], bytes[k + 1]]).to_f64();
                        let error = (value - target).abs();
                        worst = worst.max(error);
                        assert!(
                            error < 0.0018,
                            "depth {y} m, {angle} degrees, sediment {mud}, row {r}, channel {channel}: {value} vs {target}"
                        );
                    }
                }
            }
        }
    }
    eprintln!("Water tank, 30 cases, worst absolute error {worst:.7}");
    crate::validation::check_validation(runtime)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan and requested validation layers"]
fn vulkan_water_tank() -> Result<(), Box<dyn Error>> {
    tank(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12 and requested validation layers"]
fn d3d12_water_tank() -> Result<(), Box<dyn Error>> {
    tank(RuntimeConfig::D3D12(Default::default()))
}
