//! One fixed-step simulation for the viewer and the headless example.
use crate::Result;
use sashiko::{
    math::{Pose3, Rotation3, Vec3},
    physics::{
        Bodies, BodyId, BodyKey, BodyKind, ContactChange, PhysicsCapacity, PhysicsConfig,
        PhysicsWorld, WorldSnapshot,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Stack,
    Domino,
    Rain,
    Cloth,
}
pub const SCENES: [Scene; 4] = [Scene::Stack, Scene::Domino, Scene::Rain, Scene::Cloth];
pub const MAX_BOXES: usize = 8 * 8 * 4;
pub const FLOOR: f32 = 30.;
const START: u64 = 90;

pub struct Piece {
    key: BodyKey,
    pub half: Vec3,
    #[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
    pub color: usize,
}

struct Layout {
    initial: WorldSnapshot,
    pieces: Vec<Piece>,
}

fn empty() -> Result<PhysicsWorld> {
    Ok(PhysicsWorld::prepare(PhysicsConfig {
        capacity: PhysicsCapacity {
            bodies: MAX_BOXES + 1,
            pairs: MAX_BOXES * 16,
            contacts: MAX_BOXES * 12,
            joints: 0,
        },
        ..Default::default()
    })?)
}

impl Layout {
    fn build(scene: Scene) -> Result<Self> {
        let mut world = empty()?;
        world.add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(FLOOR, 1., FLOOR),
            BodyKind::Fixed,
        )?;
        let mut pieces = Vec::with_capacity(MAX_BOXES);
        let mut add = |p: Vec3, half: Vec3, yaw: f32, color| -> Result<()> {
            let pose = Pose3::new(p, Rotation3::from_axis_angle(Vec3::Y, yaw)?);
            let (id, _) = world.add_box(
                pose,
                half,
                BodyKind::Dynamic {
                    lock_rotation: false,
                },
            )?;
            pieces.push(Piece {
                key: id.key(),
                half,
                color,
            });
            Ok(())
        };
        match scene {
            Scene::Cloth => {}
            Scene::Stack => {
                // A stepped pyramid, alternating warm and cool courses.
                for row in 0..7 {
                    for x in 0..(9 - row) {
                        let p = Vec3::new(
                            x as f32 - (8 - row) as f32 * 0.5,
                            0.4 + row as f32 * 0.802,
                            0.,
                        );
                        add(
                            p,
                            Vec3::new(0.495, 0.4, 0.49),
                            0.,
                            [0, 1, 2, 3, 1, 2, 3][row],
                        )?;
                    }
                }
            }
            Scene::Domino => {
                for lane in 0..3 {
                    for i in 0..16 {
                        let p = Vec3::new((i as f32 - 7.5) * 0.68, 0.8, (lane as f32 - 1.) * 1.9);
                        add(
                            p,
                            Vec3::new(0.105, 0.8, 0.43),
                            0.,
                            if i == 0 { 3 } else { lane },
                        )?;
                    }
                }
            }
            Scene::Rain => {
                for i in 0..MAX_BOXES {
                    let p = Vec3::new(
                        (i % 8) as f32 - 3.5,
                        3. + (i / 64) as f32 * 1.1,
                        ((i / 8) % 8) as f32 - 3.5,
                    );
                    add(
                        p,
                        Vec3::ONE * 0.32,
                        i as f32 * 0.36,
                        (i * 13 + i / 8 + i / 64) % 4,
                    )?;
                }
            }
        }
        // Include velocities in the snapshot so a click at tick zero is preserved.
        if scene == Scene::Rain {
            for (i, piece) in pieces.iter().enumerate() {
                let id = world.body_id(piece.key).unwrap();
                let p = world.pose(id)?.translation;
                let velocity = Vec3::new(-p.x(), 0., -p.z()) * 0.63;
                world.set_velocity(id, velocity, Vec3::new(1., i as f32 % 5., -1.7))?;
            }
        }
        world.synchronize();
        Ok(Self {
            initial: world.snapshot()?,
            pieces,
        })
    }
}

pub struct Lab {
    pub world: PhysicsWorld,
    pub scene: Scene,
    layouts: [Layout; 4],
    pub cloth: crate::cloth::Display,
    pub impacts: u64,
}

impl Lab {
    pub fn new(scene: Scene) -> Result<Self> {
        let [a, b, c, d] = SCENES.map(Layout::build);
        let mut lab = Self {
            world: empty()?,
            scene,
            layouts: [a?, b?, c?, d?],
            cloth: crate::cloth::Display::new()?,
            impacts: 0,
        };
        lab.select(scene)?;
        Ok(lab)
    }

