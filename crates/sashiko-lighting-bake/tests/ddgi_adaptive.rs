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
        check_cascades(adaptive, false, false)?;
        check_cascades(adaptive, true, false)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn regional_history_lights_both_cascades_and_discards_recycled_history()
-> Result<(), Box<dyn Error>> {
    check_cascades(false, true, true)
}

fn check_cascades(
    adaptive: bool,
    scene_lights: bool,
    regional: bool,
) -> Result<(), Box<dyn Error>> {
    // Keep active probes near an actual surface when no emitter geometry exists.
    let y = if scene_lights { -0.4 } else { -2. };
    let triangles = [[[-4., y, -4.], [-4., y, 4.], [4., y, 4.]]];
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
    if regional {
        tracking = tracking.with_regional_history();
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
    // Separate channels make a missing light type visible in the published atlas.
    use sashiko_renderer::pbr::{LocalLight, PointLight, SpotLight, Sun};
    let sun = Sun::from_rgb_lux([0., 1., 0.], [8., 0., 0.])?;
    let point = PointLight::from_candela([0.; 3], 10., [0., 1., 0.], 8.)?;
    let spot = SpotLight::new(
        PointLight::from_candela([0.; 3], 10., [0., 0., 1.], 8.)?,
        [0., -1., 0.],
        0.3,
        0.9,
    )?;
    let local = [LocalLight::Point(point), LocalLight::Spot(spot)];
    let mut lit_peak = [[0f32; 3]; 2];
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
        let anchor = |step| {
            if step < 364 {
                [0.; 3]
            } else if regional {
                [20., 0., 0.]
            } else {
                [2., 0., 0.]
            }
        };
        let camera = DdgiCamera {
            previous: anchor(frame.saturating_sub(1)),
            current: anchor(frame),
        };
        let observation = DdgiObservation {
            view_projection: vp,
            delta_seconds: if frame % 2 == 0 { 0.016 } else { 0.017 },
            scene_revision: u32::from(frame >= 344),
            convergence,
        };
        let lit = (32..288).contains(&frame);
        let lighting = DdgiLighting {
            frame,
            seed: 0,
            sky: [0.; 3],
            sun: if lit && scene_lights { sun } else { Sun::OFF },
            lights: if lit && scene_lights { &local } else { &[] },
            panels: if lit && !scene_lights { &panels } else { &[] },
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
        let sleep_flags = if regional {
            None
        } else {
            Some([
                g.readback_buffer("near sleep", convergence, 0, 4)?,
                g.readback_buffer("far sleep", convergence, 192 * 4, 4)?,
            ])
        };
        let atlas = if frame == 287 || (regional && frame == 364) {
            Some(g.readback_buffer("lit response", b.atlas, 0, tracking.atlas_bytes())?)
        } else {
            None
        };
        let mut done = rt
            .submit(&g.compile()?)?
            .wait(Duration::from_secs(30))?
            .ok_or("DDGI timeout")?;
        for token in sleep_flags.into_iter().flatten() {
            let mut bytes = [0u8; 4];
            done.readback_into(token, &mut bytes)?;
            let sleep = u32::from_le_bytes(bytes);
            if matches!(frame, 25 | 31 | 287) {
                assert_eq!(
                    sleep, 1,
                    "volume did not settle before the next event at {frame}"
                );
            }
            if matches!(frame, 0 | 32 | 288 | 320 | 344 | 364) {
                assert_eq!(sleep, 0, "stale sleep at {frame}");
            }
        }
        if let Some(token) = atlas {
            let mut bytes = vec![0; sizes[3] as usize];
            done.readback_into(token, &mut bytes)?;
            for (slot, probe) in bytes.as_chunks::<{ 321 * 16 }>().0.iter().enumerate() {
                for bin in probe[..64 * 16].as_chunks::<16>().0 {
                    for (peak, channel) in
                        lit_peak[slot / 27].iter_mut().zip(bin.as_chunks::<4>().0)
                    {
                        let value = f32::from_le_bytes(*channel);
                        assert!(value.is_finite());
                        if regional && frame == 364 {
                            assert_eq!(value, 0., "a newly exposed cell retained old irradiance");
                        } else {
                            *peak = peak.max(value);
                        }
                    }
                }
            }
        }
    }
    assert!(
        (0..3).all(|ch| lit_peak.iter().any(|v| v[ch] > 0.))
            && (!regional || lit_peak.iter().flatten().all(|v| *v > 0.)),
        "missing reflected light: adaptive={adaptive}, scene_lights={scene_lights}, peaks={lit_peak:?}"
    );
    drop(ddgi);
    drop(rt);
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn one_sided_wall_guides_rays_away_and_stores_visibility_towards_the_wall()
-> Result<(), Box<dyn Error>> {
    let triangles = [
        [[-0.35, -5., -5.], [-0.35, 5., -5.], [-0.35, 5., 5.]],
        [[-0.35, -5., -5.], [-0.35, 5., 5.], [-0.35, -5., 5.]],
    ];
    let scene = sashiko_lighting_bake::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let mut rt = scene.runtime;
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-1.; 3], [1.; 3], [3; 3])?.with_max_ray_distance(8.)?;
    let tracking = DdgiTracking::new(grid, 27, None, false)?.with_adaptive_sampling();
    let placement = DdgiPlacement::tracked(tracking, &triangles)?;
    let mut ddgi = PreparedDdgi::new(scene.scene, &placement, 1)?;
    let sizes = [
        64,
        tracking.frame_bytes(),
        tracking.ray_bytes(),
        tracking.atlas_bytes(),
        tracking.convergence_bytes(),
        placement.initial_data().len() as u64,
    ];
    let cap = GraphCapacity {
        upload_bytes: sizes.iter().sum::<u64>() as usize,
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
    let buffers = sizes
        .map(|size| rt.create_buffer("directional fixture", BufferDesc { size }))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let materials: Vec<u8> = [1f32, 0., 0., 0., 1., 1., 1., 0.]
        .repeat(2)
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let mut directions = [0u32; 2];
    for frame in 0..56 {
        let mut g = pool.begin()?;
        let mut import = |i: usize| -> Result<_, Box<dyn Error>> {
            Ok(g.import_buffer("directional fixture", &rt.refresh_buffer(buffers[i].key())?)?)
        };
        let b = DdgiBuffers {
            world: import(0)?,
            frame: import(1)?,
            rays: import(2)?,
            atlas: import(3)?,
            placement: import(5)?,
        };
        let convergence = import(4)?;
        if frame == 0 {
            g.upload_buffer("materials", b.world, 0, &materials)?;
            g.export_buffer(b.world)?;
            g.upload_buffer("placement", b.placement, 0, placement.initial_data())?;
            for (buffer, size) in [(b.atlas, sizes[3]), (convergence, sizes[4])] {
                g.upload_buffer("clear", buffer, 0, &vec![0; size as usize])?;
            }
        }
        ddgi.update_observed_camera(
            &mut g,
            b,
            DdgiCamera {
                previous: [0.; 3],
                current: [0.; 3],
            },
            DdgiLighting {
                sun: sashiko_renderer::pbr::Sun::OFF,
                lights: &[],
                frame,
                seed: 73,
                sky: [if frame == 55 { 1. } else { 0.2 }; 3],
                panels: &[],
            },
            DdgiObservation {
                view_projection: IDENTITY,
                delta_seconds: 1. / 60.,
                scene_revision: 0,
                convergence,
            },
        )?;
        g.export_buffer(convergence)?;
        g.export_buffer(b.atlas)?;
        // Center site in the 3³ grid. Read the prior, raw cache and frozen feedback
        // together, so an accidentally reversed ray or cache lookup is observable.
        let record = (frame >= 54)
            .then(|| {
                g.readback_buffer(
                    "center cache",
                    convergence,
                    4 * (384 + 3 * 27 + 1106 * 13),
                    4 * 1106,
                )
            })
            .transpose()?;
        let chains = g.readback_buffer(
            "accepted chain endpoints",
            convergence,
            sizes[4] - 27 * 16,
            27 * 16,
        )?;
        let proxy =
            g.readback_buffer("selected octants", convergence, 4 * (384 + 3 * 27 + 72), 4)?;
        let mut done = rt
            .submit(&g.compile()?)?
            .wait(Duration::from_secs(30))?
            .ok_or("ADGI timeout")?;
        let mut endpoints = [0u8; 27 * 16];
        done.readback_into(chains, &mut endpoints)?;
        if (8..55).contains(&frame) {
            for chain in endpoints.as_chunks::<16>().0 {
                if u32::from_le_bytes(chain[..4].try_into()?) == 13 {
                    let x = i16::from_le_bytes(chain[4..6].try_into()?);
                    directions[usize::from(x < 0)] += 1;
                }
            }
        }
        let mut mask = [0u8; 4];
        done.readback_into(proxy, &mut mask)?;
        if frame == 54 {
            assert_eq!(u32::from_le_bytes(mask), 0);
        }
        if frame == 55 {
            assert_ne!(u32::from_le_bytes(mask), 0);
        }
        if let Some(token) = record {
            let mut bytes = [0u8; 4 * 1106];
            done.readback_into(token, &mut bytes)?;
            let words: [u32; 1106] =
                std::array::from_fn(|i| u32::from_le_bytes(bytes.as_chunks::<4>().0[i]));
            let scalar = |i: usize| f32::from_bits(words[i]);
            assert_eq!(words[73], 1);
            let hemisphere = |start: usize, side: usize| {
                (0..4).map(|o| scalar(start + 2 * o + side)).sum::<f32>()
            };
            assert!(
                hemisphere(56, 0) > hemisphere(56, 1),
                "static guide must favor +X"
            );
            assert!(
                hemisphere(1098, 1) > hemisphere(1098, 0),
                "the lit wall must appear on -X"
            );
            let depths = |column: usize| {
                // Equatorial ±X texels on the 16x16 octahedron.
                let observed: Vec<_> = (6..10)
                    .flat_map(|row| [column, column + 1].map(|col| 330 + 3 * (16 * row + col)))
                    .filter(|&addr| words[addr] > 0)
                    .map(|addr| scalar(addr + 1))
                    .collect();
                assert!(
                    !observed.is_empty(),
                    "missing visibility at column {column}"
                );
                observed.iter().sum::<f32>() / observed.len() as f32
            };
            assert!(
                depths(0) < depths(14),
                "visibility must preserve the wall on -X"
            );
            let change = (0..8).map(|o| scalar(4 * o + 3)).fold(0.0f32, f32::max);
            if frame == 54 {
                assert_eq!(change, 0.);
            } else {
                assert!(
                    change > 0.1,
                    "lighting-only change must trigger within the pilot pair"
                );
            }
        }
    }
    eprintln!("center chain endpoints [+X, -X] = {directions:?}");
    assert!(
        directions[0] > directions[1],
        "accepted distribution must favor the open hemisphere"
    );
    drop(ddgi);
    drop(rt);
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}
