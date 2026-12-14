//! Host-owned temporal history, including a partial compute workgroup.
use sashiko_renderer::passes::temporal::{TemporalHistory, TemporalInput, TemporalResolve};
use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{GraphError, GraphPool, ImageDesc},
};
use std::num::NonZeroUsize;

const SIZE: ImageDesc = ImageDesc::rgba16_float(9, 5);
const STATS: ImageDesc = ImageDesc::rgba8(9, 5);

#[test]
fn temporal_history_cannot_alias_or_resize_in_place() -> Result<(), GraphError> {
    let resolve = TemporalResolve::metadata();
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    resolve.reserve(&mut prep)?;
    assert_eq!(prep.graph_requirements().compute_dispatches, 1);
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let mut graph = pool.begin()?;
    let scene = graph.image("scene", SIZE)?;
    let motion = graph.image("motion", SIZE)?;
    let old = TemporalHistory {
        color: graph.image("previous", SIZE)?,
        statistics: graph.image("prior statistics", STATS)?,
    };
    let bad = graph.image("wrong size", ImageDesc::rgba16_float(8, 5))?;
    let stats = graph.image("next statistics", STATS)?;
    for destination in [
        old,
        TemporalHistory {
            color: bad,
            statistics: stats,
        },
        TemporalHistory {
            color: motion,
            statistics: stats,
        },
        TemporalHistory {
            color: old.color,
            statistics: bad,
        },
    ] {
        assert!(
            resolve
                .record(
                    &mut graph,
                    TemporalInput {
                        scene,
                        motion,
                        reactive: None,
                        previous: Some(old),
                        destination,
                        jitter_frame: None,
                    }
                )
                .is_err()
        );
    }
    Ok(())
}

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "../examples/support/validation.rs"]
mod validation;

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
mod native {
    use super::*;
    use half::f16;
    use sashiko_renderer::passes::temporal::MODULE;
    use sashiko_renderer_core::{
        graph::{Graph, ImageHandle},
        runtime::{Runtime, RuntimeConfig},
    };
    use std::{error::Error, path::PathBuf, time::Duration};

    // Alternating current intensities keep the local range [0, 2]. Green is
    // constant and must reject the stale highlight in the final column.
    fn fixture(x: usize, y: usize) -> [[f32; 4]; 3] {
        let mut motion = [0., 0., 3., 4.];
        match x {
            0 => motion[0] = -1., // Outside the history.
            1 => motion[2] = 0.,  // Cut.
            2 => motion[2] = 7.,  // Disocclusion.
            3 => motion[0] = 1.,  // Reproject to a new column.
            4 => motion[0] = 0.5, // Only half of the footprint has matching depth.
            6 => motion[1] = 0.5,
            7 => motion[0] = -0.5,
            _ => {}
        }
        let scene = [
            if (x + y).is_multiple_of(2) { 2. } else { 0. },
            0.25,
            0.,
            1.,
        ];
        let history = [
            if x == 8 { 8. } else { (x + y) as f32 * 0.125 },
            if x == 8 { 10. } else { 0.25 },
            0.,
            if x == 5 { 8. } else { 3. },
        ];
        [scene, motion, history]
    }

    // Scalar reference in pixel coordinates. Use explicit expected taps for this
    // pattern so the comparison is independent of the shader's gather code.
    fn reference(x: usize, y: usize) -> [f32; 4] {
        let input = fixture(x, y)[0][0];
        let prior = |i, j| fixture(i, j)[2][0];
        let red = match x {
            3 => input + (prior(4, y) - input) * 0.875,
            4 => input + (prior(4, y) - input) * 0.4375,
            6 if y < 4 => input + ((prior(6, y) + prior(6, y + 1)) * 0.5 - input) * 0.875,
            7 => input + ((prior(6, y) + prior(7, y)) * 0.5 - input) * 0.875,
            _ => input,
        };
        [red, 0.25, 0., 4.]
    }

