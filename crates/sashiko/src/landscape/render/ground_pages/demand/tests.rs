use super::*;
use std::collections::HashSet;

fn sample() -> View {
    View {
        uv: [0.5; 2],
        size: [256.; 2],
        height: 0.4,
        yaw: 0.,
        pitch: -0.32,
        extent: [1920, 1080],
        hybrid: false,
        travel: 0.,
    }
}

fn requests(view: View, shape: [u32; 2]) -> io::Result<HashSet<PageKey>> {
    let layout = PageLayout::new(shape, 128, 4, 4)?;
    let expected = layout.at_uv(view.uv, 0).unwrap().xy;
    let mut pages = HashSet::new();
    let focus = view.visit(layout, true, |key, votes| {
        assert!(votes > 0 && key != layout.root());
        let dims = layout.page_dimensions(key.mip).unwrap();
        for i in 0..2 {
            assert!((key.xy[i] as usize) < dims[i]);
            assert!(key.xy[i].abs_diff(expected[i] >> key.mip) <= 15);
        }
        assert!(pages.insert(key));
        Ok(())
    })?;
    assert_eq!(focus, expected);
    Ok(pages)
}

// A return trip reveals near terrain before the most detailed pages can
// all arrive. Model one accepted batch every other frame and sample the
// bottom half of the image on a plane. No rendered pixel data is needed.
#[test]
fn motion_keeps_intermediate_pages_under_backpressure() -> io::Result<()> {
    for streaming in [false, true] {
        check_return_trip(streaming)?;
    }
    Ok(())
}

fn check_return_trip(streaming: bool) -> io::Result<()> {
    use super::super::{BATCH, SLOTS};
    use sashiko_asset::vt::PageTable;
    let layout = PageLayout::new([2048; 2], 128, 4, 4)?;
    let mut table = PageTable::new(layout, SLOTS as u16)?;
    let mut pending = Vec::new();
    let mut last = None;
    let mut previous = None;
    let mut counts = [0u32; 17];
    for tick in 0..=240 {
        let f = 0.5 - 0.5 * (tick as f32 * std::f32::consts::TAU / 240.).cos();
        let v = View {
            uv: [0.5 + (-9.5 + 5. * f) / 256., 0.5 - (3.5 - 6. * f) / 256.],
            height: 0.4 + 1.2 * f,
            yaw: 0.27 - 0.6 * f,
            pitch: -0.32 - 0.2 * f,
            ..sample()
        };
        let predict = if streaming {
            v.tracking(last, previous)
        } else {
            v.ahead(last)
        };
        previous = last.replace(v);
        if tick % 2 == 0 {
            table.begin_requests();
            predict.visit(layout, streaming, |k, w| table.request(k, w))?;
            for t in pending.drain(..) {
                assert!(table.completed(t));
            }
            let limit = if tick == 0 { SLOTS } else { BATCH };
            for _ in 0..limit {
                let Some(t) = table.reserve() else { break };
                assert!(table.submitted(t));
                if tick == 0 {
                    assert!(table.completed(t));
                } else {
                    pending.push(t);
                }
            }
        }
        let (s, c) = v.yaw.sin_cos();
        let (a, b) = v.pitch.sin_cos();
        let focal = 540. * FOCAL;
        let project = |x: f32, y: f32| {
            let distance = v.height / (y * b / focal - a);
            let front = distance * (b + y * a / focal);
            let right = distance * x / focal;
            [
                v.uv[0] + (s * front + c * right) / 256.,
                v.uv[1] + (c * front - s * right) / 256.,
            ]
        };
        for y in (15..540).step_by(60) {
            for x in (-930..960).step_by(60) {
                let (x, y) = (x as f32, y as f32);
                let uv = project(x, y);
                let derivative = |p: [f32; 2]| (p[0] - uv[0]).hypot(p[1] - uv[1]);
                let rho = derivative(project(x + 1., y)).max(derivative(project(x, y + 1.)))
                    * layout.pixels()[0] as f32;
                let key = layout.at_uv(uv, rho.log2().max(0.) as u8).unwrap();
                let (hit, _) = table.lookup(key).unwrap();
                assert!(
                    hit.mip <= key.mip + 2,
                    "tick {tick} at ({x}, {y}) requested {key:?}, got {hit:?}"
                );
                counts[(hit.mip - key.mip) as usize] += 1;
            }
        }
    }
    let total: u32 = counts.iter().sum();
    assert!(total > 0);
    if streaming {
        // The velocity filter can defer fine mips. Most samples still
        // resolve to the desired mip or its immediate parent.
        assert!(counts[2] * 5 < total);
    } else {
        assert!(counts[0] * 3 >= total * 2);
        assert!(counts[2] * 100 < total);
    }
    Ok(())
}

