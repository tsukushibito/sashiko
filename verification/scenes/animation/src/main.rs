//! Two skeleton pairs and a swept, fixed-target root-motion comparison.
//! The same simulation drives the native viewer and the portable checks.
#[cfg(all(windows, feature = "desktop"))]
mod desktop;
mod lab;
mod trial;

use lab::{Bank, Lab, Mode};
use sashiko::animation::RootMotion;
use std::{num::NonZeroU32, path::PathBuf};

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: sashiko_heap::CountingAllocator<std::alloc::System> =
    sashiko_heap::CountingAllocator::new(std::alloc::System);

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const RATE: NonZeroU32 = NonZeroU32::new(60).unwrap();

/// All resources come from one source. A damaged package must not silently
/// borrow assets from the developer's checkout.
struct Resources(Option<PathBuf>);

impl Resources {
    fn path(&self, package: &str, checkout: &str) -> PathBuf {
        match &self.0 {
            Some(root) => root.join(package),
            None => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../..")
                .join(checkout),
        }
    }

    fn characters(&self) -> PathBuf {
        self.path("characters", "verification/fixtures/characters")
    }
}

fn main() -> Result<()> {
    let root = std::env::current_exe()?.with_file_name("motion-lab");
    let assets = Resources(root.try_exists()?.then_some(root));
    let bank = Bank::load(&assets.characters())?;
    #[cfg(all(windows, feature = "desktop"))]
    if !std::env::args_os().any(|s| s == "--check") {
        return desktop::run(&bank, &assets);
    }
    check(&bank)
}

fn check(bank: &Bank) -> Result<()> {
    let mut lab = Lab::new(bank)?;
    for mode in [Mode::Human, Mode::Quadruped] {
        for index in 0..3 {
            lab.select(mode, index, false)?;
            let mut worst = 0_f32;
            let mut locked = [0_u8; 2];
            let mut limits = 0;
            let mut samples = 0;
            let mut anchors = [[None; 4]; 2];
            for tick in 0..2 * lab.duration() {
                let cycle = (tick / lab.duration()) as f32;
                for (i, (actor, mask)) in lab.pair().iter().zip(&mut locked).enumerate() {
                    for (leg, foot) in actor.feet.feet().enumerate() {
                        if let Some(anchor) = foot.target {
                            if foot.limited {
                                limits += 1;
                                continue;
                            }
                            *mask |= 1 << leg;
                            samples += 1;
                            let first =
                                anchors[i][leg].get_or_insert(anchor + actor.stride * cycle);
                            worst =
                                worst.max((*first - (foot.sole + actor.stride * cycle)).length());
                        } else {
                            anchors[i][leg] = None;
                        }
                    }
                }
                lab.step()?;
            }
            let expected = if mode == Mode::Human { 3 } else { 15 };
            let [a, b] = lab.pair();
            println!(
                "{mode:?} {}  {} / {} joints  {samples} stance samples  {limits} limited  max {worst:.7} m",
                lab.clip_name(),
                a.set.rig().skeleton().joint_count(),
                b.set.rig().skeleton().joint_count()
            );
            if limits != 0 || locked != [expected; 2] || worst >= 0.01 {
                return Err(format!(
                    "{} contact error, planted masks {locked:?}",
                    lab.clip_name()
                )
                .into());
            }
        }
    }
    for index in 0..3 {
        lab.select(Mode::Target, index, false)?;
        let end = lab.duration();
        let mut distance = f64::INFINITY;
        let mut yaw = f64::INFINITY;
        let mut touch = None;
        let mut authored = RootMotion::IDENTITY;
        for _ in 1..end {
            lab.step()?;
            let trial = lab.trial.as_ref().unwrap();
            if lab.tick == trial.end {
                (distance, yaw) = trial.error();
                authored = trial.nominal;
            }
            if let Some(d) = trial.contact_error(&lab.actors[1], lab.tick)
                && touch.replace(d).is_some()
            {
                return Err("duplicate reach".into());
            }
        }
        println!(
            "{}  authored {authored:.3?}  target error {distance:.7} m  {yaw:.5} deg  hand {touch:?} m",
            lab.clip_name()
        );
        if distance >= 0.001 || yaw >= 0.1 || (index == 0 && !touch.is_some_and(|d| d < 0.001)) {
            return Err("failed fixed-target approach".into());
        }
        if index < 2 {
            lab.select(Mode::Target, index, true)?;
            let mut stopped = None;
            let front = lab::WALL_CENTER.z() - lab::WALL_HALF.z();
            for _ in 1..end {
                lab.step()?;
                let trial = lab.trial.as_ref().unwrap();
                let actor = &lab.actors[1];
                for j in 0..actor.set.rig().skeleton().joint_count() {
                    let point = actor.root.transform_point(actor.joint(j));
                    if point.z() >= front && point.y() <= lab::WALL_CENTER.y() + lab::WALL_HALF.y()
                    {
                        return Err(format!(
                            "{} entered the wall on tick {}, joint {j} at {point:?}",
                            lab.clip_name(),
                            lab.tick,
                        )
                        .into());
                    }
                }
                if trial.blocked()
                    && (trial.actual != *stopped.get_or_insert(trial.actual)
                        || trial.touch.is_some())
                {
                    return Err("blocked action did not stop".into());
                }
            }
            let trial = lab.trial.as_ref().unwrap();
            if !trial.blocked()
                || !trial.warp.is_cancelled()
                || trial.actual.translation[2] > f64::from(front - lab::RADIUS)
            {
                return Err("missed capsule obstruction".into());
            }
            println!(
                "{} blocked at {:.3} m",
                lab.clip_name(),
                trial.actual.translation[2]
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exercise_the_same_fixed_ticks_as_the_viewer() -> Result<()> {
        let bank = Bank::load(&Resources(None).characters())?;
        check(&bank)
    }

    #[cfg(feature = "memory-profiling")]
    #[test]
    #[ignore = "process-wide allocator, run alone"]
    fn prepared_switches_and_loops() -> Result<()> {
        let bank = Bank::load(&Resources(None).characters())?;
        let mut lab = Lab::new(&bank)?;
        let mut cycle = || -> Result<()> {
            for mode in [Mode::Quadruped, Mode::Human, Mode::Target] {
                for i in 0..3 {
                    lab.select(mode, i, false)?;
                    for _ in 0..2 * lab.duration() {
                        lab.step()?;
                        std::hint::black_box(&lab);
                    }
                }
            }
            Ok(())
        };
        cycle()?;
        let before = sashiko_heap::HeapSnapshot::now();
        cycle()?;
        let delta = sashiko_heap::HeapSnapshot::now().since(before);
        assert!(delta.is_allocation_free(), "{delta:?}");
        Ok(())
    }
}