    fn upload(
        graph: &mut Graph,
        name: &str,
        pixel: impl Fn(usize, usize) -> [f32; 4],
    ) -> Result<ImageHandle, GraphError> {
        let input = graph.image(name, SIZE)?;
        let bytes: Vec<_> = (0..45)
            .flat_map(|i| pixel(i % 9, i / 9))
            .flat_map(|v| f16::from_f32(v).to_le_bytes())
            .collect();
        graph.upload_image(name, input, &bytes)?;
        Ok(input)
    }

    fn previous(graph: &mut Graph, color: ImageHandle) -> Result<TemporalHistory, GraphError> {
        let statistics = graph.image("statistics", STATS)?;
        // Seven accumulated samples. No flicker or depth spread.
        graph.upload_image("statistics", statistics, &[56, 128, 0, 0].repeat(45))?;
        Ok(TemporalHistory { color, statistics })
    }

    fn target(graph: &mut Graph) -> Result<TemporalHistory, GraphError> {
        Ok(TemporalHistory {
            color: graph.image("color", SIZE)?,
            statistics: graph.image("sample statistics", STATS)?,
        })
    }

    fn decode(pixel: &[u8; 8]) -> [f32; 4] {
        std::array::from_fn(|j| f16::from_le_bytes([pixel[2 * j], pixel[2 * j + 1]]).to_f32())
    }

    fn check(config: RuntimeConfig) -> Result<(), Box<dyn Error>> {
        let format = config.shader_format();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("standard-shaders")
            .join(format.asset_directory())
            .join(format!("{MODULE}.{}", format.extension()));
        let resolve = TemporalResolve::import(format, &std::fs::read(path)?)?;
        let mut prep = Preparation::new(NonZeroUsize::MIN);
        prep.reserve_image(SIZE, 6)?;
        prep.reserve_image(STATS, 4)?;
        resolve.reserve(&mut prep)?;
        resolve.reserve(&mut prep)?;
        let mut runtime = Runtime::new(config, Default::default(), prep.working_set())?;
        let mut pool = GraphPool::new(Default::default(), 1)?;
        let mut graph = pool.begin()?;
        let scene = upload(&mut graph, "scene", |x, y| fixture(x, y)[0])?;
        let motion = upload(&mut graph, "motion", |x, y| fixture(x, y)[1])?;
        let history = upload(&mut graph, "previous", |x, y| fixture(x, y)[2])?;
        let previous = Some(previous(&mut graph, history)?);
        let output = target(&mut graph)?;
        resolve.record(
            &mut graph,
            TemporalInput {
                scene,
                motion,
                reactive: None,
                previous,
                destination: output,
                jitter_frame: None,
            },
        )?;
        let capture = graph.readback_image("capture", output.color)?;
        // The second sample must converge toward this frame. Reactivity
        // forces full rejection even with matching depth and valid motion.
        let still = upload(&mut graph, "stationary motion", |_, _| [0., 0., 4., 4.])?;
        let next = target(&mut graph)?;
        let mask = graph.image("reactive", STATS)?;
        let mut mask_bytes = [0; 45 * 4];
        for y in 0..5 {
            mask_bytes[(y * 9 + 3) * 4] = 255;
        }
        graph.upload_image("reactive", mask, &mask_bytes)?;
        resolve.record(
            &mut graph,
            TemporalInput {
                scene,
                motion: still,
                reactive: Some(mask),
                previous: Some(output),
                destination: next,
                jitter_frame: None,
            },
        )?;
        let next_capture = graph.readback_image("next capture", next.color)?;
        let submitted = runtime.submit(&graph.compile()?)?;
        let mut done = runtime
            .wait_for_frame(submitted.id(), Duration::from_secs(30))?
            .ok_or("resolve timed out")?;
        let mut data = [0; 45 * 8];
        done.readback_into(capture, &mut data)?;
        for (i, pixel) in data.as_chunks::<8>().0.iter().enumerate() {
            let actual = decode(pixel);
            assert_eq!(actual, reference(i % 9, i / 9), "pixel {i}");
        }
        done.readback_into(next_capture, &mut data)?;
        for (i, pixel) in data.as_chunks::<8>().0.iter().enumerate() {
            let actual = decode(pixel);
            let first = reference(i % 9, i / 9);
            let current = fixture(i % 9, i / 9)[0][0];
            assert_eq!(actual[1..], first[1..]);
            if i % 9 == 3 || first[0] == current {
                assert_eq!(actual[0], current);
            } else {
                assert!((actual[0] - current).abs() < (first[0] - current).abs());
                assert!((actual[0] - first[0]).abs() < (first[0] - current).abs());
            }
        }
        drop(done);
        check_jitter(&mut runtime, &mut pool, &resolve)?;
        check_coverage(&mut runtime, &mut pool, &resolve)?;
        super::validation::check_validation(runtime)
    }

