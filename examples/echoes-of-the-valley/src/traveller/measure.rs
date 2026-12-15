//! Run alone with --ignored --test-threads=1 --nocapture. The allocator
//! counts all threads, so a concurrent test would invalidate the interval.
use super::*;
use sashiko::{
    animation::LocalPose,
    physics::{BodyKind, CapsuleMotor},
    space::MotionInput,
};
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
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    world.add_box(
        Pose3::from_translation(-Vec3::Y),
        Vec3::new(100., 1., 100.),
        BodyKind::Fixed,
    )?;
    let mut driver = ThirdPerson::new(
        CapsuleMotor::new(0.32, 1.78, 0.38, 0.85, 0.36)?,
        0.,
        MotionSettings::default(),
        Traveller::roll(),
    )?;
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
