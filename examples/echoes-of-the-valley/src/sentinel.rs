use crate::{angle, valley::*};
use sashiko::{
    math::Vec3,
    physics::Bodies,
    space::{NavMesh, WalkTriangle},
};

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Phase {
    Stalk,
    Windup,
    Exposed,
    Recover,
}
pub struct Sentinel {
    pub pos: Vec3,
    pub face: f32,
    pub phase: Phase,
    pub ticks: u16,
    pub alert: bool,
    target: Vec3,
    path: NavMesh,
    next: Vec3,
}
impl Default for Sentinel {
    fn default() -> Self {
        Self::new()
    }
}
impl Sentinel {
    pub fn new() -> Self {
        // Cut the columns out of the walkable mesh. The five-metre grid is
        // specific to this arena. Replan regularly while the player is moving.
        let mut points = vec![];
        let mut faces = vec![];
        for j in 0..=12 {
            for i in 0..=12 {
                let x = (i - 6) as f32 * 5.;
                let z = (j - 6) as f32 * 5. - 173.;
                let v = Vec3::new(x, 20., z);
                let a = points.len() as u32;
                points.push(v);
                if j == 12 || i == 12 {
                    continue;
                }
                let mut blocked = false;
                monuments(|p, h| {
                    if (p.x() - x - 2.5).abs() < h.x() + 2.5
                        && (p.z() - z - 2.5).abs() < h.z() + 2.5
                    {
                        blocked = true;
                    }
                });
                if !blocked {
                    for vertices in [[a, a + 1, a + 13], [a + 1, a + 13, a + 14]] {
                        faces.push(WalkTriangle {
                            region: id(v),
                            vertices,
                        });
                    }
                }
            }
        }
        let pos = at(ARENA);
        Self {
            pos,
            phase: Phase::Stalk,
            face: std::f32::consts::PI,
            ticks: 0,
            alert: false,
            path: NavMesh::new(&points, &faces).unwrap(),
            target: pos,
            next: pos,
        }
    }
    fn set(&mut self, p: Phase) {
        self.phase = p;
        self.ticks = 0;
    }
    pub fn recover(&mut self) {
        self.set(Phase::Recover);
    }
    pub fn tick(&mut self, player: Vec3, dodge: u8, world: &Valley) -> bool {
        self.ticks = self.ticks.saturating_add(1);
        let d = player - self.pos;
        match self.phase {
            Phase::Stalk => {
                self.face = angle(d);
                let eye = self.pos + Vec3::Y * 1.5;
                let clear = world.physics.ray(eye, d, Bodies::Fixed).is_none();
                if d.length() < 6. && clear {
                    self.target = player;
                    self.set(Phase::Windup);
                } else if self.alert || (clear && d.length() < 23.) {
                    self.alert = true;
                    if self.ticks % 12 == 1 || clear {
                        self.next = if clear {
                            player
                        } else {
                            self.path
                                .route(self.pos, player, 2., |id| world.active(id))
                                .ok()
                                .and_then(|points| {
                                    points.iter().find(|p| (**p - self.pos).length() > 0.6)
                                })
                                .copied()
                                .unwrap_or(self.pos)
                        };
                    }
                    let v = (self.next - self.pos).normalize_or_zero();
                    let v = Vec3::new(v.x(), 0., v.z());
                    if world
                        .physics
                        .sweep_ball(eye, 0.92, v * 0.15, Bodies::Fixed)
                        .is_none()
                    {
                        self.pos += v * 0.053;
                    }
                }
            }
            Phase::Windup if self.ticks >= 64 => {
                let evaded = (5..=23).contains(&dodge);
                let in_zone = (self.target - player).length() < 3.5;
                self.set(if evaded {
                    Phase::Exposed
                } else {
                    Phase::Recover
                });
                return !evaded && in_zone;
            }
            Phase::Exposed if self.ticks >= 145 => self.recover(),
            Phase::Recover if self.ticks >= 72 => self.set(Phase::Stalk),
            _ => (),
        }
        false
    }
}
