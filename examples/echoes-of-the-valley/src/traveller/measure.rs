//! Run alone with --ignored --test-threads=1 --nocapture. The allocator
//! counts all threads, so a concurrent test would invalidate the interval.
use super::{assets::SAMPLE_LIMIT, *};
use sashiko::animation::{AnimationLibrary, MotionManifest};
use sashiko::{animation::LocalPose, space::MotionInput};
use sashiko_heap::HeapSnapshot;
use std::{hint::black_box, mem::size_of, time::Instant};

fn stats(ns: &mut [u128]) -> (u128, u128) {
    ns.sort_unstable();
    (ns[ns.len() / 2], ns[(ns.len() * 95).div_ceil(100) - 1])
}

fn loading() -> Result<()> {
    let local = std::env::var_os("SASHIKO_TEST_TRAVELLER").map(std::path::PathBuf::from);
    for selection in [&["stroll"][..], &[]] {
        let mut samples = [0; 31];
        let budget = SAMPLE_LIMIT;
        let mut poses = 0;
        let mut bytes = 0;
        let mut requested = 0;
        for elapsed in &mut samples {
            let mut n = 0;
            let before = HeapSnapshot::now();
            let start = Instant::now();
            let mut library = AnimationLibrary::new(budget);
            let set = if let Some(path) = &local {
                let data = std::fs::read(path.join("traveller.json"))?;
                library.prepare(&MotionManifest::parse(&data)?, selection, |key| {
                    let b = std::fs::read(path.join(key))?;
                    n += b.len();
                    Ok(b)
                })?
            } else {
                library.prepare(
                    &MotionManifest::parse(include_bytes!(concat!(
                        env!("OUT_DIR"),
                        "/traveller.json"
                    )))?,
                    selection,
                    |key| {
                        let b = embedded(key)?;
                        n += b.len();
                        Ok(b)
                    },
                )?
            };
            *elapsed = start.elapsed().as_nanos();
            requested = HeapSnapshot::now().since(before).events[..3]
                .iter()
                .map(|e| e.bytes)
                .sum::<u64>();
            poses = budget - library.remaining_samples();
            bytes = n;
            black_box(&set);
        }
        let (p50, p95) = stats(&mut samples);
        println!(
            "load {selection:?} bytes={bytes} local_bytes={} requested={requested} p50={p50} p95={p95} ns",
            poses * size_of::<LocalPose>()
        );
    }
    if let Some(folder) = &local {
        // Include reference clock compatibility and preparing the search
        // features. No warmed cache or process singleton is reused here.
        let mut samples = [0; 15];
        let mut requested = 0;
        for elapsed in &mut samples {
            let before = HeapSnapshot::now();
            let start = Instant::now();
            let data = assets::Assets::playable(folder)?;
            *elapsed = start.elapsed().as_nanos();
            requested = HeapSnapshot::now().since(before).events[..3]
                .iter()
                .map(|event| event.bytes)
                .sum::<u64>();
            black_box(&data);
        }
        let (p50, p95) = stats(&mut samples);
        println!("playable requested={requested} p50={p50} p95={p95} ns");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Work {
    Single,
    Layers,
    Planted,
}

#[test]
#[ignore = "isolated allocation check and fixed-tick timing"]
fn traveller_cost() -> Result<()> {
    loading()?;
    let (world, mut driver) = super::tests::level_ground()?;
    let mut start = Vec3::ZERO;
    driver.step(&world, &mut start, MotionInput::default(), None, |_| true);
    assert!(driver.support().is_some());
    let walk = Traveller::motions().clip("stroll")?;
    for work in [Work::Single, Work::Layers, Work::Planted] {
        for count in [1, 16, 64, 256] {
            let mut actors: Vec<_> = (0..count).map(|_| (Traveller::new(0.), start)).collect();
            let mut times = [0; 512];
            let mut events = [Notification::MovementMarker(0); 8];
            let mut frame = |tick: usize| -> Result<()> {
                for (i, (a, position)) in actors.iter_mut().enumerate() {
                    let t = tick + i * 7;
                    let echo = t.is_multiple_of(54);
                    let velocity = Vec3::new(
                        (t as f32 * 0.032).sin() * 0.7,
                        0.,
                        -3.8 - (t as f32 * 0.021).cos() * 1.6,
                    );
                    let travel = velocity / 60.;
                    *position += travel;
                    match work {
                        Work::Single => walk.sample_at(t as u64, RATE).evaluate(&mut a.pose)?,
                        Work::Layers => {
                            a.actor.advance(
                                a.actor.tick() + 1,
                                velocity.length(),
                                if echo { &[RESONATE] } else { &[] },
                                &mut events,
                            )?;
                            let base = a.base.advance(
                                [-velocity.x(), -velocity.z()],
                                true,
                                0.,
                                a.actor.locomotion().sample().0,
                            )?;
                            a.local.mix(&[(base.sample(), 1.)])?;
                            a.actor.apply_layers(&mut a.local)?;
                            a.local.sample().evaluate(&mut a.pose)?;
                        }
                        // Consume already resolved motion, including real ray queries on a flat surface.
                        Work::Planted => {
                            black_box(a.advance(
                                &world,
                                *position,
                                &driver,
                                MotionStep {
                                    travel,
                                    started_dodge: false,
                                },
                                echo,
                            )?);
                        }
                    }
                    black_box(&a.pose);
                }
                Ok(())
            };
            for t in 0..64 {
                frame(t)?;
            }
            let before = HeapSnapshot::now();
            for (t, slot) in times.iter_mut().enumerate() {
                let start = Instant::now();
                frame(t + 64)?;
                *slot = start.elapsed().as_nanos();
            }
            let delta = HeapSnapshot::now().since(before);
            let (p50, p95) = stats(&mut times);
            println!(
                "{work:?} {count} p50={p50} p95={p95} ns heap={:?}",
                delta.events.map(|e| e.calls)
            );
            assert!(delta.is_allocation_free(), "{delta:?}");
        }
    }
    Ok(())
}

/// Check the transient action paths as well as the steady gait benchmark.
/// No asset I/O, terrain streaming, or render work occurs in the interval.
#[test]
#[ignore = "isolated allocation check for changing controller input"]
fn traveller_action_heap() -> Result<()> {
    let (world, mut driver) = super::tests::level_ground()?;
    let mut position = Vec3::ZERO;
    let mut actor = Traveller::new(0.);
    let mut jump = false;
    let mut roll = false;
    let mut turn = false;
    let mut echo = false;
    for _ in 0..8 {
        let delta = driver.step(&world, &mut position, MotionInput::default(), None, |_| {
            true
        });
        actor.advance(&world, position, &driver, delta, false)?;
    }
    let before = HeapSnapshot::now();
    for tick in 0..512 {
        let t = tick % 256;
        let input = MotionInput {
            axes: match t {
                0..40 => [0., 0.4],
                40..96 => [0., 1.],
                96..199 => [0., -1.],
                _ => [0., 0.],
            },
            sprint: (56..132).contains(&t),
            jump: t == 44,
            dodge: t == 148,
            ..Default::default()
        };
        let input = actor.balance(&world, position, &driver, input);
        let delta = driver.step(&world, &mut position, input, None, |_| true);
        actor.advance(&world, position, &driver, delta, t == 188)?;
        jump |= actor.state() == TravelState::Airborne;
        roll |= driver.roll_tick().is_some();
        turn |= actor.turn.active();
        echo |= actor.resonance == 1.;
        black_box(actor.pose());
    }
    let delta = HeapSnapshot::now().since(before);
    assert!(jump && roll && turn && echo);
    assert!(delta.is_allocation_free(), "{delta:?}");
    println!("actions 512 ticks heap={:?}", delta.events.map(|e| e.calls));

    // Time only the animation tick that makes each decision, including
    // the search, blend, balance and IK. Count heap activity for the
    // entire run, including movement, interruptions and repeated resets.
    let mut times = [[0; 128]; 3];
    let before = HeapSnapshot::now();
    for i in 0..times[0].len() {
        let camera_yaw = driver.facing();
        driver.reset();
        actor.reset(camera_yaw);
        position = Vec3::ZERO;
        let amount = if i % 3 == 0 { 0.4 } else { 1. };
        let cut = 54 + i % 17;
        let stop = cut + 47;
        for tick in 0..stop + 32 {
            let axes = if tick < 8 || tick >= stop {
                [0.; 2]
            } else if tick < cut {
                [0., amount]
            } else {
                [0., -amount]
            };
            let input = MotionInput {
                axes,
                camera_yaw,
                sprint: i % 3 == 2,
                ..Default::default()
            };
            let input = actor.balance(&world, position, &driver, input);
            let step = driver.step(&world, &mut position, input, None, |_| true);
            let start = Instant::now();
            actor.advance(&world, position, &driver, step, false)?;
            let elapsed = start.elapsed().as_nanos();
            if let Some(k) = [8, cut, stop].iter().position(|&t| t == tick) {
                assert!(actor.turn.transfer_speed().is_some());
                assert_eq!(actor.turn.active(), k == 1);
                times[k][i] = elapsed;
            }
            black_box(actor.pose());
        }
    }
    let delta = HeapSnapshot::now().since(before);
    assert!(delta.is_allocation_free(), "{delta:?}");
    println!(
        "transitions (start, reverse, stop) p50/p95 ns {:?} heap={:?}",
        times.each_mut().map(|t| stats(t)),
        delta.events.map(|e| e.calls)
    );
    Ok(())
}
