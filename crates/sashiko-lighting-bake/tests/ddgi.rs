#![cfg(feature = "vulkan")]

use sashiko_renderer::{
    core::{
        graph::{Binding, BindingResource, BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{ATLAS_BYTES, FixedDdgi, RAY_BYTES},
};
use std::{error::Error, time::Duration};

#[test]
#[ignore = "requires Vulkan Ray Query and effective Core/SyncVal"]
fn constant_radiance_moments_and_history() -> Result<(), Box<dyn Error>> {
    let prepared = sashiko_lighting_bake::prepare_opaque_ray_query_scene(
        &[[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]],
        Default::default(),
        ValidationMode::Required,
    )?;
    let (mut rt, scene) = (prepared.runtime, prepared.scene);
    let monitor = rt.validation_monitor();
    let volume = FixedDdgi::new(scene, 1)?;
    let graph = GraphCapacity {
        upload_bytes: (RAY_BYTES + ATLAS_BYTES + 16) as usize,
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
    let rays = rt.create_buffer("rays", BufferDesc { size: RAY_BYTES })?;
    let atlas = rt.create_buffer("history", BufferDesc { size: ATLAS_BYTES })?;
    let frame = rt.create_buffer("frame", BufferDesc { size: 16 })?;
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
                0.,
                radiance,
                radiance,
                radiance,
                0.,
            ] {
                one_probe.extend(word.to_le_bytes());
            }
        }
        let mut g = pool.begin()?;
        let r = g.import_buffer("r", &rt.refresh_buffer(rays.key())?)?;
        let a = g.import_buffer("a", &rt.refresh_buffer(atlas.key())?)?;
        let f = g.import_buffer("f", &rt.refresh_buffer(frame.key())?)?;
        if step == 0 {
            g.upload_buffer("reset", a, 0, &vec![0; ATLAS_BYTES as usize])?;
        }
        g.upload_buffer("rays", r, 0, &one_probe.repeat(512))?;
        g.upload_buffer(
            "index",
            f,
            0,
            [frame_number, 0, 0, 0].map(u32::to_le_bytes).as_flattened(),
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
                buffer(0, r, RAY_BYTES),
                buffer(1, a, ATLAS_BYTES),
                buffer(2, f, 16),
            ],
        )?;
        g.export_buffer(a)?;
        let read = g.readback_buffer("one complete probe", a, 0, 54 * 48)?;
        let mut result = rt
            .submit(&g.compile()?)?
            .wait(Duration::from_secs(60))?
            .ok_or("test timeout")?;
        let mut bytes = [0; 54 * 48];
        result.readback_into(read, &mut bytes)?;
        for texel in bytes.as_chunks::<48>().0 {
            let data = texel
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(f32::from_le_bytes)
                .collect::<Vec<_>>();
            for channel in [0, 1, 2, 4, 5, 6] {
                assert!((data[channel] - expected).abs() < 1e-4);
            }
            assert!((data[8] - 3.).abs() < 1e-4 && (data[9] - 9.).abs() < 1e-4);
            assert_eq!(data[10], f32::from(valid));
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
