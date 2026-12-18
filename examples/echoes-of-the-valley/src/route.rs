//! Reproducible controller input for the integration test and the real window.
//! No teleporting, progress edits or privileged interactions.
use crate::{Game, Input, Phase, angle, dir, valley::*, wrap};
use sashiko::math::Vec3;

#[derive(Default)]
pub struct Pilot {
    pub east_first: bool,
    stage: usize,
    wait: u16,
}
impl Pilot {
    fn go(g: &Game, site: Site) -> Input {
        let offset = at(site) - g.player;
        let yaw = angle(offset);
        let rel = wrap(yaw - g.yaw);
        let turn = rel.clamp(-0.06, 0.06);
        let (x, z) = (rel - turn).sin_cos();
        Input {
            walk: [x, z],
            look: [turn, (0.27 - g.pitch).clamp(-0.01, 0.01)],
            run: true,
            ..Default::default()
        }
    }
    pub fn step(&mut self, g: &Game) -> Input {
        let p = g.progress;
        let mut i = Input::default();
        if p.won || g.dead > 0 {
            return i;
        }
        if p.returned {
            if g.near(CAMP, 3.) {
                i.use_item = true;
            } else {
                return Self::go(g, CAMP);
            }
        } else if p.relic {
            if self.stage < 2 && !g.near([40., -149.], 1.) {
                return Self::go(g, [40., -149.]);
            }
            self.stage = 2;
            return Self::go(g, RETURN);
        } else if p.seals == 3 {
            if g.near(RELIC, 3.) {
                i.use_item = true;
            } else {
                return Self::go(g, RELIC);
            }
        } else if p.unlocked() {
            // Approach the central aisle from the south.
            if self.stage == 0 && g.player.x() > 5. && g.player.z() > -100. {
                return Self::go(g, [0., -38.]);
            }
            if self.stage == 0 && !g.near([0., -132.], 1.) {
                return Self::go(g, [0., -132.]);
            }
            self.stage = 1;
            if g.near(RELIC, 4.) {
                i.use_item = true;
            }
            match g.sentinel.phase {
                Phase::Windup => {
                    i.dodge = g.sentinel.ticks == 50;
                    i.walk = [0., if i.dodge { 1. } else { 0. }];
                }
                Phase::Exposed if (g.sentinel.pos - g.player).length() < 6. => i.echo = true,
                _ => {
                    let n = g.sentinel.pos;
                    if (n - g.player).length() > 3.8 {
                        return Self::go(g, [n.x(), n.z()]);
                    }
                    i.look[0] = wrap(angle(n - g.player) - g.yaw).clamp(-0.06, 0.06);
                }
            }
            if g.sentinel.phase == Phase::Windup {
                let f = dir(g.yaw);
                let d = (g.sentinel.pos - g.player).normalize_or_zero();
                if i.dodge {
                    i.walk = [d.dot(Vec3::new(-f.z(), 0., f.x())), d.dot(f)];
                }
            }
        } else if let Some(bloom) = p.blooms.next_missing()
            && (!self.east_first || p.canyon)
        {
            let target = BLOOMS[bloom];
            if !g.near(target, 2.) {
                return Self::go(g, target);
            }
            if g.pulse == 0 {
                i.echo = true;
            } else {
                i.use_item = true;
            }
        } else if !p.bridge {
            if self.wait == 0 {
                if !g.near(BELLS[1], 2.) {
                    return Self::go(g, BELLS[1]);
                }
                i.echo = true;
                self.wait = 1;
            } else if g.tune == 0 {
                let target = BELLS[MELODY[g.note]];
                if !g.near(target, 2.) {
                    return Self::go(g, target);
                }
                i.use_item = true;
            }
        } else if !g.lifted {
            if g.player.z() > 22. || (g.player.x() - 160.).abs() > 1. {
                return Self::go(g, [160., 21.6]);
            }
            if g.player.z() > 18.6 && (g.player.z() < 20.8 || platform(g.lift_time).z() > 17.5) {
                return Self::go(g, [160., 18.]);
            }
        } else if g.player.z() < 4. || platform(g.lift_time).z() < 2.3 {
            if !g.near(ALTAR, 2.) {
                return Self::go(g, ALTAR);
            }
            i.use_item = true;
        }
        i
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_orders_and_checkpoint_recovery() {
        for east_first in [false, true] {
            let mut g = Game::new(Default::default());
            if east_first {
                g.weather = crate::weather::ValleyWeather::new(crate::weather::Playback::day());
            }
            let reference = crate::weather::ValleyWeather::new(g.weather.playback());
            let start = g.player;
            let mut controller = Pilot {
                east_first,
                ..Default::default()
            };
            let mut restarted = false;
            for tick in 0..24000 {
                let i = controller.step(&g);
                while !g.tick(i) {
                    assert_eq!(g.environment(), reference.at(tick));
                    std::thread::yield_now();
                }
                // Probe the starting cell even while it is unloaded. The pilot
                // takes two routes and the hero's clock restarts midway.
                let expected = reference.at(tick + 1);
                assert_eq!(g.environment().sample(start), expected.sample(start));
                assert_eq!(g.environment().sample(g.player), expected.sample(g.player));
                if g.progress.seals == 1 && !restarted {
                    let saved = crate::journey::Journey::checkpoint(&g);
                    g = Game::with_weather(
                        saved.progress,
                        crate::streaming::Streams::new(),
                        saved.weather,
                    );
                    assert_eq!(g.environment(), expected);
                    restarted = true;
                }
                if g.progress.won {
                    break;
                }
            }
            assert!(
                g.progress.won && restarted,
                "order={east_first} {:?} {:?} hp={} note={} platform={} riding={} phase={:?} guard={:?}",
                g.progress,
                g.player,
                g.hp,
                g.note,
                g.lift_time,
                g.lifted,
                g.sentinel.phase,
                g.sentinel.pos
            );
        }
    }
}
