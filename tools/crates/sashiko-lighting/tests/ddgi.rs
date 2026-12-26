#![cfg(feature = "vulkan")]

use sashiko_renderer_pbr::{
    core::{
        graph::{Binding, BindingResource, BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{DdgiPass, DdgiPlacement, DdgiVolume, FRAME_BYTES, PreparedDdgi},
};
use std::{error::Error, time::Duration};

#[test]
#[ignore = "requires Vulkan Ray Query and effective Core/SyncVal"]
fn constant_radiance_moments_and_history() -> Result<(), Box<dyn Error>> {
    let triangles = [[[-0.85, 0., -1.], [-0.85, 0.06, -1.], [-0.85, 0.025, -0.94]]];
    let prepared = sashiko_lighting::prepare_opaque_ray_query_scene(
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
            volume.program(DdgiPass::Integrate).unwrap(),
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
            volume.program(DdgiPass::Sample).unwrap(),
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

/// Two dispatches share one pipeline while their instance counts, transforms
/// and TLAS handles differ. Verify every receiver against a known shadow.
#[test]
#[ignore = "requires Vulkan Ray Query and effective Core/SyncVal"]
fn same_graph_captures_each_instance_scene() -> Result<(), Box<dyn Error>> {
    use sashiko_lighting::{OpaqueInstance, OpaqueInstanceScenes};
    use sashiko_renderer_pbr::core::vulkan::VulkanRuntime;
    let mut rt = VulkanRuntime::try_new_ray_query(Default::default(), ValidationMode::Required)?
        .ok_or("no Vulkan ray query")?;
    let monitor = rt.validation_monitor();
    let mesh = [[[-0.3, 1., -0.3], [0., 1., 0.3], [0.3, 1., -0.3]]];
    let grid = DdgiVolume::new([-1., 0., -1.], [65., 2., 1.], [2; 3])?;
    let mut scenes = OpaqueInstanceScenes::new(&rt, &[&mesh], 64, 2)?;
    let mut instances: Vec<_> = (0..32)
        .map(|x| OpaqueInstance {
            mesh: 0,
            translation: [x as f32, 0., 0.],
        })
        .collect();
    let (first, _) = scenes.build_and_wait(0, &instances)?;
    let mut volume = PreparedDdgi::new(first, &DdgiPlacement::fixed(grid, &mesh)?, 1)?;
    for instance in &mut instances {
        instance.translation[2] = 1.;
    }
    instances.extend((32..64).map(|x| OpaqueInstance {
        mesh: 0,
        translation: [x as f32, 0., 0.],
    }));
    let (second, _) = scenes.build_and_wait(1, &instances)?;
    let graph = GraphCapacity {
        upload_bytes: grid.atlas_bytes() as usize + FRAME_BYTES as usize + 2048,
        ..Default::default()
    };
    let classes = [(grid.atlas_bytes(), 1), (FRAME_BYTES, 1), (2048, 2)].map(|(size, count)| {
        sashiko_renderer_pbr::core::vulkan::ResourceClass::Buffer {
            desc: BufferDesc { size },
            count,
        }
    });
    rt.prepare_working_set(
        FrameCapacity {
            graph,
            ..Default::default()
        },
        &classes,
    )?;
    rt.prepare_compute_programs(std::slice::from_ref(
        volume.program(DdgiPass::Sample).unwrap(),
    ))?;
    let mut pool = GraphPool::new(graph, 1)?;
    let mut g = pool.begin()?;
    let mut create = |name, size| g.buffer(name, BufferDesc { size });
    let atlas = create("atlas", grid.atlas_bytes())?;
    let frame = create("sun", FRAME_BYTES)?;
    let points = create("receivers", 2048)?;
    let output = create("samples", 2048)?;
    g.upload_buffer(
        "zero history",
        atlas,
        0,
        &vec![0; grid.atlas_bytes() as usize],
    )?;
    let mut snapshot = [0u32; FRAME_BYTES as usize / 4];
    snapshot[4..8].copy_from_slice(&[-1f32, 0., -1., 0.1].map(f32::to_bits));
    snapshot[8..12].copy_from_slice(&[66f32, 2., 2., 100.].map(f32::to_bits));
    snapshot[12..15].fill(2);
    snapshot[149] = 1f32.to_bits(); // sun direction +Y
    snapshot[152..155].fill(std::f32::consts::PI.to_bits());
    g.upload_buffer(
        "sunlight",
        frame,
        0,
        snapshot.map(u32::to_le_bytes).as_flattened(),
    )?;
    let receivers: Vec<_> = (0..64)
        .flat_map(|x| [x as f32, 0., 0., 0., 0., 1., 0., 0.])
        .flat_map(f32::to_le_bytes)
        .collect();
    g.upload_buffer("positions", points, 0, &receivers)?;
    let bindings = [
        (atlas, grid.atlas_bytes()),
        (frame, FRAME_BYTES),
        (points, 2048),
        (output, 2048),
    ];
    let bindings: [Binding; 4] = std::array::from_fn(|i| Binding {
        group: 0,
        binding: i as u32,
        resource: BindingResource::Buffer {
            buffer: bindings[i].0,
            offset: 0,
            size: bindings[i].1,
        },
    });
    g.dispatch(
        "before",
        volume.program(DdgiPass::Sample).unwrap(),
        &bindings,
    )?;
    let before = g.readback_buffer("old shadows", output, 0, 2048)?;
    volume.set_scene(&second)?;
    assert!(scenes.build_and_wait(0, &[]).is_err()); // first dispatch still owns it
    g.dispatch(
        "after",
        volume.program(DdgiPass::Sample).unwrap(),
        &bindings,
    )?;
    let after = g.readback_buffer("new shadows", output, 0, 2048)?;
    let plan = g.compile()?;
    let mut submission = rt.submit(&plan)?;
    drop(plan);
    let mut result = submission
        .wait(Duration::from_secs(60))?
        .ok_or("GPU timeout")?;
    drop(submission);
    for (key, old) in [(before, true), (after, false)] {
        let mut data = [0; 2048];
        result.readback_into(key, &mut data)?;
        for (x, pair) in data.as_chunks::<32>().0.iter().enumerate() {
            let direct = f32::from_le_bytes(pair[16..20].try_into()?);
            let expected = if (x < 32) == old { 0. } else { 1. };
            assert!(
                (direct - expected).abs() < 0.001,
                "old={old} receiver={x}: {direct}"
            );
        }
    }
    drop(result);
    drop(pool);
    scenes.build_and_wait(0, &[])?;
    drop(second);
    drop(volume);
    drop(scenes);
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
