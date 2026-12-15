use super::*;
use crate::Traveller;
use crate::{Phase, dir};
use sashiko::animation::MeshBinding;

pub(super) struct Cast {
    bones: Vec<Transform>,
    skin: MeshBinding,
    hand: usize,
    fingertip: usize,
    suit: Piece,
    joints: SkinPoseId,
    stone: Piece,
    slab: Piece,
    gold: Piece,
    cyan: Piece,
    red: Piece,
    pub(super) ring: Piece,
}
impl Cast {
    #[cfg(feature = "editor")]
    pub(super) fn brush(
        &self,
        focus: Vec3,
        radius: f32,
        layout: &Layout,
        v: &mut Vec<RenderObject>,
    ) {
        for k in 0..48 {
            let a = k as f32 * std::f32::consts::TAU / 48.;
            let x = focus.x() + a.cos() * radius;
            let z = focus.z() + a.sin() * radius;
            let p = Vec3::new(x, layout.height(x, z) + 0.14, z);
            let mut dot = self
                .cyan
                .object(pose(p, Vec3::new(0.09, 0.1, radius * 0.045), a));
            dot.casts_shadow = false;
            v.push(dot);
        }
    }
    pub(super) fn new(
        lib: &mut Library,
        prepared: &mut Vec<RenderObject>,
        binding: MeshBinding,
    ) -> Result<Self> {
        let motion = Traveller::motions();
        let material = lib.paint("traveller", [1.; 3], 0.)?;
        let suit = lib.shape(binding.mesh_data()?, material)?;
        let joints = lib.meshes.create_pose(suit.mesh)?;
        let mut skin = suit.object(Transform::IDENTITY);
        skin.pose = Some(joints);
        prepared.push(skin);
        let rock = lib.paint("cliff_side", [0.69, 0.54, 0.4], 0.)?;
        let slab = lib.shape(cube()?, rock)?;
        let stone = lib.shape(globe(true)?, rock)?;
        let ball = lib.meshes.create(globe(false)?)?;
        let gold = lib.solid(ball, [1., 0.49, 0.065], 23500.)?;
        let cyan = lib.solid(ball, [0.07, 0.89, 1.], 27500.)?;
        let red = lib.solid(ball, [1., 0.05, 0.01], 39500.)?;
        let ring = lib.shape(ring()?, cyan.mat)?;
        for part in [red, gold, cyan, stone, slab, ring] {
            prepared.extend(std::iter::repeat_n(part.object(Transform::IDENTITY), 32));
        }
        Ok(Self {
            bones: vec![Transform::IDENTITY; binding.palette_len()],
            skin: binding,
            hand: motion.endpoint("arm_l")?,
            fingertip: motion.endpoint("touch_l")?,
            suit,
            joints,
            stone,
            slab,
            gold,
            cyan,
            red,
            ring,
        })
    }