    // Alternate a subpixel blade between two adjacent pixels. A single
    // nearest-Z test loses the surface at the left edge on every other frame.
    // Switch exposure as well, then uncover the surface and change lighting.
    fn check_coverage(
        runtime: &mut Runtime,
        pool: &mut GraphPool,
        resolve: &TemporalResolve,
    ) -> Result<(), Box<dyn Error>> {
        use sashiko_renderer::passes::temporal::jitter;
        use sashiko_renderer_core::graph::ImportImage;
        let mut feedback: Option<(ImportImage, ImportImage)> = None;
        let mut last = 0.;
        for frame in 0u64..36 {
            let mut graph = pool.begin()?;
            let [x, y] = jitter(frame);
            let [px, py] = jitter(frame.wrapping_sub(1));
            let blade = |i: usize| frame < 32 && i == 4 + (frame % 2) as usize;
            let exposure = if frame == 0 {
                1.
            } else if frame % 2 != 0 {
                2.
            } else {
                0.5
            };
            let scale = if frame % 2 != 0 { 2. } else { 1. };
            let scene = upload(&mut graph, "coverage", |i, _| {
                let value = if frame == 33 {
                    32.
                } else if blade(i) {
                    0.875
                } else {
                    0.125
                };
                [value * scale, 0., 0., exposure]
            })?;
            let motion = upload(&mut graph, "coverage motion", |i, _| {
                let depth = if blade(i) { 3. } else { 15. };
                [px - x, py - y, depth, depth]
            })?;
            let previous = if let Some((a, b)) = &feedback {
                Some(TemporalHistory {
                    color: graph.import_image("last color", a)?,
                    statistics: graph.import_image("last statistics", b)?,
                })
            } else {
                None
            };
            let destination = target(&mut graph)?;
            resolve.record(
                &mut graph,
                TemporalInput {
                    scene,
                    motion,
                    reactive: None,
                    previous,
                    destination,
                    jitter_frame: Some(frame),
                },
            )?;
            graph.export_image(destination.color)?;
            graph.export_image(destination.statistics)?;
            let cap = graph.readback_image("resolved coverage", destination.color)?;
            let submitted = runtime.submit(&graph.compile()?)?;
            let next = (
                submitted.export_image(destination.color)?,
                submitted.export_image(destination.statistics)?,
            );
            let mut result = runtime
                .wait_for_frame(submitted.id(), Duration::from_secs(30))?
                .ok_or("coverage timed out")?;
            let mut data = [0; 45 * 8];
            result.readback_into(cap, &mut data)?;
            drop(result);
            if let Some((a, b)) = feedback.replace(next) {
                runtime.delete(a.key())?;
                runtime.delete(b.key())?;
            }
            let samples = data.as_chunks::<8>().0;
            let red = decode(&samples[2 * 9 + 4])[0] / scale;
            if (16..32).contains(&frame) {
                assert!((0.3..0.7).contains(&red), "phase {frame}: {red}");
                assert!((red - last).abs() < 0.08, "phase {frame}: {last} -> {red}");
            }
            if frame >= 32 {
                let expected = if frame == 33 { 32. } else { 0.125 };
                assert_eq!(red, expected, "stale shading on frame {frame}");
            }
            last = red;
        }
        let (color, statistics) = feedback.unwrap();
        runtime.delete(color.key())?;
        runtime.delete(statistics.key())?;
        Ok(())
    }