#[test]
fn hybrid_skips_only_near_leaves_and_preserves_transition_and_parents() -> io::Result<()> {
    let shape = [1024; 2];
    let full = requests(sample(), shape)?;
    let hybrid = requests(
        View {
            hybrid: true,
            ..sample()
        },
        shape,
    )?;
    assert!(hybrid.is_subset(&full));
    assert!(full.difference(&hybrid).all(|key| key.mip == 0));
    let near = PageKey::leaf([512, 513]);
    assert!(full.contains(&near) && !hybrid.contains(&near));
    assert!(hybrid.contains(&PageKey::leaf([512, 516])));
    Ok(())
}

#[test]
fn fast_motion_defers_leaves_but_stopping_and_cuts_restore_full_demand() -> io::Result<()> {
    let now = sample();
    let previous = |distance: f32| View {
        uv: [now.uv[0] - distance / now.size[0], now.uv[1]],
        ..now
    };
    let shape = [2048; 2];
    let stationary = |view: View| requests(View { travel: 0., ..view }, shape);
    let fast = now.ahead(Some(previous(0.05)));
    let reduced = requests(fast, shape)?;
    assert!(reduced.is_subset(&stationary(fast)?));
    assert!(reduced.iter().all(|key| key.mip > 0));
    assert!(reduced.iter().any(|key| key.mip == 1));

    // A slower translation drops only the fringe. The same fast translation
    // across larger pages also keeps the finest level.
    let slow = now.ahead(Some(previous(0.01)));
    let inner = requests(slow, shape)?;
    assert!(inner.len() < stationary(slow)?.len());
    assert!(inner.iter().any(|key| key.mip == 0));
    assert!(requests(fast, [1024; 2])?.iter().any(|key| key.mip == 0));

    let hybrid = View {
        hybrid: true,
        ..fast
    };
    assert_eq!(requests(hybrid, shape)?, stationary(hybrid)?);
    let full = requests(now, shape)?;
    assert_eq!(requests(now.ahead(Some(now)), shape)?, full);
    assert_eq!(requests(now.ahead(Some(previous(1.))), shape)?, full);
    Ok(())
}

#[test]
fn fast_tracking_requires_consistent_steps_and_restores_detail_at_rest() -> io::Result<()> {
    let now = sample();
    let past = |metres| View {
        uv: [now.uv[0] - metres / now.size[0], now.uv[1]],
        ..now
    };
    let last = past(5.);
    let tracked = now.tracking(Some(last), Some(past(10.)));
    assert_eq!(tracked.uv, past(-25.).uv);
    let shape = [2048; 2];
    let pages = requests(tracked, shape)?;
    assert!(pages.iter().all(|p| p.mip >= 6));
    assert!(pages.iter().any(|p| p.mip == 6));
    assert!(now.tracking(Some(last), None) == now);
    assert!(now.tracking(Some(last), Some(now)) == now); // reversal
    assert!(now.tracking(Some(last), Some(past(6.))) == now);
    assert!(now.tracking(Some(past(12.)), Some(past(24.))) == now);
    let cut = View { yaw: 0.5, ..now };
    assert!(cut.tracking(Some(last), Some(past(10.))) == cut);
    let stopped = now.tracking(Some(now), Some(last));
    assert_eq!(requests(stopped, shape)?, requests(now, shape)?);
    assert!(requests(stopped, shape)?.iter().any(|p| p.mip == 0));
    Ok(())
}

#[test]
fn walking_prefetch_keeps_the_visible_mip_but_skips_its_outer_halo() -> io::Result<()> {
    // At the predicted centre the two page centres span 1.97 and
    // 2.08 texels per pixel. The second resolves to a parent.
    let now = sample();
    let visible = PageKey::leaf([1024, 1030]);
    let fringe = PageKey::leaf([1026, 1030]);
    let full = requests(now, [2048; 2])?;
    assert!(full.contains(&visible) && full.contains(&fringe));
    let walking = View {
        travel: HORIZON * 1.5 / 60.,
        ..now
    };
    let pages = requests(walking, [2048; 2])?;
    assert!(pages.contains(&visible) && !pages.contains(&fringe));
    assert!(pages.contains(&fringe.parent().unwrap()));
    Ok(())
}