    pub(super) fn animate(
        &mut self,
        g: &Game,
        meshes: &mut Meshes,
        v: &mut Vec<RenderObject>,
    ) -> Result<()> {
        let forward = dir(g.traveller.heading());
        let y = Vec3::Y;
        let world = basis(g.player, y.cross(forward), y, forward);
        let t = g.clock as f32 / 60.;
        let pose_data = g.traveller.pose();
        self.skin.write_palette(pose_data, &mut self.bones)?;
        meshes.set_joint_transforms(self.joints, &self.bones)?;
        // In a confined space even the raised orbit may end inside the hood.
        // Keep the animation and the other actors running in that close view.
        let eye = g.view.eye - g.player;
        let nearest = y * eye.y().clamp(0.4, 1.72);
        if (eye - nearest).length() >= 0.85 {
            // The resonance light follows the settled left hand in every pass.
            let socket = |joint| {
                let [x, height, z, _] = pose_data.joint(joint).expect("prepared hand")[3];
                Vec3::from_array(world.transform_point([x, height, z]))
            };
            let flash = g.traveller.resonance;
            let wrist = socket(self.hand);
            let light = wrist + (socket(self.fingertip) - wrist) * (0.28 + 0.72 * flash);
            let size = Vec3::ONE * (0.036 + 0.042 * flash);
            v.push(
                self.cyan
                    .object(pose(light, size, 0.))
                    .with_motion(temporal::MotionId {
                        instance: 1 << 32,
                        generation: 0,
                    }),
            );
            let mut player = self.suit.object(world);
            player.pose = Some(self.joints);
            player.motion = Some(temporal::MotionId {
                instance: 0,
                generation: 0,
            });
            v.push(player);
        }
        // Each group owns a separate counter so conditional parts cannot
        // renumber the following groups during animation.
        let mut counts = [0u32; 64];
        let mut put = |group: usize, part: Piece, p: Vec3, scale: Vec3, a: f32| {
            let instance = ((group as u64) << 32) | u64::from(counts[group]);
            counts[group] += 1;
            v.push(
                part.object(pose(p, scale, a))
                    .with_motion(temporal::MotionId {
                        instance,
                        generation: 0,
                    }),
            );
        };
        let hover = (t * 2.4).sin() * 0.13;
        for (k, p) in BLOOMS.into_iter().enumerate() {
            let earned = g.progress.blooms.contains(k);
            put(
                15,
                if earned || (g.pulse > 0 && g.near(p, 14.)) {
                    self.cyan
                } else {
                    self.stone
                },
                at(p) + y * (1.65 + hover),
                Vec3::new(0.46, 0.98, 0.46),
                t,
            );
        }
        for (k, p) in BELLS.into_iter().enumerate() {
            let cue = g.tune > 0 && MELODY[(180 - g.tune as usize) / 36] == k;
            let h = 0.44 + 0.17 * k as f32;
            put(
                16,
                if cue || g.progress.bridge {
                    self.cyan
                } else {
                    self.gold
                },
                at(p) + y * (0.8 + h),
                Vec3::new(0.39, h, 0.39),
                0.,
            );
        }
        put(
            17,
            if g.progress.canyon {
                self.cyan
            } else {
                self.gold
            },
            at(ALTAR) + y * 1.55,
            Vec3::new(0.45, 0.86, 0.45),
            t,
        );
        if g.progress.bridge {
            put(
                18,
                self.slab,
                platform(g.lift_time),
                Vec3::new(3., 0.25, 2.5),
                0.,
            );
        }
        if !g.progress.relic {
            put(
                19,
                self.slab,
                at(PASS) + y * 2.,
                Vec3::new(4.5, 3., 0.6),
                0.,
            );
            put(
                20,
                if g.progress.seals == 3 {
                    self.gold
                } else {
                    self.stone
                },
                at(RELIC) + y * (1.7 + hover),
                Vec3::ONE * 0.71,
                t,
            );
        }
        if g.progress.relic && !g.progress.returned {
            for z in (-126..=-70).step_by(8) {
                for x in [35.7, 44.3] {
                    let p = at([x, z as f32]) + y * 1.95;
                    put(21, self.cyan, p, Vec3::new(0.12, 0.44, 0.2), 0.);
                }
            }
        }
        let guardian = &g.sentinel;
        let r = dir(guardian.face).cross(y);
        let center = guardian.pos
            + y * (if g.progress.seals == 3 {
                0.4
            } else if guardian.phase == Phase::Exposed {
                1.5
            } else {
                2.8
            } + hover);
        let aura = match guardian.phase {
            Phase::Exposed => self.cyan,
            Phase::Windup => self.red,
            _ => self.gold,
        };
        put(
            22,
            self.stone,
            center,
            Vec3::new(1.1, 1.35, 0.72),
            guardian.face,
        );
        put(
            23,
            self.stone,
            center + y * 1.53,
            Vec3::ONE * 0.58,
            guardian.face,
        );
        put(
            24,
            aura,
            center + y * 1.58 + dir(guardian.face) * 0.57,
            Vec3::new(0.39, 0.09, 0.14),
            guardian.face,
        );
        for k in 0..(3 - g.progress.seals) {
            put(
                25,
                aura,
                center + dir(guardian.face) * 0.77 + y * (0.46 * k as f32 - 0.43),
                Vec3::ONE * 0.21,
                guardian.face,
            );
        }
        for s in [-1., 1.] {
            put(
                26,
                self.stone,
                center + r * (s * 0.55) - y * 1.74,
                Vec3::new(0.5, 1.05, 0.52),
                0.,
            );
            put(
                27,
                self.stone,
                center + r * (s * 1.33) + y * 0.66,
                Vec3::ONE * 0.69,
                t * 0.2,
            );
            let lift = if guardian.phase == Phase::Windup {
                (guardian.ticks as f32 / 53.).min(1.) * 2.55
            } else {
                0.
            };
            put(
                28,
                self.stone,
                center + r * (s * 1.56) + y * (lift - 0.72) + dir(guardian.face) * 0.42,
                Vec3::new(0.52, 0.9, 0.57),
                0.,
            );
        }
        if g.pulse > 0 {
            put(
                29,
                self.ring,
                g.player + y * 0.43,
                Vec3::ONE * (0.2 + (60 - g.pulse) as f32 * 0.23),
                0.,
            );
        }
        if g.beacon > 0 {
            let target = at(g.goal().0);
            put(
                30,
                self.gold,
                target + y * 13.,
                Vec3::new(0.29, 13., 0.29),
                0.,
            );
        }
        Ok(())
    }
}