    fn check_jitter(
        runtime: &mut Runtime,
        pool: &mut GraphPool,
        resolve: &TemporalResolve,
    ) -> Result<(), Box<dyn Error>> {
        let mut data = [0; 45 * 8];
        // A linear ramp sampled at the shifted raster positions must recover
        // the same pixel centres across the entire cycle, including wraparound.
        use sashiko_renderer::passes::temporal::jitter;
        for frame in 0u64..8 {
            let [jx, jy] = jitter(frame);
            let [px, py] = jitter(frame.wrapping_sub(1));
            let mut graph = pool.begin()?;
            let scene = upload(&mut graph, "shifted ramp", |x, y| {
                [x as f32 + 1. - jx, y as f32 + 1. - jy, 0., 1.]
            })?;
            let history = upload(&mut graph, "stable ramp", |x, y| {
                [x as f32 + 1., y as f32 + 1., 0., 4.]
            })?;
            let motion = upload(&mut graph, "shift and motion", |x, y| {
                // A closer surface crosses the two top corners. The right
                // edge must follow it, the left edge has invalid history.
                if y == 0 && (x == 0 || x == 8) {
                    return [px - jx - 0.5, py - jy + 0.25, 4., 2.];
                }
                let depth = match x {
                    1 => 0., // camera cut
                    2 => 8., // disocclusion
                    _ => 4.,
                };
                let (dx, dy) = if x >= 5 { (0.5, -0.25) } else { (0., 0.) };
                [px - jx + dx, py - jy + dy, depth, 4.]
            })?;
            let previous = Some(previous(&mut graph, history)?);
            let output = target(&mut graph)?;
            resolve.record(
                &mut graph,
                TemporalInput {
                    scene,
                    motion,
                    reactive: None,
                    previous,
                    destination: output,
                    jitter_frame: Some(frame),
                },
            )?;
            let capture = graph.readback_image("ramp", output.color)?;
            let submitted = runtime.submit(&graph.compile()?)?;
            let mut done = runtime
                .wait_for_frame(submitted.id(), Duration::from_secs(30))?
                .ok_or("jitter resolve timed out")?;
            done.readback_into(capture, &mut data)?;
            for y in 1..4 {
                for x in 1..8 {
                    let actual = decode(&data.as_chunks::<8>().0[y * 9 + x]);
                    let dx = actual[0] - (x as f32 + 1.);
                    let dy = actual[1] - (y as f32 + 1.);
                    match (x, y) {
                        (7, 1) => {
                            assert_eq!(actual[3], 2.);
                            assert!((-0.5..0.).contains(&dx) && (0.0..=0.25).contains(&dy));
                        }
                        (5.., _) => {
                            assert_eq!(actual[3], 4.);
                            assert!(
                                (0.0..=0.5).contains(&dx) && (-0.25..0.).contains(&dy),
                                "frame {frame}, ({x}, {y}): {dx}, {dy}"
                            );
                            assert!((dx + 2. * dy).abs() < 0.012);
                        }
                        _ => assert_eq!(
                            [dx, dy, actual[3]],
                            [0., 0., 4.],
                            "phase {frame} pixel ({x}, {y})"
                        ),
                    }
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "vulkan")]
    #[test]
    #[ignore = "requires real Vulkan and requested validation layers"]
    fn vulkan_resolve() -> Result<(), Box<dyn Error>> {
        check(RuntimeConfig::Vulkan(Default::default()))
    }
    #[cfg(all(windows, feature = "d3d12"))]
    #[test]
    #[ignore = "requires real D3D12 and requested validation layers"]
    fn d3d12_resolve() -> Result<(), Box<dyn Error>> {
        check(RuntimeConfig::D3D12(Default::default()))
    }
}
