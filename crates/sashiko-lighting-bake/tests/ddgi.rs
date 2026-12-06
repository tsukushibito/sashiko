#![cfg(feature = "vulkan")]

use sashiko_renderer::{
    core::{
        graph::{Binding, BindingResource, BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{DdgiPlacement, DdgiVolume, FRAME_BYTES, PreparedDdgi},
};
use std::{error::Error, time::Duration};

#[test]
#[ignore = "requires Vulkan Ray Query and effective Core/SyncVal"]
fn constant_radiance_moments_and_history() -> Result<(), Box<dyn Error>> {
    let triangles = [[[-0.85, 0., -1.], [-0.85, 0.06, -1.], [-0.85, 0.025, -0.94]]];
    let prepared = sashiko_lighting_bake::prepare_opaque_ray_query_scene(
        // Dispatch the integration and lookup stages with synthetic ray records.
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let (mut rt, scene) = (prepared.runtime, prepared.scene);
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-1., 0., -1.], [1., 2., 1.], [2; 3])?;
    let volume = PreparedDdgi::new(scene, &DdgiPlacement::fixed(grid, &triangles)?, 1)?;
    let graph = GraphCapacity {
        upload_bytes: (grid.ray_bytes() + grid.atlas_bytes() + FRAME_BYTES + 2048) as usize,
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
    let receivers = rt.create_buffer("known receivers", BufferDesc { size: 2048 })?;
    let values = rt.create_buffer("gather result", BufferDesc { size: 2048 })?;
    // Independently evaluate the SDK's encoded-space hysteresis. Fixed rays
    // use deliberately different radiance and distance to detect accidental blending.
    let mut expected = 0.0f32;
    for (step, (frame_number, radiance, front)) in [
        (0u32, 2f32, true),
        (1, 4., true),
        (2, 0., false),
        (3, 5., true),
        (0, 7., true),
    ]
    .into_iter()
    .enumerate()
    {
        let enabled = step != 3;
        if frame_number == 0 {
            expected = 0.;
        }
        if enabled {
            let target = (radiance * 0.5).powf(0.2);
            let keep: f32 = if expected == 0. { 0. } else { 0.97 };
            let keep = if expected - target > 0.25 {
                (keep - 0.75).max(0.)
            } else {
                keep
            };
            let delta = target - expected;
            let change = (1. - keep) * delta * if delta > 0.1 { 0.25 } else { 1. };
            expected += if delta < 0. {
                -change.abs().max(1. / 1024.).min(-delta)
            } else {
                change
            };
        }
        let mut one_probe = Vec::new();
        for index in 0..256 {
            let (ray, count) = if index < 32 {
                (index, 32)
            } else {
                (index - 32, 224)
            };
            let distance = if index >= 32 {
                0.2
            } else if front {
                0.1
            } else {
                -0.02
            };
            let radiance = if index < 32 { 777. } else { radiance };
            let z = 1. - 2. * (ray as f32 + 0.5) / count as f32;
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
        g.upload_buffer("rays", r, 0, &one_probe.repeat(8))?;
        let mut snapshot = [0u32; FRAME_BYTES as usize / 4];
        snapshot[0] = frame_number;
        snapshot[4..8].copy_from_slice(&[-0.9f32, 0.1, -0.9, 0.1].map(f32::to_bits));
        snapshot[8..12].copy_from_slice(&[1.8f32, 1.8, 1.8, 4.].map(f32::to_bits));
        snapshot[12..15].fill(2);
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
        let receivers = g.import_buffer("known receivers", &rt.refresh_buffer(receivers.key())?)?;
        let values = g.import_buffer("gather result", &rt.refresh_buffer(values.key())?)?;
        let receiver = [-0.83f32, 0.16, -0.83, 0., 0., 1., 0., 0.];
        g.upload_buffer(
            "positions",
            receivers,
            0,
            &receiver.map(f32::to_le_bytes).as_flattened().repeat(64),
        )?;
        g.dispatch(
            "sample uniform field",
            &volume.programs()[2],
            &[
                buffer(0, a, grid.atlas_bytes()),
                buffer(1, f, FRAME_BYTES),
                buffer(2, receivers, 2048),
                buffer(3, values, 2048),
            ],
        )?;
        let sample = g.readback_buffer("linear E/pi", values, 0, 16)?;
        g.export_buffer(a)?;
        let read = g.readback_buffer("one complete probe", a, 0, 321 * 16)?;
        let mut result = rt
            .submit(&g.compile()?)?
            .wait(Duration::from_secs(60))?
            .ok_or("test timeout")?;
        let mut sample_bytes = [0; 16];
        result.readback_into(sample, &mut sample_bytes)?;
        let e_over_pi = f32::from_le_bytes(sample_bytes[..4].try_into()?);
        assert!(
            (e_over_pi
                - if front && enabled {
                    2. * expected.powi(5)
                } else {
                    0.
                })
            .abs()
                < 1e-4
        );
        let mut bytes = [0; 321 * 16];
        result.readback_into(read, &mut bytes)?;
        for (index, texel) in bytes.as_chunks::<16>().0.iter().enumerate() {
            let value = texel.as_chunks::<4>().0;
            let f = |i: usize| f32::from_le_bytes(value[i]);
            if index < 64 {
                for c in 0..3 {
                    assert!(
                        (f(c) - expected).abs() < 1e-4,
                        "step {step} texel {index}: {} vs {expected}",
                        f(c)
                    );
                }
            } else if index < 320 {
                assert!((f(0) - 0.1).abs() < 1e-4 && (f(1) - 0.02).abs() < 1e-4);
            } else {
                assert_eq!(
                    f(3),
                    if !front {
                        -1.
                    } else if enabled {
                        1.
                    } else {
                        0.
                    }
                );
            }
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