#[test]
fn speed_limit_and_consistency_use_ground_distance_in_every_direction() {
    let now = sample();
    for [x, z] in [[0.6, 0.], [0., -0.6], [0.36, 0.48]] {
        let past = |n: f32| View {
            uv: [0.5 - x * n / 256., 0.5 - z * n / 256.],
            ..now
        };
        let last = past(1.);
        // One step is ambiguous. A second matching step at 36 m/s
        // should work even along an axis (formerly limited to 30 m/s).
        assert!(now.tracking(Some(last), None) == now);
        assert!(now.tracking(Some(last), Some(now)) == now);
        let tracked = now.tracking(Some(last), Some(past(2.)));
        assert!((tracked.travel - 3.).abs() < 0.001);
        assert!(
            tracked
                .uv
                .iter()
                .zip(past(-5.).uv)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
    }
    let half = View {
        uv: [0.5, 0.5 - 0.5 / 256.],
        ..now
    };
    assert_eq!(now.tracking(Some(half), None).travel, 2.5);
}

#[test]
fn streamed_detail_tracks_the_lifetime_of_a_page_and_recovers_after_braking() -> io::Result<()> {
    let shape = [2048; 2];
    let now = sample();
    let full = requests(now, shape)?;
    for (speed, finest) in [(1.5, 0), (6., 2), (24., 4), (36., 4), (120., 5), (300., 6)] {
        let step = speed / 60.;
        let past = |n: f32| View {
            uv: [0.5, 0.5 - step * n / 256.],
            ..now
        };
        let moving = now.tracking(Some(past(1.)), Some(past(2.)));
        let pages = requests(moving, shape)?;
        assert_eq!(
            pages.iter().map(|k| k.mip).min(),
            Some(finest),
            "{speed} m/s"
        );
        assert_eq!(
            requests(now.tracking(Some(now), Some(past(1.))), shape)?,
            full
        );
    }
    // Fully resident source maps retain the original moving footprint.
    let layout = PageLayout::new(shape, 128, 4, 4)?;
    let vehicle = View { travel: 2., ..now };
    let mut unstreamed = HashSet::new();
    vehicle.visit(layout, false, |k, _| {
        unstreamed.insert(k);
        Ok(())
    })?;
    assert!(unstreamed.iter().any(|k| k.mip == 1));
    assert!(requests(vehicle, shape)?.is_subset(&unstreamed));
    Ok(())
}

#[test]
fn cuts_do_not_extrapolate() {
    let v = sample();
    let mut next = v;
    next.uv[0] += 0.1;
    assert!(next.ahead(Some(v)) == next);
    next = v;
    next.yaw += 0.2;
    assert!(next.ahead(Some(v)) == next);
    next = v;
    next.height += 1.;
    assert!(next.ahead(Some(v)) == next);
}

#[test]
fn projection_prioritizes_visible_fine_tiles_and_skips_them_at_altitude() -> io::Result<()> {
    let mut v = sample();
    let front = PageKey::leaf([1024, 1028]);
    let behind = PageKey::leaf([1024, 1019]);
    let shape = [2048; 2];
    let near = requests(v, shape)?;
    assert!(near.contains(&front) && !near.contains(&behind));
    v.yaw = std::f32::consts::PI;
    let turn = requests(v, shape)?;
    assert!(turn.contains(&behind) && !turn.contains(&front));
    v.height = 50.;
    let far = requests(v, shape)?;
    assert!(!far.is_empty() && far.iter().all(|key| key.mip > 0));
    Ok(())
}

#[test]
fn bounded_across_odd_edges_and_maximum_extent() -> io::Result<()> {
    for shape in [[1, 1], [1, 17], [127, 63], [65536, 65535]] {
        for uv in [[0., 0.], [1., 1.], [0.51, 0.5], [-0.1, 1.1]] {
            let v = View {
                uv,
                size: shape.map(|n| n as f32 / 8.),
                ..sample()
            };
            let out = requests(v, shape)?;
            assert!(out.len() < super::super::SLOTS);
            if shape == [1, 1] {
                assert!(out.is_empty())
            }
        }
    }
    Ok(())
}
