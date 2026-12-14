//! Host-owned temporal history, including a partial compute workgroup.
use sashiko_renderer::passes::temporal::TemporalResolve;
use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{GraphError, GraphPool, ImageDesc},
};
use std::num::NonZeroUsize;

const SIZE: ImageDesc = ImageDesc::rgba16_float(9, 5);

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
    let history = graph.image("previous", SIZE)?;
    let bad = graph.image("wrong size", ImageDesc::rgba16_float(8, 5))?;
    assert!(
        resolve
            .record(&mut graph, scene, motion, history, history, None)
            .is_err()
    );
    assert!(
        resolve
            .record(&mut graph, scene, motion, history, bad, None)
            .is_err()
    );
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
    // constant and must reject the stale highlight through neighbourhood clipping.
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
            10.,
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
            8 => input + (2. - input) * 0.875,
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
        resolve.reserve(&mut prep)?;
        resolve.reserve(&mut prep)?;
        let mut runtime = Runtime::new(config, Default::default(), prep.working_set())?;
        let mut pool = GraphPool::new(Default::default(), 1)?;
        let mut graph = pool.begin()?;
        let scene = upload(&mut graph, "scene", |x, y| fixture(x, y)[0])?;
        let motion = upload(&mut graph, "motion", |x, y| fixture(x, y)[1])?;
        let history = upload(&mut graph, "previous", |x, y| fixture(x, y)[2])?;
        let output = graph.image("resolved", SIZE)?;
        resolve.record(&mut graph, scene, motion, history, output, None)?;
        let capture = graph.readback_image("capture", output)?;
        // Re-use the exact first result in the graph. With matching depth and
        // no motion, a second sample of the same scene moves 1/8 closer to it.
        let still = upload(&mut graph, "stationary motion", |_, _| [0., 0., 4., 4.])?;
        let next = graph.image("next resolve", SIZE)?;
        resolve.record(&mut graph, scene, still, output, next, None)?;
        let next_capture = graph.readback_image("next capture", next)?;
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
            let mut expected = reference(i % 9, i / 9);
            expected[0] += (fixture(i % 9, i / 9)[0][0] - expected[0]) * 0.125;
            assert_eq!(actual, expected, "second resolve pixel {i}");
        }
        drop(done);
        check_jitter(&mut runtime, &mut pool, &resolve)?;
        super::validation::check_validation(runtime)
    }

    fn check_jitter(
        runtime: &mut Runtime,
        pool: &mut GraphPool,
        resolve: &TemporalResolve,
    ) -> Result<(), Box<dyn Error>> {
        let mut data = [0; 45 * 8];
        // A linear ramp sampled at the shifted raster positions must recover
        // the same pixel centres across the entire cycle, including wraparound.
        let shifts = [
            (-0.125, -0.375),
            (0.375, -0.125),
            (-0.375, 0.125),
            (0.125, 0.375),
        ];
        for (frame, (jx, jy)) in shifts.into_iter().enumerate() {
            let (px, py) = shifts[(frame + 3) % 4];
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
            let output = graph.image("stable result", SIZE)?;
            resolve.record(
                &mut graph,
                scene,
                motion,
                history,
                output,
                Some(frame as u64),
            )?;
            let capture = graph.readback_image("ramp", output)?;
            let submitted = runtime.submit(&graph.compile()?)?;
            let mut done = runtime
                .wait_for_frame(submitted.id(), Duration::from_secs(30))?
                .ok_or("jitter resolve timed out")?;
            done.readback_into(capture, &mut data)?;
            for y in 1..4 {
                for x in 1..8 {
                    let actual = decode(&data.as_chunks::<8>().0[y * 9 + x]);
                    let (dx, dy, depth) = match (x, y) {
                        (7, 1) => (-0.5, 0.25, 2.),
                        (5.., _) => (0.5, -0.25, 4.),
                        _ => (0., 0., 4.),
                    };
                    let expected = [
                        x as f32 + 1. + 0.875 * dx,
                        y as f32 + 1. + 0.875 * dy,
                        0.,
                        depth,
                    ];
                    assert_eq!(actual, expected, "phase {frame} pixel ({x}, {y})");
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
