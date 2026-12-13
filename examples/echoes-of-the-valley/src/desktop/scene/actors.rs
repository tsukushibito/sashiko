use super::*;
use echoes_of_the_valley::{Phase, dir};
use sashiko::animation::LegIk;

pub(super) struct Cast {
    bones: [Transform; BONES],
    suit: Piece,
    joints: SkinPoseId,
    cloth: Piece,
    leather: Piece,
    bag: Piece,
    mask: Piece,
    stone: Piece,
    slab: Piece,
    gold: Piece,
    cyan: Piece,
    red: Piece,
    pub(super) ring: Piece,
    legs: LegIk,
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
    pub(super) fn new(lib: &mut Library, prepared: &mut Vec<RenderObject>) -> Result<Self> {
        let indigo = lib.paint("", [0.032, 0.067, 0.113], 0.)?;
        let suit = lib.shape(costume()?, indigo)?;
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
        let cloth = lib.solid(ball, [0.75, 0.155, 0.032], 0.)?;
        let mask = lib.solid(ball, [0.09, 0.046, 0.027], 0.)?;
        let leather = lib.solid(ball, [0.18, 0.063, 0.017], 0.)?;
        let bag = lib.solid(slab.mesh, [0.24, 0.083, 0.022], 0.)?;
        let ring = lib.shape(ring()?, cyan.mat)?;
        for part in [
            cloth, leather, mask, bag, red, gold, cyan, stone, slab, ring,
        ] {
            prepared.extend(std::iter::repeat_n(part.object(Transform::IDENTITY), 32));
        }
        Ok(Self {
            bones: [Transform::IDENTITY; BONES],
            suit,
            joints,
            cloth,
            leather,
            bag,
            mask,
            stone,
            slab,
            gold,
            cyan,
            red,
            ring,
            legs: LegIk::new(0.445, 0.44)?,
        })
    }

    pub(super) fn animate(
        &mut self,
        g: &Game,
        meshes: &mut Meshes,
        v: &mut Vec<RenderObject>,
    ) -> Result<()> {
        let face = g.motion.facing();
        let f = dir(face);
        let x = f.cross(Vec3::Y);
        let y = Vec3::Y;
        let t = g.clock as f32 / 60.;
        let gait = g.motion.gait();
        let stride = gait.weight;
        let breath = (t * 2.3).sin() * 0.012;
        let roll = gait.roll;
        let hip = g.player + y * (0.924 + 0.025 * gait.bob() - 0.33 * roll);
        let chest = hip + y * (0.36 + breath - roll * 0.12) + f * (0.07 * stride + 0.37 * roll);
        let bones = &mut self.bones;
        bones[0] = pose(hip, Vec3::new(0.198, 0.16, 0.16), face);
        bones[1] = pose(chest, Vec3::new(0.23, 0.35, 0.145), face);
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
        for j in 0..2 {
            let s = 2. * j as f32 - 1.;
            let (swing, lift) = gait.leg(s);
            let thigh = hip + x * (0.103 * s);
            let foot = g.player + x * (0.122 * s) + f * (0.31 * swing - 0.11 * roll);
            let target = gait.plant(
                &g.world.physics,
                foot,
                0.097,
                lift * 0.155,
                if j == 0 { 0.24 } else { 0.08 },
            );
            let leg = self.legs.solve(thigh, target, f).ok_or("leg target")?;
            let shoulder = chest + x * (0.226 * s) + y * 0.16;
            let reach = if j == 1 {
                (g.pulse as f32 / 45.).min(1.)
            } else {
                0.
            };
            let elbow = shoulder - y * 0.285 + f * (-swing * 0.16 + 0.28 * reach) + x * (s * 0.06);
            let wrist =
                elbow + y * (-0.225 + 0.19 * reach) + f * (0.176 - 0.137 * swing + 0.13 * reach);
            let k = 2 + j * 4;
            bones[k] = link(thigh, leg.knee, 0.108, x);
            bones[k + 1] = link(leg.knee, leg.ankle, 0.08, x);
            bones[k + 2] = link(shoulder, elbow, 0.09, x);
            bones[k + 3] = link(elbow, wrist, 0.074, x);
            put(
                1,
                self.leather,
                leg.ankle + f * 0.05,
                Vec3::new(0.089, 0.09, 0.17),
                face,
            );
            put(2, self.mask, wrist, Vec3::ONE * 0.08, face);
            put(
                3,
                self.leather,
                chest + x * (s * 0.136) + f * 0.104,
                Vec3::new(0.024, 0.285, 0.036),
                face,
            );
            if j == 1 {
                put(4, self.cyan, wrist + f * 0.068, Vec3::ONE * 0.058, face);
            }
        }
        let head = chest + y * 0.325 + f * (0.044 + roll * 0.1);
        put(5, self.cloth, head, Vec3::new(0.154, 0.192, 0.17), face);
        put(
            6,
            self.mask,
            head + f * 0.085,
            Vec3::new(0.118, 0.144, 0.12),
            face,
        );
        put(
            7,
            self.cloth,
            head - y * 0.136,
            Vec3::new(0.22, 0.081, 0.205),
            face,
        );
        for side in [-1., 1.] {
            put(
                8,
                self.cyan,
                head + f * 0.196 + x * (0.043 * side) + y * 0.01,
                Vec3::new(0.012, 0.022, 0.01),
                face,
            );
        }
        let bag = chest - f * 0.192 - y * 0.033;
        put(9, self.bag, bag, Vec3::new(0.167, 0.209, 0.084), face);
        put(
            10,
            self.leather,
            bag + y * 0.16 - f * 0.036,
            Vec3::new(0.236, 0.084, 0.108),
            face,
        );
        put(
            11,
            self.gold,
            bag - f * 0.087,
            Vec3::new(0.045, 0.045, 0.013),
            face,
        );
        put(
            12,
            self.cloth,
            bag - x * 0.196 - y * 0.176 - f * (0.06 + 0.055 * (t * 7.).cos()),
            Vec3::new(0.054, 0.285, 0.033),
            face,
        );
        for s in [-1., 1.] {
            put(
                13,
                self.leather,
                bag - f * 0.09 + x * 0.117 * s,
                Vec3::new(0.016, 0.206, 0.009),
                face,
            );
            put(
                14,
                self.gold,
                bag - f * 0.101 + x * 0.117 * s + y * 0.032,
                Vec3::new(0.019, 0.014, 0.008),
                face,
            );
        }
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
        meshes.set_joint_transforms(self.joints, &bones[..BONES])?;
        let mut player = self.suit.object(Transform::IDENTITY);
        player.pose = Some(self.joints);
        player.motion = Some(temporal::MotionId {
            instance: 0,
            generation: 0,
        });
        v.push(player);
        Ok(())
    }
}