    pub fn select(&mut self, scene: Scene) -> Result<()> {
        self.world.restore(&self.layouts[scene as usize].initial)?;
        if scene == Scene::Cloth {
            self.cloth.advance(0)?;
        }
        self.scene = scene;
        self.impacts = 0;
        Ok(())
    }

    // A snapshot restore renews the world's handles. Only keys survive.
    pub fn pieces(&self) -> impl ExactSizeIterator<Item = (&Piece, BodyId)> {
        self.layouts[self.scene as usize]
            .pieces
            .iter()
            .map(|p| (p, self.world.body_id(p.key).expect("fixed layout")))
    }

    pub fn awake(&self) -> Result<usize> {
        let mut count = 0;
        for (_, id) in self.pieces() {
            count += usize::from(!self.world.sleeping(id)?);
        }
        Ok(count)
    }

    pub fn tick(&self) -> u64 {
        if self.scene == Scene::Cloth {
            self.cloth.tick
        } else {
            self.world.tick()
        }
    }
    pub fn step(&mut self) -> Result<()> {
        if self.scene == Scene::Cloth {
            return self.cloth.advance(self.cloth.tick + 1);
        }
        let tick = self.world.tick();
        match self.scene {
            Scene::Stack if tick == START => {
                // Remove four supports in opposite directions, then let the
                // solver handle the unsupported courses above the opening.
                for (x, side) in [(-1.5, 1.), (-0.5, -1.), (0.5, 1.), (1.5, -1.)] {
                    self.push(Vec3::new(x + 0.16, 1.39, 4. * side), -Vec3::Z * (8. * side))?;
                }
            }
            Scene::Domino
                if (START..=START + 36).contains(&tick) && (tick - START).is_multiple_of(18) =>
            {
                let lane = ((tick - START) / 18) as usize;
                let (_, id) = self.pieces().nth(16 * lane).unwrap();
                let p = self.world.pose(id)?.translation;
                self.world
                    .impulse_at(id, Vec3::X * 0.38, p + Vec3::Y * 0.65)?;
            }
            _ => {}
        }
        self.world.step()?;
        self.impacts += self
            .world
            .events()
            .iter()
            .filter(|e| e.change == ContactChange::Began)
            .count() as u64;
        Ok(())
    }

    /// Apply a mass-scaled impulse at the actual hit point to excite rotation.
    pub fn push(&mut self, origin: Vec3, delta: Vec3) -> Result<bool> {
        let Some(hit) = self.world.ray(origin, delta, Bodies::All) else {
            return Ok(false);
        };
        let id = hit.collider.body();
        let Some((piece, _)) = self.pieces().find(|(_, body)| *body == id) else {
            return Ok(false);
        };
        let h = piece.half;
        let mass = 8. * h.x() * h.y() * h.z();
        let impulse = (delta.normalize_or_zero() * 9. + Vec3::Y * 3.) * mass;
        self.world.impulse_at(id, impulse, hit.point)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_after_scene_changes() -> Result<()> {
        let mut lab = Lab::new(Scene::Stack)?;
        for scene in [Scene::Stack, Scene::Domino, Scene::Rain] {
            let mut run = || -> Result<u64> {
                lab.select(scene)?;
                let end = match scene {
                    Scene::Stack => 205,
                    Scene::Domino => 480,
                    Scene::Rain => 72,
                    Scene::Cloth => unreachable!(),
                };
                for _ in 0..end {
                    lab.step()?;
                }
                assert!(lab.impacts > 0);
                let positions = lab
                    .pieces()
                    .map(|(_, id)| lab.world.pose(id).unwrap().translation)
                    .collect::<Vec<_>>();
                assert!(positions.iter().all(|p| p.y() > -0.1));
                match scene {
                    Scene::Stack => {
                        assert!(positions.iter().filter(|p| p.z().abs() > 1.).count() >= 4)
                    }
                    Scene::Domino => assert!(
                        [15, 31, 47].iter().all(|&i| positions[i].y() < 0.5),
                        "{:?}",
                        [15, 31, 47].map(|i| positions[i])
                    ),
                    Scene::Rain => assert!(positions.iter().any(|p| p.y() < 1.)),
                    Scene::Cloth => unreachable!(),
                }
                Ok(lab.world.state_hash())
            };
            assert_eq!(run()?, run()?);
        }
        Ok(())
    }

    #[test]
    fn ray_hits_a_box_but_ignores_floor() -> Result<()> {
        let mut lab = Lab::new(Scene::Stack)?;
        assert!(!lab.push(Vec3::new(9., 3., 0.), -Vec3::Y * 4.)?);
        assert!(lab.push(Vec3::new(0.2, 0.65, 4.), -Vec3::Z * 8.)?);
        let (_, id) = lab.pieces().nth(4).unwrap();
        assert!(lab.world.angular_velocity(id)?.length() > 0.);
        Ok(())
    }
}
