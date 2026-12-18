//! Exercise the packaged kernel on controlled black surfaces and empty sky.
use super::*;
use crate::pbr::{Projection, Sun};
use half::f16;
use sashiko_renderer_core::{
    graph::{Attachment, GraphPool, LoadOp, RasterAttachments, StoreOp},
    runtime::{Runtime, RuntimeConfig},
};
use std::{error::Error, num::NonZeroUsize, path::Path, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn check(config: RuntimeConfig) -> Result<()> {
    let format = config.shader_format();
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("standard-shaders")
        .join(format.asset_directory())
        .join(format!("{MOTION_MODULE}.{}", format.extension()));
    let cloud = file.with_file_name(format!("{CLOUD_MODULE}.{}", format.extension()));
    let programs =
        TemporalPrograms::atmosphere_only(format, &std::fs::read(file)?, &std::fs::read(cloud)?)?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    programs.reserve(&mut prep, [9, 9], [9, 9])?;
    let hdr = ImageDesc::rgba16_float(9, 9);
    let depth = ImageDesc::depth32(9, 9);
    prep.reserve_image(hdr, 1)?;
    prep.reserve_image(depth, 1)?;
    let mut rt = Runtime::new(config, Default::default(), prep.working_set())?;
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let a = 2000. / 1999.;
    let view = ViewInput::new(
        [
            [1., 0., 0., 0.],
            [0., -1., 0., 0.],
            [0., 0., a, 1.],
            [0., 0., -a, 0.],
        ],
        [0.; 3],
        [0., 0., 1.],
        [1., 2000.],
        Projection::Perspective,
    )?;
    let sun = Sun::from_rgb_lux([0., 1., 0.], [1000.; 3])?;
    let air = Atmosphere::new(0.003, 52., [1.; 3])?;
    let layer = CloudLayer::new([50., 100.], 1., 0.2)?;
    let mut history = crate::frame::ViewHistory::prepared(Some(&programs), None, [9; 2])?;
    let mut render_layer =
        |distance: Option<f32>, weather, clouds: Option<CloudLayer>| -> Result<[[f32; 3]; 81]> {
            let mut graph = pool.begin()?;
            let scene = graph.image("black", hdr)?;
            let z = graph.image("surface", depth)?;
            graph.attachment_pass(
                "fixture",
                RasterAttachments {
                    colors: &[Attachment {
                        view: graph.image_view(scene, 0, 0)?,
                        load: LoadOp::Clear([0.; 4]),
                        store: StoreOp::Store,
                    }],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view: graph.image_view(z, 0, 0)?,
                        load: LoadOp::Clear(distance.map_or(1., |d| a - a / d)),
                        store: StoreOp::Store,
                    }),
                },
            )?;
            history.begin().atmosphere = weather;
            if let Some(layer) = clouds {
                history.set_clouds(layer, [0.; 2])?;
            }
            let output = history
                .record(&programs, &mut graph, view, sun, z, (scene, None))?
                .0;
            let read = graph.readback_image("atmosphere", output)?;
            let compiled = graph.compile()?;
            assert_eq!(
                compiled
                    .ordered_pass_names()
                    .filter(|&n| n == CLOUD_LAYER)
                    .count(),
                usize::from(clouds.is_some())
            );
            let submit = rt.submit(&compiled)?;
            let mut result = rt
                .wait_for_frame(submit.id(), Duration::from_secs(20))?
                .ok_or("atmosphere timed out")?;
            let mut bytes = [0; 81 * 8];
            result.readback_into(read, &mut bytes)?;
            Ok(std::array::from_fn(|i| {
                std::array::from_fn(|c| {
                    let offset = 8 * i + 2 * c;
                    f16::from_le_bytes([bytes[offset], bytes[offset + 1]]).to_f32()
                })
            }))
        };

    use sashiko_environment::{Environment, Keyframe, RainBand, SECOND, Settings, Time};
    let band = |half_width_m, seconds| -> Result<_> {
        let env = Environment::new(
            Settings {
                rain_band: Some(RainBand {
                    origin: [0., 0.].into(),
                    velocity: [5., 0.].into(),
                    half_width_m,
                    extra_cover: 1.,
                }),
                ..Settings::default()
            },
            [Keyframe {
                at: 0,
                weather: Default::default(),
            }],
        )?;
        Ok(env
            .snapshot(Time {
                weather: seconds * SECOND,
                ..Default::default()
            })
            .front)
    };
    let clear = CloudLayer::new([50., 100.], 0., 0.2)?;
    let covered = render_layer(None, Some(air), Some(clear.with_front(band(5000., 0)?)))?;
    let passed = render_layer(None, Some(air), Some(clear.with_front(band(5000., 2000)?)))?;
    // The 2x2 cloud footprint for (4,0) looks through X = 7.14..14.29 m
    // in this slab. The reconstruction filter also sees neighbouring
    // footprints. All taps for the two corners lie outside [-12, 32] m.
    let narrow = band(22., 2)?;
    let centre = render_layer(None, Some(air), Some(clear.with_front(narrow)))?;
    let mut render =
        |distance, weather, clouds: bool| render_layer(distance, weather, clouds.then_some(layer));
    let sky = render(None, Some(air), false)?;
    assert_eq!(passed, sky);
    // Clear depth sees a blue sky. A close surface must hide the entire slab.
    assert!(sky[4][2] > sky[4][0]);
    let overcast = render(None, Some(air), true)?;
    assert_ne!(centre[4], sky[4]);
    assert_ne!(centre[4], overcast[4]);
    assert_eq!(centre[0], sky[0]);
    assert_eq!(centre[8], sky[8]);
    assert!((covered[4][0] - overcast[4][0]).abs() < 0.01 * overcast[4][0]);
    assert_ne!(sky[4], overcast[4]);
    // Odd dimensions retain the corner sample, while the bottom row looks
    // away from the layer. No cloud contribution can leak below the horizon.
    assert_ne!(sky[8], overcast[8]);
    assert_eq!(sky[72..], overcast[72..]);
    let near = render(Some(10.), Some(air), false)?;
    assert_eq!(near, render(Some(10.), Some(air), true)?);
    // The previous artist fade removed all fog by 620 m. A horizontal
    // sight line must instead approach the sky at the same elevation.
    let mut previous = near[40];
    for z in [460., 620., 1600.] {
        let pixel = render(Some(z), Some(air), false)?[40];
        for c in 0..3 {
            assert!(pixel[c] > previous[c] && pixel[c] <= sky[40][c]);
        }
        previous = pixel;
    }
    for (distant, horizon) in previous.into_iter().zip(sky[40]) {
        assert!((distant - horizon).abs() < 0.02 * horizon);
    }
    assert_eq!(render(None, None, false)?, [[0.; 3]; 81]);
    crate::validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan and the requested validation layers"]
fn vulkan_atmosphere() -> Result<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12 and the requested validation layers"]
fn d3d12_atmosphere() -> Result<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
