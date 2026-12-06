#![cfg(feature = "vulkan")]

use sashiko_renderer::{
    core::{
        graph::{BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiObservation, DdgiPanel, DdgiPlacement,
        DdgiTracking, DdgiVolume, PreparedDdgi,
    },
    unlit_forward::IDENTITY,
};
use std::{error::Error, time::Duration};

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn sleeping_cascades_wake_on_lighting_view_and_scene_changes() -> Result<(), Box<dyn Error>> {
    for adaptive in [false, true] {
        check_cascades(adaptive)?;
    }
    Ok(())
}

fn check_cascades(adaptive: bool) -> Result<(), Box<dyn Error>> {
    let triangles = [[[-4., -2., -4.], [-4., -2., 4.], [4., -2., 4.]]];
    let scene = sashiko_lighting_bake::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let mut rt = scene.runtime;
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-1.; 3], [1.; 3], [3; 3])?;
    let mut tracking = DdgiTracking::new(grid, 27, Some((2, 27)), true)?.with_variability(1.0)?;
    if adaptive {
        tracking = tracking.with_adaptive_sampling();
    }
    let placement = DdgiPlacement::tracked(tracking, &triangles)?;
    let mut ddgi = PreparedDdgi::new(scene.scene, &placement, 1)?;
    let cap = GraphCapacity {
        upload_bytes: (tracking.atlas_bytes() + tracking.convergence_bytes()) as usize
            + placement.initial_data().len()
            + 8192,
        ..Default::default()
    };
    rt.prepare_working_set(
        FrameCapacity {
            graph: cap,
            ..Default::default()
        },
        &[],
    )?;
    rt.prepare_compute_programs(ddgi.programs())?;
    let mut pool = GraphPool::new(cap, 8)?;
    let sizes = [
        32,
        tracking.frame_bytes(),
        tracking.ray_bytes(),
        tracking.atlas_bytes(),
        tracking.convergence_bytes(),
        placement.initial_data().len() as u64,
    ];
    let buffers = sizes
        .map(|size| rt.create_buffer("adaptive test", BufferDesc { size }))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let wall: Vec<u8> = [0f32, 1., 0., 0., 0.8, 0.8, 0.8, 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let panels = [DdgiPanel::new(
        [0.; 3],
        [0.2, 0., 0.],
        [0., 0., 0.2],
        [8.; 3],
    )?];
    let mut lit_peak = 0f32;
    for frame in 0u32..368 {
        let mut g = pool.begin()?;
        let mut import = |i: usize| -> Result<_, Box<dyn Error>> {
            Ok(g.import_buffer("state", &rt.refresh_buffer(buffers[i].key())?)?)
        };
        let world = import(0)?;
        let b = DdgiBuffers {
            world,
            frame: import(1)?,
            rays: import(2)?,
            atlas: import(3)?,
            placement: import(5)?,
        };
        let convergence = import(4)?;
        if frame == 0 {
            g.upload_buffer("placement", b.placement, 0, placement.initial_data())?;
            g.upload_buffer("wall", world, 0, &wall)?;
            g.export_buffer(world)?;
            for (handle, size) in [(b.atlas, sizes[3]), (convergence, sizes[4])] {
                g.upload_buffer("initialize", handle, 0, &vec![0; size as usize])?;
            }
        }
        let mut vp = IDENTITY;
        if frame >= 320 {
            vp[0][0] = -1.;
            vp[2][2] = -1.;
        }
        let camera = DdgiCamera {
            previous: [0.; 3],
            current: [0.; 3],
        };
        let observation = DdgiObservation {
            view_projection: vp,
            delta_seconds: if frame % 2 == 0 { 0.016 } else { 0.017 },
            scene_revision: u32::from(frame >= 344),
            convergence,
        };
        let lighting = DdgiLighting {
            frame,
            seed: 0,
            sky: [0.; 3],
            panels: if (32..288).contains(&frame) {
                &panels
            } else {
                &[]
            },
        };
        if frame == 25 {
            // Record an invalidation in a separate graph and discard it. Retrying
            // the accepted inputs must see the original, sleeping GPU history.
            let mut canceled = pool.begin()?;
            let mut load = |index: usize| -> Result<_, Box<dyn Error>> {
                Ok(canceled
                    .import_buffer("unsubmitted", &rt.refresh_buffer(buffers[index].key())?)?)
            };
            let canceled_buffers = DdgiBuffers {
                world: load(0)?,
                frame: load(1)?,
                rays: load(2)?,
                atlas: load(3)?,
                placement: load(5)?,
            };
            let convergence = load(4)?;
            ddgi.update_observed_camera(
                &mut canceled,
                canceled_buffers,
                DdgiCamera {
                    current: [1., 0., 0.],
                    ..camera
                },
                DdgiLighting {
                    panels: &panels,
                    ..lighting
                },
                DdgiObservation {
                    convergence,
                    scene_revision: 99,
                    ..observation
                },
            )?;
            drop(canceled.compile()?);
        }
        ddgi.update_observed_camera(&mut g, b, camera, lighting, observation)?;
        g.export_buffer(convergence)?;
        g.export_buffer(b.atlas)?;
        let near = g.readback_buffer("near sleep", convergence, 0, 4)?;
        let far = g.readback_buffer("far sleep", convergence, 192 * 4, 4)?;
        let atlas = if frame == 287 {
            Some(g.readback_buffer("lit response", b.atlas, 0, tracking.atlas_bytes())?)
        } else {
            None
        };
        let mut done = rt
            .submit(&g.compile()?)?
            .wait(Duration::from_secs(30))?
            .ok_or("DDGI timeout")?;
        for token in [near, far] {
            let mut bytes = [0u8; 4];
            done.readback_into(token, &mut bytes)?;
            let sleep = u32::from_le_bytes(bytes);
            if matches!(frame, 25 | 31 | 287) {
                assert_eq!(
                    sleep, 1,
                    "volume did not settle before the next event at {frame}"
                );
            }
            if matches!(frame, 0 | 32 | 288 | 320 | 344) {
                assert_eq!(sleep, 0, "stale sleep at {frame}");
            }
        }
        if let Some(token) = atlas {
            let mut bytes = vec![0; sizes[3] as usize];
            done.readback_into(token, &mut bytes)?;
            for bin in bytes
                .as_chunks::<{ 321 * 16 }>()
                .0
                .iter()
                .flat_map(|probe| probe[..64 * 16].as_chunks::<16>().0)
            {
                let value = f32::from_le_bytes(bin[..4].try_into()?);
                assert!(value.is_finite());
                lit_peak = lit_peak.max(value);
            }
        }
    }
    assert!(lit_peak > 0., "lighting change failed to reach the atlas");
    drop(ddgi);
    drop(rt);
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}
