//! Exercise the actual panel, picking ray, edit transaction and publisher.
//! The input is the standard valley or its graded variant before adding rocks.
use super::*;
use crate::desktop::studio::rocks::{Command, Setting, Tool};
use sashiko::terrain::{RockInstance, RockKind};
use sashiko_world_cook::terrain::granite::RockPin;
use std::sync::Arc;

pub(super) const LAST: u32 = 64;
pub(super) const PHOTOS: &[u32] = &[4, 6, 7, 10, 13, 18, 23, 26, 29, 33, 42, 46, 49, 51, 56, 64];

#[derive(Default)]
pub(super) struct Trial {
    placed: Option<RockPin>,
    locked: Option<RockPin>,
    picked: Option<u64>,
    old: Option<Arc<sashiko::terrain::RockField>>,
    visible: usize,
    guide: usize,
    before_auto: Option<Digest>,
    pub(super) edits: Vec<(u32, usize, f64)>,
}

fn cursor(p: &RockInstance, s: &Stage) -> Option<[f32; 2]> {
    let lens = s.rt.lens;
    let field = s.rt.ground.rocks.as_ref()?;
    let [right, up, forward] = lens.axes();
    for h in [0.25, 0.1, 0.33, 0.] {
        let v = p.pose.point(Vec3::Y * h) - lens.eye;
        let z = v.dot(forward);
        if z < 0.5 {
            continue;
        }
        let scale = 0.5 * SIZE[1] * camera::FOCAL / z;
        let pos = [
            SIZE[0] * 0.5 + scale * v.dot(right),
            SIZE[1] * 0.5 - scale * v.dot(up),
        ];
        if s.panel.as_ref()?.canvas(pos)
            && field
                .pick(&s.rt.ground.detail, lens.eye, v.normalize_or_zero() * 480.)
                .is_some_and(|(r, _)| r.id == p.id)
        {
            return Some(pos);
        }
    }
    None
}

impl Trial {
    pub(super) fn before(&mut self, n: u32, i: &mut Controls, e: &Editor, s: &Stage) -> Result<()> {
        let panel = s.panel.as_ref().ok_or("expected rock panel")?;
        let pointer = |i: &mut Controls, pos: [f32; 2], down: Option<bool>| -> Result<()> {
            i.cursor = pos.map(|x| x * s.rt.extent[0] as f32 / SIZE[0]);
            if let Some(pressed) = down {
                i.events.push(Input::Pointer(i.cursor, pressed));
            }
            Ok(())
        };
        let brush = |xz: [f32; 2], pressed: Option<bool>, i: &mut Controls| -> Result<()> {
            let p = Panel::project(s.rt.lens, &s.rt.ground.detail, xz)
                .filter(|v| panel.canvas(*v))
                .ok_or_else(|| format!("stroke at {xz:?} hidden at {n}"))?;
            pointer(i, p, pressed)
        };
        let stone = Action::Stone;
        let tool = |t| stone(Command::Tool(t));
        let inc = |p| stone(Command::Set(p, 1));
        let action = match n {
            1 => {
                if e.review.cook().rocks().is_some() {
                    return Err(
                        "rock checks start on the valley before adding a rock library".into(),
                    );
                }
                return Ok(());
            }
            2 => Action::Camera(1),
            3 => Action::Outcrops,
            4 => tool(Tool::Stamp),
            5 | 6 => return brush([6., -2.4], Some(n == 5), i),
            7 | 34 | 52 => Action::History(false),
            8 | 35 => Action::History(true),
            9 | 17 | 27 | 47 => tool(Tool::Select),
            10 | 28 | 48 => {
                let f =
                    s.rt.ground
                        .rocks
                        .as_ref()
                        .ok_or("missing editable rock set")?;
                let (id, pos) = f
                    .instances
                    .iter()
                    .filter(|p| {
                        if n == 10 {
                            Some(p.id) == self.placed.map(|r| r.id)
                        } else {
                            !e.pinned(p.id) && p.kind == RockKind::Wall
                        }
                    })
                    .find_map(|p| cursor(p, s).map(|q| (p.id, q)))
                    .ok_or_else(|| format!("no visible test outcrop at frame {n}"))?;
                self.picked = Some(id);
                pointer(i, pos, Some(true))?;
                return pointer(i, pos, Some(false));
            }
            11 => inc(Setting::Yaw),
            12 => inc(Setting::Tilt),
            13 => inc(Setting::Size),
            14 => tool(Tool::Move),
            15 | 16 => return brush([7.65, -1.4], Some(n == 15), i),
            18 | 26 | 53 | 60 => Action::Publish,
            19 | 43 => tool(Tool::Guide),
            20 => stone(Command::Kind(RockKind::Wall)),
            21 => return brush([13., -22.], Some(true), i),
            22 => return brush([10., -15.], None, i),
            23 => return brush([13., -8.], None, i),
            24 => return brush([15., 4.], Some(false), i),
            29 => stone(Command::Freeze),
            30 => tool(Tool::Reserve),
            31 | 32 => {
                let p = self.locked.ok_or("expected frozen outcrop")?.pose.center;
                return brush([p.x(), p.z()], Some(n == 31), i);
            }
            36 => tool(Tool::Strata),
            37 => inc(Setting::Weather),
            38 => inc(Setting::Strike),
            39 => inc(Setting::Joint),
            40 => return brush([12., -14.], Some(true), i),
            41 => return brush([12.5, -9.], None, i),
            42 => return brush([14., -3.], Some(false), i),
            44 => stone(Command::Browse(1)),
            45 => inc(Setting::Step),
            46 => stone(Command::UpdatePath),
            49 => stone(Command::Remove),
            50 => stone(Command::Restore),
            51 => stone(Command::Generate),
            54 => Action::Reload,
            56 => Action::Camera(5),
            _ => return Ok(()),
        };
        let p = panel
            .center(action)
            .map_err(|_| format!("panel target missing at {n}"))?;
        pointer(i, p, Some(true))?;
        pointer(i, p, Some(false))
    }

