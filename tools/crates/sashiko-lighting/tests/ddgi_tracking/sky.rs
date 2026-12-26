use super::*;
use sashiko_renderer_pbr::{core::capacity::ResourceClass, ddgi::DdgiObservation, pbr::Sun};

#[test]
#[ignore = "requires Vulkan Ray Query with Core and SyncVal"]
fn forest_floor_receives_sky_through_gaps_and_bounced_sun_under_cover() -> Result<()> {
    // A horizontal receiver on each side of the canopy edge. Red can
    // only come from the sky. Green can only come from the overhead sun.
    let (mut triangles, mut world) = (vec![], vec![]);
    solid([-8., -0.1, -8.], [8., 0., 8.], &mut triangles, &mut world);
    let floor = triangles.len();
    solid([-8., 1.5, -8.], [0., 1.6, 8.], &mut triangles, &mut world);
    // This sunlit wall faces into the shade. A ray from shaded ground
    // reaches it under the edge, but has no line of sight to the sun.
    solid([0.9, 0., -5.], [1., 1.3, 5.], &mut triangles, &mut world);
    let built = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let mut rt = built.runtime;
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-3., 0., -1.], [3., 1.4, 1.], [9, 3, 3])?;
    let tracking =
        DdgiTracking::new(grid, grid.probe_count(), None, true)?.with_rough_reflections();
    let (receivers, occluders) = triangles.split_at(floor);
    let placement = DdgiPlacement::tracked_with_occluders(tracking, receivers, occluders)?;
    let mut ddgi = PreparedDdgi::new(built.scene, &placement, 1)?;
    let capacity = GraphCapacity::default();
    let sizes = [
        world.len() as u64,
        placement.initial_data().len() as u64,
        tracking.frame_bytes(),
        ddgi.ray_bytes(),
        tracking.atlas_bytes(),
        2048,
        2048,
        tracking.convergence_bytes(),
    ];
    rt.prepare_working_set(
        FrameCapacity {
            graph: capacity,
            ..Default::default()
        },
        &sizes.map(|size| ResourceClass::Buffer {
            desc: BufferDesc { size },
            count: 1,
        }),
    )?;
    rt.prepare_compute_programs(ddgi.programs())?;
    let mut pool = GraphPool::new(capacity, 1)?;
    let mut g = pool.begin()?;
    let mut buffer = |size| g.buffer("forest", BufferDesc { size });
    let b = DdgiBuffers {
        world: buffer(sizes[0])?,
        placement: buffer(sizes[1])?,
        frame: buffer(sizes[2])?,
        rays: buffer(sizes[3])?,
        atlas: buffer(sizes[4])?,
    };
    let points = buffer(sizes[5])?;
    let samples = buffer(sizes[6])?;
    let convergence = buffer(sizes[7])?;
    let mut receivers = Vec::new();
    for x in [-1.25f32, 2.5] {
        for i in 0..32 {
            let z = i as f32 / 32. - 0.5;
            receivers.extend(
                [x, 0.001, z, 0., 0., 1., 0., 0.]
                    .into_iter()
                    .flat_map(f32::to_le_bytes),
            );
        }
    }
    g.upload_buffer("receivers", points, 0, &receivers)?;
    g.upload_buffer("world", b.world, 0, &world)?;
    g.upload_buffer("placement", b.placement, 0, placement.initial_data())?;
    g.upload_buffer("reset", b.atlas, 0, &vec![0; sizes[4] as usize])?;
    g.upload_buffer("reset history", convergence, 0, &vec![0; sizes[7] as usize])?;
    let sun = Sun::from_rgb_lux([-0.45, 1., 0.], [0., 20., 0.])?;
    let sky = DdgiSky::UpperHemisphere([1., 0., 0.]);
    for frame in 0..8 {
        let anchor = [0., 0.7, 0.];
        ddgi.update_observed_camera(
            &mut g,
            b,
            DdgiCamera {
                previous: anchor,
                current: anchor,
            },
            DdgiLighting::from_lights(frame, 73, sky, sun, &[]),
            DdgiObservation {
                convergence,
                view_projection: glam::Mat4::IDENTITY.to_cols_array_2d(),
                scene_revision: 0,
                delta_seconds: 1. / 60.,
            },
        )?;
    }
    ddgi.sample(&mut g, b, points, samples)?;
    let read = g.readback_buffer("ground lighting", samples, 0, sizes[6])?;
    let mut done = rt.submit(&g.compile()?)?.wait(WAIT)?.ok_or("sky timeout")?;
    let mut bytes = [0; 2048];
    done.readback_into(read, &mut bytes)?;
    let mut means = [[0.; 8]; 2];
    for (i, record) in bytes.as_chunks::<32>().0.iter().enumerate() {
        for (j, word) in record.as_chunks::<4>().0.iter().enumerate() {
            means[i / 32][j] += f32::from_le_bytes(*word) / 32.;
        }
    }
    let [shade, open] = means;
    eprintln!("floor indirect/direct, shaded {shade:?}, open {open:?}");
    assert!(open[0] > 0.5 && shade[0] > 0.01 && shade[0] < open[0] * 0.45);
    assert_eq!((shade[4], open[4]), (0., 0.));
    assert!(shade[1] > 0.005 && shade[5] == 0. && open[5] > 0.);
    drop(done);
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
