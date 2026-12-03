#![cfg(feature = "vulkan")]

use sashiko_renderer::{
    core::{
        graph::{Binding, BindingResource, BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{DdgiVolume, FRAME_BYTES, PreparedDdgi},
};
use std::{error::Error, time::Duration};

#[test]
#[ignore = "requires Vulkan Ray Query and effective Core/SyncVal"]
fn constant_radiance_moments_and_history() -> Result<(), Box<dyn Error>> {
    let prepared = sashiko_lighting_bake::prepare_opaque_ray_query_scene(
        // A small wall intersects only the first probe's +X bin centre.
        &[[[-0.85, 0., -1.], [-0.85, 0.06, -1.], [-0.85, 0.025, -0.94]]],
        Default::default(),
        ValidationMode::Required,
    )?;
    let (mut rt, scene) = (prepared.runtime, prepared.scene);
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-1., 0., -1.], [1., 2., 1.], [8; 3])?;
    let volume = PreparedDdgi::new(scene, grid, 1)?;
    let graph = GraphCapacity {
        upload_bytes: (grid.ray_bytes() + grid.atlas_bytes() + FRAME_BYTES) as usize,
        ..Default::default()
    };
    rt.prepare_working_set(
        FrameCapacity {
            graph,
            ..Default::default()
        },
        &[],
    )?;
    rt.prepare_compute_programs(volume.programs())?;
    let mut pool = GraphPool::new(graph, 4)?;
    let rays = rt.create_buffer(
        "rays",
        BufferDesc {
            size: grid.ray_bytes(),
        },
    )?;
    let atlas = rt.create_buffer(
        "history",
        BufferDesc {
            size: grid.atlas_bytes(),
        },
    )?;
    let frame = rt.create_buffer("frame", BufferDesc { size: FRAME_BYTES })?;
    // CPU oracle: E/pi = L for constant incident radiance. A known distance
    // gives (d,d²); an inside probe is invalid and must discard old history.
    for (step, (frame_number, radiance, distance, expected, valid)) in [
        (0u32, 2f32, 3f32, 2f32, true),
        (1, 4., 3., 2.2, true),
        (2, 1., -3., 1., false),
        (3, 5., 3., 5., true),
        (0, 7., 3., 7., true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut one_probe = Vec::new();
        for ray in 0..64 {
            let z = 1. - 2. * (ray as f32 + 0.5) / 64.;
            let angle = ray as f32 * 2.3999631;
            let r = (1. - z * z).sqrt();
            for word in [
                r * angle.cos(),
                r * angle.sin(),
                z,
                distance,
                radiance,
                radiance,
                radiance,
                1.,
            ] {
                one_probe.extend(word.to_le_bytes());
            }
        }
        let mut g = pool.begin()?;
        let r = g.import_buffer("r", &rt.refresh_buffer(rays.key())?)?;
        let a = g.import_buffer("a", &rt.refresh_buffer(atlas.key())?)?;
        let f = g.import_buffer("f", &rt.refresh_buffer(frame.key())?)?;
        if step == 0 {
            g.upload_buffer("reset", a, 0, &vec![0; grid.atlas_bytes() as usize])?;
        }
        g.upload_buffer("rays", r, 0, &one_probe.repeat(512))?;
        let mut snapshot = [0u32; FRAME_BYTES as usize / 4];
        snapshot[0] = frame_number;
        snapshot[4..8].copy_from_slice(&[-0.975f32, 0.025, -0.975, 0.025].map(f32::to_bits));
        let spacing = 1.95f32 / 7.;
        snapshot[8..12].copy_from_slice(&[spacing, spacing, spacing, 4.].map(f32::to_bits));
        snapshot[12..15].fill(8);
        g.upload_buffer(
            "snapshot",
            f,
            0,
            snapshot.map(u32::to_le_bytes).as_flattened(),
        )?;
        let buffer = |binding, buffer, size| Binding {
            group: 0,
            binding,
            resource: BindingResource::Buffer {
                buffer,
                size,
                offset: 0,
            },
        };
        g.dispatch(
            "integrate",
            &volume.programs()[1],
            &[
                buffer(0, r, grid.ray_bytes()),
                buffer(1, a, grid.atlas_bytes()),
                buffer(2, f, FRAME_BYTES),
            ],
        )?;
        g.export_buffer(a)?;
        let read = g.readback_buffer("one complete probe", a, 0, 54 * 32)?;
        let mut result = rt
            .submit(&g.compile()?)?
            .wait(Duration::from_secs(60))?
            .ok_or("test timeout")?;
        let mut bytes = [0; 54 * 32];
        result.readback_into(read, &mut bytes)?;
        for (bin, texel) in bytes.as_chunks::<32>().0.iter().enumerate() {
            let data = texel
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(f32::from_le_bytes)
                .collect::<Vec<_>>();
            for channel in [0, 1, 2] {
                assert!((data[channel] - expected).abs() < 1e-4);
            }
            let depth = if bin == 4 { 0.125 } else { 3. };
            assert!((data[4] - depth).abs() < 1e-4 && (data[5] - depth * depth).abs() < 1e-4);
            assert_eq!(data[6], f32::from(valid));
        }
    }
    drop(volume);
    drop(rt);
    let report = monitor.report();
    assert!(
        report.is_clean()
            && report.core_validation == Some(true)
            && report.synchronization_validation == Some(true),
        "{report:?}"
    );
    Ok(())
}