    pub(super) fn after(&mut self, n: u32, e: &Editor, s: &Stage, elapsed: Duration) -> Result<()> {
        let field = s.rt.ground.rocks.as_ref();
        let count = field.map_or(0, |r| r.instances.len());
        let cook = e.review.cook();
        if cook.document() != s.active_cook().document()
            || field.map(|r| &r.instances) != cook.rocks().map(|r| &r.instances)
        {
            return Err(format!("terrain and draw field diverged at {n}").into());
        }
        if n >= 29
            && let Some(rock) = self.locked
            && !field.is_some_and(|f| f.instances.iter().any(|i| RockPin::from(i) == rock))
        {
            return Err(format!("lost a locked placement at {n}").into());
        }
        let valid = match n {
            6 => {
                self.placed = e.picked();
                self.placed.is_some() && count == 1 && e.rocks.marked.is_some()
            }
            7 => field.is_none(),
            8 => count == 1 && e.picked() == self.placed,
            10 | 28 | 48 => {
                self.old = field.cloned();
                e.picked().is_some_and(|p| Some(p.id) == self.picked)
            }
            11 => e.picked().is_some_and(|r| r.pose.yaw > 0.),
            12 => e.picked().is_some_and(|r| r.pose.tilt > 0.),
            13 => e.picked().is_some_and(|r| r.pose.size.x() > 1.8),
            16 => e
                .picked()
                .is_some_and(|r| (r.pose.center.x() - 7.65).abs() < 0.1),
            24 => {
                self.guide = count;
                count > 3 && e.guides().len() == 1 && e.guides()[0].path.points.len() >= 3
            }
            29 => {
                self.locked = e.picked();
                self.locked.is_some()
                    && field.is_some_and(|f| {
                        Some(&f.instances) == self.old.as_ref().map(|p| &p.instances)
                    })
            }
            32 => {
                self.visible = count;
                e.reserves().len() == 1 && count < self.guide
            }
            34 => count == self.guide && e.reserves().is_empty(),
            35 => count == self.visible && e.reserves().len() == 1,
            42 => e.patches().first().is_some_and(|b| {
                b.weathering > 0.45 && b.joint_azimuth_deg > 21. && b.joint_spacing_m > 2.35
            }),
            46 => e.guides().len() == 1 && e.guides()[0].step_m > 5.4,
            49 => {
                e.recipe()
                    .is_some_and(|r| r.excluded.last().copied() == self.picked)
                    && field.is_some_and(|f| !f.instances.iter().any(|p| Some(p.id) == self.picked))
            }
            50 => {
                self.before_auto = Some(e.review.data().base);
                field.is_some_and(|f| Some(&f.instances) == self.old.as_ref().map(|p| &p.instances))
            }
            51 => count > 50,
            52 | 54 | 60 => Some(e.review.data().base) == self.before_auto,
            _ => true,
        };
        if !valid {
            return Err(format!(
                "rock editor check at {n} failed with {count} instances, {}",
                e.message
            )
            .into());
        }
        if matches!(n,6..=8|11..=13|16|18|24|26|29|32|34|35|42|46|49..=54|60) {
            self.edits.push((n, count, elapsed.as_secs_f64() * 1e3));
            eprintln!("rock edit {n}: {count} actors, {}", e.message);
        }
        Ok(())
    }
}
