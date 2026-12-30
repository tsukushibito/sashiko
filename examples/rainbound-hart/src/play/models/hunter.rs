use super::*;
use crate::combat::DRAW_TIME;
use crate::{game::foot::Sole, trail::Ground};

impl Art<'_> {
    pub(super) fn hunter(&mut self, h: &Hunter, pitch: f32, ground: &impl Ground) -> Result<()> {
        let (r, f) = (self.right, self.front);
        let step = (h.speed / 2.8).min(1.);
        let wave = -h.gait.sin() * step;
        let dodge = (PI * h.dodge as f32 / EVADE as f32).sin();
        let draw = h.draw as f32 / DRAW_TIME as f32;
        let lift = (draw * 4.)
            .clamp(0., 1.)
            .max((h.release as f32 / 18.).min(1.));
        let slash = (1. - h.slash as f32 / SWING as f32) * PI;
        let down = if h.hp == 0 { 0.63 } else { dodge * 0.32 };
        let lean = 0.08 * step + 0.25 * dodge + 0.12 * (h.hurt as f32 / 78.).powi(6);
        let waist = h.feet + UP * (0.93 + 0.036 * wave.abs() - down);
        let chest = waist + UP * 0.36 + f * lean;
        let head = chest + UP * 0.32 + f * (0.022 + lean * 0.35);
        let coat = if h.hurt > 65 { Red } else { Indigo };
        // A split hakama, tied leggings and straw soles.
        for side in [-1., 1.] {
            let hip = waist + r * (side * 0.105);
            let sole = Sole::at(h, side, ground);
            let ankle = sole.center + UP * sole.lift + sole.normal * 0.061;
            let foot = ankle - sole.tangent * 0.045;
            let reach = (foot - hip).length();
            let flex = (0.46_f32.powi(2) - 0.25 * reach * reach).max(0.0064).sqrt();
            let leg = (foot - hip).normalize_or_zero();
            let bend = (f - leg * leg.dot(f)).normalize_or_zero();
            let knee = (foot + hip) * 0.5 + bend * (flex + down * 0.14);
            self.taper(Navy, knee - UP * 0.035, hip + UP * 0.1, 0.146, 0.175)?;
            self.rod(Cloth, knee, foot, 0.085)?;
            self.rod(Navy, knee - UP * 0.022, knee - UP * 0.105, 0.093)?;
            for (dye, y, x, h, z) in [
                (Ochre, -0.021, 0.079, 0.038, 0.15),
                (Leather, 0., 0.075, 0.051, 0.141),
            ] {
                self.piece(
                    Round,
                    dye,
                    ankle + sole.normal * y,
                    [
                        sole.tangent.cross(sole.normal) * x,
                        sole.normal * h,
                        -sole.tangent * z,
                    ],
                )?;
            }
        }
        self.taper(coat, chest + UP * 0.12, waist - UP * 0.16, 0.256, 0.178)?;
        self.taper(Navy, waist + UP * 0.102, waist - UP * 0.06, 0.226, 0.163)?;
        self.rod(Red, waist + UP * 0.056, waist + UP * 0.012, 0.22)?;
        for side in [-1., 1.] {
            self.rod(
                Cream,
                chest + UP * 0.128 + r * (side * 0.118) + f * 0.185,
                chest + f * 0.241 - UP * 0.054,
                0.027,
            )?;
        }
        self.rod(
            Cloth,
            chest + f * 0.233 - UP * 0.054,
            waist + UP * 0.115 + r * 0.135 + f * 0.146,
            0.031,
        )?;
        self.ball(Skin, chest + UP * 0.166, [0.078, 0.13, 0.073])?;
        self.ball(Skin, head, [0.117, 0.15, 0.122])?;
        self.ball(Hair, head + UP * 0.052 - f * 0.028, [0.137, 0.14, 0.144])?;
        self.ball(Hair, head - f * 0.102, [0.096, 0.119, 0.094])?;
        self.ball(Red, head + UP * 0.11 - f * 0.137, [0.065, 0.046, 0.049])?;
        self.rod(
            Hair,
            head + UP * 0.125 - f * 0.164,
            head + UP * (0.028 + wave * 0.029) - f * 0.298,
            0.069,
        )?;
        for side in [-1., 1.] {
            self.ball(
                Ink,
                head + f * 0.113 + r * (0.052 * side),
                [0.018, 0.009, 0.009],
            )?;
            self.rod(
                Hair,
                head + UP * 0.055 + r * (0.116 * side),
                head - UP * 0.098 + r * (0.106 * side),
                0.033,
            )?;
        }

        // Worn quiver, feather tips and a narrow binding cord.
        let base = waist - f * 0.183 - r * 0.122;
        let rim = chest - f * 0.184 + r * 0.192 + UP * 0.112;
        self.rod(Leather, rim, base, 0.103)?;
        self.rod(Ochre, rim + UP * 0.026, rim - UP * 0.045, 0.108)?;
        for i in -1..=1 {
            let tip = rim + UP * 0.265 + r * (0.118 + i as f32 * 0.054) - f * (0.01 + wave * 0.021);
            self.rod(Ochre, rim + r * (i as f32 * 0.039), tip, 0.011)?;
            self.rod(Cream, tip - r * 0.032 - UP * 0.093, tip, 0.023)?;
        }
        self.rod(Red, base + r * 0.034, base + UP * 0.097 + r * 0.061, 0.089)?;

        let arm = chest + UP * 0.074;
        let aim = f * pitch.cos() + UP * pitch.sin();
        let left = arm - r * 0.263;
        let right = arm + r * 0.263;
        let grip = left
            + (f * (0.16 - wave * 0.19) - UP * 0.528) * (1. - lift)
            + (aim * 0.625 + r * 0.145 + UP * 0.064) * lift;
        let pull = (right - UP * 0.53 + f * (0.056 + wave * 0.24)) * (1. - lift)
            + (arm + UP * 0.059 + r * 0.088 + aim * (0.427 - draw * 0.53)) * lift;
        let hand = if h.slash > 0 {
            right
                + f * (0.19 + slash.sin() * 0.38)
                + UP * (slash.cos() * 0.37)
                + r * (slash.cos() * 0.32)
        } else {
            pull
        };
        for (start, end, side) in [(left, grip, -1.), (right, hand, 1.)] {
            let elbow = (start + end) * 0.5 + r * (0.097 * side)
                - UP * (0.078 - 0.10 * lift)
                - f * (if side > 0. { 0.23 * draw } else { 0. });
            self.rod(coat, start, elbow, 0.118)?;
            self.rod(Cloth, elbow, elbow + (end - elbow) * 0.25, 0.093)?;
            self.rod(Leather, elbow + (end - elbow) * 0.18, end, 0.069)?;
            self.ball(
                if side > 0. { Leather } else { Skin },
                end,
                [0.055, 0.075, 0.062],
            )?;
            for i in 0..3 {
                let stitch = start + (elbow - start) * (0.14 + i as f32 * 0.125) - f * 0.1;
                self.rod(Cream, stitch, stitch - UP * 0.019, 0.009)?;
            }
        }
        // Japanese bow with a long upper limb and a string drawn to the cheek.
        let up = (UP - r * (0.43 - 0.37 * lift) - f * (pitch * lift + 0.46 * (1. - lift)))
            .normalize_or_zero();
        for len in [-0.65, 1.24] {
            let mut a = grip;
            for i in 1..=4 {
                let t = i as f32 / 4.;
                let next = grip + up * (len * t * (1. - draw * 0.10))
                    - aim * (t * t * (0.217 + draw * 0.144));
                self.rod(if i == 1 { Red } else { Ochre }, a, next, 0.02 - t * 0.006)?;
                a = next;
            }
            let nock = if draw > 0. { pull } else { grip - aim * 0.217 };
            self.rod(Cream, a, nock, 0.0036)?;
        }
        if h.draw > 0 {
            self.rod(Ivory, pull, pull + aim * 0.85, 0.011)?;
        }
        let sheath = waist - r * 0.215;
        self.rod(Ink, sheath + f * 0.19, sheath - f * 0.61 - UP * 0.22, 0.046)?;
        if h.slash > 0 {
            let swing = f * slash.sin() + (r * 0.78 + UP * 0.63) * slash.cos();
            self.rod(Steel, hand, hand + swing * 0.93, 0.045)?;
            self.ball(Ochre, hand, [0.094, 0.075, 0.046])?;
        } else {
            self.rod(
                Leather,
                sheath + f * 0.14,
                sheath + f * 0.383 + UP * 0.058,
                0.032,
            )?;
        }
        Ok(())
    }
}
