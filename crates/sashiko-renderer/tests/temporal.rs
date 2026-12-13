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
            .record(&mut graph, scene, motion, history, history)
            .is_err()
    );
    assert!(
        resolve
            .record(&mut graph, scene, motion, history, bad)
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
    use sashiko_renderer_core::runtime::{Runtime, RuntimeConfig};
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
        let mut upload = |name, channel: usize| -> Result<_, GraphError> {
            let input = graph.image(name, SIZE)?;
            let data: Vec<_> = (0..45)
                .flat_map(|i| fixture(i % 9, i / 9)[channel])
                .flat_map(|v| f16::from_f32(v).to_le_bytes())
                .collect();
            graph.upload_image(name, input, &data)?;
            Ok(input)
        };
        let scene = upload("scene", 0)?;
        let motion = upload("motion", 1)?;
        let history = upload("previous", 2)?;
        let output = graph.image("resolved", SIZE)?;
        resolve.record(&mut graph, scene, motion, history, output)?;
        let capture = graph.readback_image("capture", output)?;
        // Re-use the exact first result in the graph. With matching depth and
        // no motion, a second sample of the same scene moves 1/8 closer to it.
        let still = graph.image("stationary motion", SIZE)?;
        let stationary = [0.0, 0.0, 4.0, 4.0].map(|v| f16::from_f32(v).to_le_bytes());
        graph.upload_image(
            "zero displacement",
            still,
            &stationary.as_flattened().repeat(45),
        )?;
        let next = graph.image("next resolve", SIZE)?;
        resolve.record(&mut graph, scene, still, output, next)?;
        let next_capture = graph.readback_image("next capture", next)?;
        let submitted = runtime.submit(&graph.compile()?)?;
        let mut done = runtime
            .wait_for_frame(submitted.id(), Duration::from_secs(30))?
            .ok_or("resolve timed out")?;
        let mut data = [0; 45 * 8];
        done.readback_into(capture, &mut data)?;
        for (i, pixel) in data.as_chunks::<8>().0.iter().enumerate() {
            let actual = std::array::from_fn(|j| {
                f16::from_le_bytes([pixel[2 * j], pixel[2 * j + 1]]).to_f32()
            });
            assert_eq!(actual, reference(i % 9, i / 9), "pixel {i}");
        }
        done.readback_into(next_capture, &mut data)?;
        for (i, pixel) in data.as_chunks::<8>().0.iter().enumerate() {
            let actual = std::array::from_fn(|j| {
                f16::from_le_bytes([pixel[2 * j], pixel[2 * j + 1]]).to_f32()
            });
            let mut expected = reference(i % 9, i / 9);
            expected[0] += (fixture(i % 9, i / 9)[0][0] - expected[0]) * 0.125;
            assert_eq!(actual, expected, "second resolve pixel {i}");
        }
        drop(done);
        super::validation::check_validation(runtime)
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
