use sashiko_renderer_pbr::{
    PipelineResult,
    core::{
        capacity::Preparation,
        graph::{BufferDesc, GraphCapacity, GraphPool},
        runtime::{Runtime, RuntimeConfig},
    },
    mesh::Mesh,
    passes::vt::{FeedbackDraw, FeedbackProgram, FeedbackRaster, FeedbackTarget},
    pbr::{Bounds, PbrVertex, Projection, Transform, ViewInput},
    view::IDENTITY,
};
use std::{num::NonZeroUsize, path::Path, time::Duration};

fn check(config: RuntimeConfig) -> PipelineResult<()> {
    let format = config.shader_format();
    let shaders = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("standard-shaders")
        .join(format.asset_directory());
    let program = FeedbackProgram::import(format, |name| -> PipelineResult<Vec<u8>> {
        Ok(std::fs::read(
            shaders.join(format!("{name}.{}", format.extension())),
        )?)
    })?;
    let mut raster = FeedbackRaster::new(program, [256, 256], 8, 1)?;
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    raster.prepare(&mut prep)?;
    for size in [192, 24, 32] {
        prep.reserve_buffer(BufferDesc { size }, 1)?;
    }
    let mut rt = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(GraphCapacity::default())?, 2)?;
    let camera = ViewInput::new(
        IDENTITY,
        [0., 0., -1.],
        [0., 0., 1.],
        [1., 2.],
        Projection::Orthographic,
    )?;
    for (odd, wide) in [(false, false), (true, false), (false, true)] {
        let mut reads = Vec::new();
        for secondary in [false, true] {
            let mut g = pool.begin()?;
            let mut vertices = vec![];
            for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                vertices.extend(
                    PbrVertex::new(
                        [u * 2. - 1., v * 2. - 1., 0.5],
                        [0., 0., -1.],
                        [1., 0., 0., 1.],
                        [u, v],
                    )?
                    .encode(),
                );
            }
            let vb = g.buffer("vertices", BufferDesc { size: 192 })?;
            let ib = g.buffer("indices", BufferDesc { size: 24 })?;
            g.upload_buffer("vertices", vb, 0, &vertices)?;
            g.upload_buffer(
                "indices",
                ib,
                0,
                [0u32, 1, 2, 2, 3, 0].map(u32::to_le_bytes).as_flattened(),
            )?;
            let mesh = Mesh {
                vertices: vb,
                indices: ib,
                first_index: 0,
                index_count: 6,
                vertex_stride: 48,
                bounds: Bounds::new([-1., -1., 0.], [1., 1., 1.])?,
            };
            let mut draw = FeedbackDraw::new(
                mesh,
                Transform::IDENTITY,
                FeedbackTarget::new(2034, [240; 2], 120, [true; 2])?,
            );
            if odd {
                // A full-resolution coordinate in the final partial page
                // remains under its own parent after the mip dimensions floor.
                draw.target = FeedbackTarget::new(2035, [481, 241], 120, [false; 2])?;
                draw.uv_transform = [0., 3., 0.9999, 1.];
            }
            if wide {
                // Highest owner and XY fields at mip 0, and the root at
                // mip 16. The two variants use the same unwrapped transform.
                draw.target = FeedbackTarget::new(
                    FeedbackTarget::MAX_OWNER,
                    [65536 * 120; 2],
                    120,
                    [false; 2],
                )?;
                draw.uv_transform = [0., 4., 1., 1.];
            }
            if secondary {
                let uv = g.buffer("surface", BufferDesc { size: 32 })?;
                g.upload_buffer(
                    "surface",
                    uv,
                    0,
                    [0.9f32; 8].map(f32::to_le_bytes).as_flattened(),
                )?;
                draw.uv = Some(uv);
            }
            let pass = raster.record(&mut g, camera, &[draw])?.unwrap();
            let receipt = rt.submit(&g.compile()?)?;
            reads.push((receipt.id(), pass, secondary));
        }
        for (id, pass, secondary) in reads {
            let mut complete = rt
                .wait_for_frame(id, Duration::from_secs(15))?
                .ok_or("feedback timeout")?;
            if odd || wide {
                let (owner, mip, expected) = match (wide, secondary) {
                    (true, true) => (FeedbackTarget::MAX_OWNER, 0, [65535; 2]),
                    (true, false) => (FeedbackTarget::MAX_OWNER, 16, [0; 2]),
                    (false, true) => (2035, 0, [4, 2]),
                    (false, false) => (2035, 1, [2, 1]),
                };
                let mut count = 0;
                for s in raster.read(&mut complete, pass)? {
                    assert_eq!((s.owner, s.mip, s.xy), (owner, mip, expected));
                    count += 1;
                }
                assert_eq!(count, 1024);
                continue;
            }
            let mut counts = [0; 4];
            for sample in raster.read(&mut complete, pass)? {
                assert_eq!((sample.owner, sample.mip), (2034, 0));
                counts[(sample.xy[1] * 2 + sample.xy[0]) as usize] += 1;
            }
            assert_eq!(counts, if secondary { [0, 0, 0, 1024] } else { [256; 4] });
        }
    }
    super::runtime::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU"]
fn vulkan_feedback() -> PipelineResult<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU"]
fn d3d12_feedback() -> PipelineResult<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
