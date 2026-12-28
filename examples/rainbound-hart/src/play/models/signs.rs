use super::*;
use crate::{
    combat::Hit,
    trail::{Chapter, heading},
};

impl Art<'_> {
    pub(super) fn signs(&mut self, game: &Game) -> Result<()> {
        let h = &game.hunter;
        let time = game.ticks as f32 / 60.;
        let near = game.near;
        let goal = game.trail.goal(game.chapter);
        let returning =
            near > goal || (near == goal && matches!(game.chapter, Chapter::Chase | Chapter::Hart));
        if game.chapter != Chapter::Rain {
            let marks = &game.trail.marks;
            let start = if returning {
                goal.max(near.saturating_sub(14))
            } else {
                near.saturating_sub(2)
            };
            let end = if returning {
                (near + 2).min(marks.len() - 1)
            } else {
                goal.min(near + 14)
            };
            for (i, mark) in marks.iter().enumerate().take(end + 1).skip(start) {
                let ahead = mark.direction * if returning { -1. } else { 1. };
                self.actor(1_000 + i as u64 * 8, heading(ahead));
                self.shadow = false;
                let center =
                    mark.feet + self.right * (if i % 2 == 0 { 0.13 } else { -0.13 }) + UP * 0.019;
                let glint = (time * 4. - i as f32 * 0.7).sin();
                for side in [-1., 1.] {
                    let hoof = center + self.right * (side * 0.053);
                    self.ball(Water, hoof, [0.047, 0.017, 0.139])?;
                    self.ball(
                        Foam,
                        hoof + UP * 0.015 + ahead * 0.042,
                        [0.021, 0.007, 0.066],
                    )?;
                }
                if glint > 0. || game.focus {
                    self.ball(
                        Foam,
                        center + UP * (0.28 + 0.071 * glint),
                        [0.023, 0.045, 0.023],
                    )?;
                }
            }
        }
        for (n, e) in game.foes.iter().enumerate() {
            if (e.hp == 0 && (e.motion != Motion::Peace || spread(game) >= 1.))
                || e.feet.distance_squared(h.feet) > 70. * 70.
            {
                continue;
            }
            if e.motion == Motion::Windup {
                self.actor(5_000 + 64 * n as u64, e.yaw);
                self.shadow = false;
                let count = if e.kind == Kind::Hart { 19 } else { 5 };
                for j in 1..=count {
                    let p = e.feet + e.forward() * (j as f32 * 0.86);
                    let y = (h.feet.y() - p.y()) * (j as f32 / count as f32);
                    self.panel(Red, p + UP * (0.12 + y), [0.055, 0.022, 0.28])?;
                }
            }
            if e.kind == Kind::Hart {
                self.actor(6_000, 0.);
                self.shadow = false;
                // A narrow, moving curtain: deterministic strands fall around the
                // stag, leaving the rest of the valley sunlit until the last knot.
                let wet = spread(game);
                for j in 0..94 {
                    let seed = j as f32;
                    let a = seed * 2.39996;
                    let radius = 0.4 + (1.73 + wet * 10.) * ((seed + 0.5) / 94.).sqrt();
                    let x = a.cos() * radius;
                    let z = a.sin() * radius;
                    let y = (seed * 1.7583 - time * (7.4 + (j % 7) as f32 * 0.39)).rem_euclid(7.9);
                    let p = e.feet + Vec3::new(x - y * 0.047, y, z);
                    let end = p + Vec3::new(-0.027, 0.37 + 0.09 * (j % 4) as f32, 0.);
                    self.rod(
                        if j % 3 == 0 { Ivory } else { Foam },
                        p,
                        end,
                        0.009 - 0.007 * wet,
                    )?;
                }
            }
        }
        for (i, arrow) in game.arrows.iter().enumerate() {
            self.actor(7_000 + i as u64 * 4, heading(arrow.velocity));
            let d = arrow.velocity.normalize_or_zero();
            self.rod(Ochre, arrow.tip - d * 0.91, arrow.tip, 0.019)?;
            self.rod(Cream, arrow.tip - d * 0.87, arrow.tip - d * 0.684, 0.041)?;
            self.ball(Foam, arrow.tip, [0.036; 3])?;
        }
        if let Some((hit, p, remaining)) = game.feedback {
            self.actor(8_000, 0.);
            self.shadow = false;
            let life = f32::from(hit.duration());
            let t = 1. - remaining as f32 / life;
            for i in 0..14 {
                let a = i as f32 * 2.39996;
                let d = Vec3::new(a.cos(), (i % 5) as f32 * 0.36, a.sin());
                let pos = p + d * t * 1.6 - UP * (t * t);
                self.ball(
                    if hit == Hit::Cleanse { Foam } else { Ochre },
                    pos,
                    [0.034 * (1. - t); 3],
                )?;
            }
        }
        Ok(())
    }
}
