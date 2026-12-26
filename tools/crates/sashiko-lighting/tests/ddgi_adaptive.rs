#![cfg(feature = "vulkan")]

use sashiko_renderer_pbr::{
    core::{
        graph::{BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiObservation, DdgiPanel, DdgiPass, DdgiPlacement,
        DdgiSky, DdgiTracking, DdgiVolume, PreparedDdgi,
    },
    view::IDENTITY,
};
use std::{error::Error, time::Duration};

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn sleeping_cascades_wake_on_lighting_view_and_scene_changes() -> Result<(), Box<dyn Error>> {
    for adaptive in [false, true] {
        check_cascades(adaptive, false, Regional::Off)?;
        check_cascades(adaptive, true, Regional::Off)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn regional_history_lights_both_cascades_and_discards_recycled_history()
-> Result<(), Box<dyn Error>> {
    check_cascades(false, true, Regional::Diffuse)?;
    check_cascades(false, true, Regional::Reflections)
}

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn local_wake_needs_consistent_light_to_accelerate_history() -> Result<(), Box<dyn Error>> {
    replay_wake(false)?;
    replay_wake(true)
}

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn rough_publication_initializes_inactive_tiles_and_padding() -> Result<(), Box<dyn Error>> {
    use sashiko_renderer_pbr::core::{
        graph::{Binding, BindingResource, ImageDesc},
        vulkan::ResourceClass,
    };
    use sashiko_renderer_pbr::ddgi::{FRAME_BYTES, PROBE_TEXELS};

    let triangles = [[[-4., -1., -4.], [-4., -1., 4.], [4., -1., 4.]]];
    let scene = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let mut rt = scene.runtime;
    let monitor = rt.validation_monitor();
    // A partial tile row with more unused texels than dispatch lanes.
    let grid = DdgiVolume::new([-1.; 3], [1.; 3], [2; 3])?;
    let tracking = DdgiTracking::new(grid, 8, None, false)?.with_rough_reflections();
    let placement = DdgiPlacement::tracked(tracking, &triangles)?;
    let ddgi = PreparedDdgi::new(scene.scene, &placement, 1)?;
    let [w, h] = tracking.image_extent();
    assert_eq!([w, h], [2048, 35]);
    let expected = ImageDesc::rgba16_float(w, h);
    let images = [expected, ImageDesc::rgba16_float(73, 17)];
    let cap = GraphCapacity {
        upload_bytes: (expected.byte_len().unwrap() + tracking.atlas_bytes() + FRAME_BYTES)
            as usize,
        ..Default::default()
    };
    rt.prepare_working_set(
        FrameCapacity {
            graph: cap,
            ..Default::default()
        },
        &images.map(|desc| ResourceClass::Image { desc, count: 1 }),
    )?;
    rt.prepare_compute_programs(ddgi.programs())?;
    let mut pool = GraphPool::new(cap, images.len())?;
    let stride = PROBE_TEXELS as usize;
    let mut atlas = vec![1f32.to_bits(); tracking.atlas_bytes() as usize / 4];
    atlas[stride * 4 - 1] = (-1f32).to_bits();
    atlas[2 * stride * 4 - 1] = 0;
    let mut frame = vec![0u32; FRAME_BYTES as usize / 4];
    frame[3] = 1;
    frame[8..12].fill(1f32.to_bits());
    frame[12..15].fill(2);
    for desc in images {
        let mut g = pool.begin()?;
        let mut bindings = Vec::new();
        for (binding, words) in [&atlas, &frame].into_iter().enumerate() {
            let bytes: Vec<_> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
            let size = bytes.len() as u64;
            let b = rt.create_buffer("input", BufferDesc { size })?;
            let buffer = g.import_buffer("input", &b)?;
            g.upload_buffer("initialize", buffer, 0, &bytes)?;
            bindings.push(Binding {
                group: 0,
                binding: binding as u32,
                resource: BindingResource::Buffer {
                    buffer,
                    offset: 0,
                    size,
                },
            });
        }
        let image = g.image("publication", desc)?;
        let mut bytes = vec![0xff; desc.byte_len().unwrap() as usize];
        g.upload_image("poison", image, &bytes)?;
        // Observe the first write so Graph cannot cull it.
        let before = g.readback_image("before", image)?;
        bindings.push(Binding {
            group: 0,
            binding: 2,
            resource: BindingResource::ImageView(g.image_view(image, 0, 0)?),
        });
        g.dispatch(
            "publish DDGI irradiance",
            ddgi.program(DdgiPass::Publish).unwrap(),
            &bindings,
        )?;
        let after = g.readback_image("after", image)?;
        let mut done = rt
            .submit(&g.compile()?)?
            .wait(Duration::from_secs(30))?
            .ok_or("DDGI timeout")?;
        done.readback_into(before, &mut bytes)?;
        assert!(bytes.iter().all(|&v| v == 0xff));
        done.readback_into(after, &mut bytes)?;
        if desc != expected {
            assert!(bytes.iter().all(|&v| v == 0));
            continue;
        }
        let pixel = |i: usize| &bytes[8 * i..8 * i + 8];
        let one = [0, 0x3c, 0, 0x3c, 0, 0x3c, 0, 0x3c];
        assert_eq!(&pixel(16)[6..], &[0, 0xbc]);
        assert_eq!(&pixel(17)[6..], &[0, 0]);
        for i in 18..24 {
            assert_eq!(pixel(i), one);
        }
        for i in 24..w as usize {
            assert_eq!(pixel(i), [0; 8]);
        }
        for (y, side) in [(1, 8), (9, 16), (25, 10)] {
            for i in y * w as usize..(y + side) * w as usize {
                let active = (2..8).contains(&(i % w as usize / side));
                assert_eq!(pixel(i), if active { one } else { [0; 8] });
            }
        }
    }
    drop(rt);
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}

fn replay_wake(reflections: bool) -> Result<(), Box<dyn Error>> {
    use sashiko_renderer_pbr::{
        core::graph::{Binding, BindingResource},
        ddgi::{FRAME_BYTES, RAYS_PER_PROBE},
    };
    // Replay the integration pass with identical estimates but different
    // evidence. A rare hit on a sunlit surface must still contribute.
    let triangles = [[[-4., -1., -4.], [-4., -1., 4.], [4., -1., 4.]]];
    let scene = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let mut rt = scene.runtime;
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-1.; 3], [1.; 3], [2; 3])?;
    let tracking = DdgiTracking::new(grid, 8, None, false)?.with_regional_history();
    let tracking = if reflections {
        tracking.with_rough_reflections()
    } else {
        tracking
    };
    let placement = DdgiPlacement::tracked(tracking, &triangles)?;
    let ddgi = PreparedDdgi::new(scene.scene, &placement, 1)?;
    let sizes = [
        tracking.ray_bytes(),
        tracking.atlas_bytes(),
        tracking.frame_bytes(),
        tracking.convergence_bytes(),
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
    let mut pool = GraphPool::new(cap, 1)?;
    let mut g = pool.begin()?;
    let mut inputs = sizes.map(|n| vec![0f32; n as usize / 4]);
    let [rays, _, frame, history] = &mut inputs;
    frame[0] = f32::from_bits(1);
    frame[8..11].fill(1.);
    frame[12..15].fill(f32::from_bits(2));
    let plan = FRAME_BYTES as usize / 4;
    // The first two vec4 arrays hold guiding data. The history that follows
    // uses six vec4s per direction. Test a texel facing the synthetic rays.
    let direction = 128 + 14 * 24;
    for p in 0..8 {
        frame[plan + p] = f32::from_bits(p as u32 + 1);
        frame[plan + 8 + p] = f32::from_bits(p as u32);
        let count = if p < 4 { 56 } else { 112 };
        let probe = 16 + p * 1000;
        // Negative count reuses classification. Preload a local wake.
        history[probe + 996] = -(count as f32);
        let case = p % 4;
        history[probe + 997] = if case == 3 { 0.1 } else { 0. };
        let bin = probe + direction;
        history[bin..bin + 3].fill(0.01);
        // The incoming estimate is 0.02, over twice the short mean. In
        // case 2 the short mean is below the long mean (a falling trend).
        history[bin + 4..bin + 7].fill(if case == 2 { 0.005 } else { 0.009 });
        history[bin + 12..bin + 15].fill(0.007);
        history[bin + 23] = -12.;
        for i in 0..count {
            let at = (p * RAYS_PER_PROBE as usize + 32 + i) * 8;
            rays[at + 2..at + 4].fill(1.);
            // Identical cosine and PDF. Either all rays agree, or two
            // rays provide the same total with a 75/25 split.
            let radiance = match (case, i) {
                (0, _) => 0.04,
                (_, 0) => 0.03 * count as f32,
                (_, 1) => 0.01 * count as f32,
                _ => 0.,
            };
            rays[at + 4..at + 7].fill(radiance);
            rays[at + 7] = 1.;
        }
    }
    let mut bindings = Vec::new();
    for (i, words) in inputs.iter().enumerate() {
        let size = sizes[i];
        let b = rt.create_buffer("replay", BufferDesc { size })?;
        let buffer = g.import_buffer("input", &b)?;
        let bytes: Vec<_> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
        g.upload_buffer("initialize", buffer, 0, &bytes)?;
        bindings.push(Binding {
            group: 0,
            binding: i as u32,
            resource: BindingResource::Buffer {
                buffer,
                offset: 0,
                size,
            },
        });
    }
    g.dispatch(
        "integrate DDGI probes",
        ddgi.program(DdgiPass::Integrate).unwrap(),
        &bindings,
    )?;
    let BindingResource::Buffer { buffer, .. } = bindings[3].resource else {
        unreachable!()
    };
    let token = g.readback_buffer("history", buffer, 0, sizes[3])?;
    let BindingResource::Buffer { buffer, .. } = bindings[1].resource else {
        unreachable!()
    };
    let atlas = g.readback_buffer("tiles", buffer, 0, sizes[1])?;
    let mut done = rt
        .submit(&g.compile()?)?
        .wait(Duration::from_secs(30))?
        .ok_or("DDGI timeout")?;
    let mut data = vec![0; sizes[3] as usize];
    done.readback_into(token, &mut data)?;
    let mut tiles = vec![0; sizes[1] as usize];
    done.readback_into(atlas, &mut tiles)?;
    for p in 0..8 {
        if reflections {
            // All 56 or 112 rays face +Z. Their mean is 0.04 regardless
            // of the concentration. Geometry was retained, not refreshed.
            let read = |plane: usize, bin: usize| {
                let at = (p * 321 + 64 + 64 * plane + bin) * 16;
                assert_eq!(&tiles[at..at + 12], &[0; 12]);
                f32::from_le_bytes(tiles[at + 12..at + 16].try_into().unwrap())
            };
            let weight = read(3, 27);
            assert!(weight > 0.);
            for c in 0..3 {
                assert!((read(c, 27) / weight - 0.04).abs() < 1e-6);
                assert_eq!(read(c, 0), 0.);
            }
        }
        let at = (16 + p * 1000 + direction) * 4;
        let value = f32::from_le_bytes(data[at..at + 4].try_into()?);
        match p % 4 {
            0 => assert!((value - 0.0105).abs() < 1e-6, "consistent {value}"),
            1 => assert!((0.0101..0.0105).contains(&value), "concentrated {value}"),
            2 => assert!(value > 0.01 && value < 0.0101, "reversal {value}"),
            _ => assert!((value - 0.011).abs() < 1e-6, "broad {value}"),
        }
    }
    drop(done);
    drop(ddgi);
    drop(rt);
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn regional_grants_follow_age_then_slot_with_separate_cascade_budgets() -> Result<(), Box<dyn Error>>
{
    check_regional_grants(false, 0)
}

#[test]
#[ignore = "requires Vulkan ray queries and synchronization validation"]
fn regional_wake_updates_light_without_overwriting_stable_visibility() -> Result<(), Box<dyn Error>>
{
    check_regional_grants(true, 0)?;
    // Mixed ages must share one quota, including fractional contributions.
    check_regional_grants(true, 33)
}

fn check_regional_grants(broad: bool, cold_near: u32) -> Result<(), Box<dyn Error>> {
    let triangles = [[[-4., -1., -4.], [-4., -1., 4.], [4., -1., 4.]]];
    let scene = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        ValidationMode::Required,
    )?;
    let mut rt = scene.runtime;
    let monitor = rt.validation_monitor();
    // Non-power-of-two levels span multiple workgroups. At a multiple of
    // the level size both circular update lists start at their first slot.
    let grid = DdgiVolume::new([-1.; 3], [1.; 3], [9, 5, 3])?;
    let n = grid.probe_count();
    let budgets = [n, 83];
    let tracking =
        DdgiTracking::new(grid, budgets[0], Some((2, budgets[1])), false)?.with_regional_history();
    let placement = DdgiPlacement::tracked(tracking, &triangles)?;
    let mut ddgi = PreparedDdgi::new(scene.scene, &placement, 1)?;
    let sizes = [
        32,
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
    let mut pool = GraphPool::new(cap, 1)?;
    let mut g = pool.begin()?;
    let mut handles = Vec::new();
    for size in sizes {
        let buffer = rt.create_buffer("regional selection", BufferDesc { size })?;
        handles.push(g.import_buffer("state", &buffer)?);
    }
    let b = DdgiBuffers {
        world: handles[0],
        frame: handles[1],
        rays: handles[2],
        atlas: handles[3],
        placement: handles[5],
    };
    let state = handles[4];
    g.upload_buffer("placement", b.placement, 0, placement.initial_data())?;
    g.upload_buffer("black surface", b.world, 0, &[0; 32])?;
    let mut atlas = vec![0; sizes[3] as usize];
    for slot in atlas.as_chunks_mut::<{ 321 * 16 }>().0 {
        slot.last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&1f32.to_le_bytes());
    }
    g.upload_buffer("atlas", b.atlas, 0, &atlas)?;
    let mut history = vec![0u8; sizes[4] as usize];
    let mut expected = vec![false; tracking.probes() as usize];
    for (level, budget) in budgets.into_iter().enumerate() {
        // The near level exceeds its quota with many ties. For a local wake
        // the far level grants every scheduled request, ignoring other slots.
        let clock = 32 + 16 * level;
        if !broad {
            history[clock..clock + 4].copy_from_slice(&2f32.to_le_bytes());
        }
        let mut requests = Vec::new();
        for i in 0..n {
            let p = level * n as usize + i as usize;
            let request = broad || if level == 0 { i % 4 != 0 } else { i % 7 == 0 };
            let last = i * 11 % 7;
            let signal = 64 + 4000 * p + 3968;
            history[signal + 4..signal + 8].copy_from_slice(&1f32.to_le_bytes());
            // Near slots without a confirmed request are still checking a
            // change. They need 56 rays, and must not consume burst quota.
            // Far slots must never be phase-filtered over their sparse rotation.
            let demand: f32 = if request {
                1.
            } else if level == 0 {
                -1.
            } else {
                0.
            };
            history[signal + 8..signal + 12].copy_from_slice(&demand.to_le_bytes());
            history[signal + 12..signal + 16].copy_from_slice(&last.to_le_bytes());
            // Force one overdue geometry check, regardless of the slot phase.
            let gap = if p == 1 { 6 } else { 1 };
            history[signal + 24..signal + 28].copy_from_slice(&(n * 2 - gap).to_le_bytes());
            if level != 0 || i < n - cold_near {
                history[signal + 28..signal + 32].copy_from_slice(&180f32.to_le_bytes());
            }
            if request && i < budget {
                requests.push((last, p));
            }
        }
        requests.sort_unstable();
        let quota = if broad && level == 0 {
            (budget - cold_near + 2 * cold_near) / 4
        } else {
            budget / 2
        };
        for (_, p) in requests.into_iter().take(quota as usize) {
            expected[p] = true;
        }
    }
    g.upload_buffer("previous requests", state, 0, &history)?;
    ddgi.update_observed_camera(
        &mut g,
        b,
        DdgiCamera {
            previous: [0.; 3],
            current: [0.; 3],
        },
        DdgiLighting::from_panels(n * 2, 0, DdgiSky::Ambient([0.; 3]), &[]),
        DdgiObservation {
            view_projection: IDENTITY,
            delta_seconds: 1. / 60.,
            scene_revision: 0,
            convergence: state,
        },
    )?;
    let token = g.readback_buffer("grants", state, 0, sizes[4])?;
    let tile_token = g.readback_buffer("light and distance", b.atlas, 0, sizes[3])?;
    let mut done = rt
        .submit(&g.compile()?)?
        .wait(Duration::from_secs(30))?
        .ok_or("DDGI timeout")?;
    done.readback_into(token, &mut history)?;
    done.readback_into(tile_token, &mut atlas)?;
    let mut reused = 0;
    for (p, grant) in expected.into_iter().enumerate() {
        let schedule = 64 + 4000 * p + 3984;
        let rays = f32::from_le_bytes(history[schedule..schedule + 4].try_into()?);
        assert_eq!(rays.abs(), if grant { 112. } else { 56. }, "slot {p}");
        let last = u32::from_le_bytes(history[schedule + 8..schedule + 12].try_into()?);
        let age = f32::from_le_bytes(history[schedule + 12..schedule + 16].try_into()?);
        let scheduled = p < (n + budgets[1]) as usize;
        let offset = 321 * 16 * p;
        let (light, distance) = atlas[offset..offset + 320 * 16].split_at(64 * 16);
        assert_eq!(last == 2 * n, scheduled, "stale observation at slot {p}");
        assert_eq!(light.iter().any(|&v| v != 0), scheduled, "slot {p}");
        if rays < 0. {
            assert!(broad && p < (n - cold_near) as usize && p != 1, "slot {p}");
            reused += 1;
        }
        // Previous fixed distances were zero. Tracing the wall and sky
        // restarts the full-rate period only where geometry was sampled.
        let refresh = scheduled && rays >= 0.;
        assert_eq!(age, if refresh { 0. } else { 180. }, "slot {p}");
        assert_eq!(distance.iter().any(|&v| v != 0), refresh, "slot {p}");
    }
    assert_eq!(reused > 0, broad);
    drop(done);
    drop(ddgi);
    drop(rt);
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}

enum Regional {
    Off,
    Diffuse,
    Reflections,
}

fn check_cascades(
    adaptive: bool,
    scene_lights: bool,
    mode: Regional,
) -> Result<(), Box<dyn Error>> {
    // Keep active probes near an actual surface when no emitter geometry exists.
    let y = if scene_lights { -0.4 } else { -2. };
    let triangles = [[[-4., y, -4.], [-4., y, 4.], [4., y, 4.]]];
    let scene = sashiko_lighting::prepare_opaque_ray_query_scene(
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
    let regional = !matches!(mode, Regional::Off);
    let reflections = matches!(mode, Regional::Reflections);
    tracking = match mode {
        Regional::Off => tracking,
        Regional::Diffuse => tracking.with_regional_history(),
        Regional::Reflections => tracking.with_rough_reflections(),
    };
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
    use sashiko_renderer_pbr::pbr::{LocalLight, PointLight, SpotLight, Sun};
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
    let mut reflected = [false; 2];
    let mut staggered = [false; 2];
    let mut reduced = false;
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
        if regional && frame == 280 {
            // A 3x3x3 level cannot supply three distant voting cells. Inject
            // elapsed time into both clocks after the real probes have settled.
            for offset in [32, 48] {
                g.upload_buffer(
                    "regional release",
                    convergence,
                    offset,
                    &1.25f32.to_le_bytes(),
                )?;
            }
        }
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
            sky: DdgiSky::Ambient([0.; 3]),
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
        // Inspect two idle periods, the release and a scroll replacing both grids.
        let cadence = if regional && ((268..288).contains(&frame) || frame == 364) {
            Some(g.readback_buffer("regional cadence", convergence, 64, sizes[4] - 64)?)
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
        if let Some(token) = cadence {
            let mut bytes = vec![0; sizes[4] as usize - 64];
            done.readback_into(token, &mut bytes)?;
            for (slot, probe) in bytes.as_chunks::<4000>().0.iter().enumerate() {
                let schedule = probe.last_chunk::<16>().unwrap().as_chunks::<4>().0;
                let rays = f32::from_le_bytes(schedule[0]);
                let last = u32::from_le_bytes(schedule[2]);
                if frame == 364 || rays != -1. {
                    assert_eq!(last, frame, "stale observation at slot {slot}");
                } else {
                    assert!(
                        (1..6).contains(&frame.wrapping_sub(last)),
                        "slot {slot} starved"
                    );
                    if frame < 280 {
                        staggered[slot / 27] = true;
                    } else if probe[3972..3976] == 1f32.to_le_bytes() {
                        assert_eq!(frame - last, 1, "missed two light updates at {slot}");
                        reduced = true;
                    }
                }
            }
        }
        if let Some(token) = atlas {
            let mut bytes = vec![0; sizes[3] as usize];
            done.readback_into(token, &mut bytes)?;
            for (slot, probe) in bytes.as_chunks::<{ 321 * 16 }>().0.iter().enumerate() {
                if reflections {
                    for t in probe[64 * 16..256 * 16].as_chunks::<16>().0 {
                        let sum = f32::from_le_bytes(t[12..16].try_into().unwrap());
                        assert!(sum.is_finite() && sum >= 0.);
                        if frame == 364 {
                            assert_eq!(sum, 0., "recycled probe retained radiance");
                        } else {
                            reflected[slot / 27] |= sum > 0.;
                        }
                    }
                }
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
    if reflections {
        assert_eq!(reflected, [true; 2]);
    }
    if regional {
        assert!(
            reduced,
            "expected some quiet active probes to skip an update"
        );
        assert_eq!(
            staggered, [true; 2],
            "neither cascade should stay fully active"
        );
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
    let scene = sashiko_lighting::prepare_opaque_ray_query_scene(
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
                sun: sashiko_renderer_pbr::pbr::Sun::OFF,
                lights: &[],
                frame,
                seed: 73,
                sky: DdgiSky::Ambient([if frame == 55 { 1. } else { 0.2 }; 3]),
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
