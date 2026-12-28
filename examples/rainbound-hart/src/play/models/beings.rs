use super::*;

impl Art<'_> {
    pub(super) fn straw(&mut self, e: &Enemy) -> Result<()> {
        let (r, f, b) = (self.right, self.front, e.body());
        for side in [-1., 1.] {
            self.rod(
                Leather,
                e.feet + r * (side * 0.5),
                b + r * (side * 0.24) + UP * 0.2,
                0.055,
            )?;
        }
        for (i, (dye, radius)) in [
            (Ochre, 0.71),
            (Cream, 0.62),
            (Ink, 0.48),
            (Ivory, 0.37),
            (Red, 0.21),
            (Cream, 0.064),
        ]
        .into_iter()
        .enumerate()
        {
            let center = b + f * (0.033 * i as f32);
            self.rod(dye, center, center + f * 0.035, radius)?;
        }
        Ok(())
    }

    pub(super) fn beast(&mut self, e: &Enemy, tick: u64) -> Result<()> {
        let (r, f) = (self.right, self.front);
        let hart = e.kind == Kind::Hart;
        let s = if hart { 1. } else { 0.56 };
        let fur = if e.flash > 0 {
            Cream
        } else if hart {
            Ivory
        } else {
            Loam
        };
        let belly = if hart { Pearl } else { Ochre };
        let walk = if e.moving { 1. } else { 0. };
        let breath = (tick as f32 * 0.059).sin();
        let body = e.body() + UP * (0.025 * s * breath + e.gait.sin().abs() * walk * 0.05);
        self.ball(fur, body, [0.38 * s, 0.45 * s, 1.04 * s])?;
        self.ball(
            belly,
            body - UP * (0.147 * s),
            [0.34 * s, 0.345 * s, 0.85 * s],
        )?;
        self.ball(fur, body + f * (0.59 * s), [0.38 * s, 0.48 * s, 0.44 * s])?;
        self.ball(fur, body - f * (0.68 * s), [0.37 * s, 0.429 * s, 0.42 * s])?;
        for side in [-1., 1.] {
            for end in [-1., 1.] {
                let stride = walk * side * end;
                let swing = e.gait.sin() * stride;
                let lift = (e.gait.cos() * stride).max(0.);
                let hip = body + r * (0.215 * s * side) + f * (0.62 * s * end);
                let hoof = e.feet
                    + r * (0.212 * s * side)
                    + f * ((0.71 * end + 0.42 * swing) * s)
                    + UP * ((0.074 + lift * 0.246) * s);
                let knee =
                    (hip + hoof) * 0.5 + f * ((0.17 * end + swing * 0.12) * s) + UP * (s * 0.069);
                let ankle = hoof + UP * (0.21 * s) - f * (0.064 * s);
                self.rod(fur, hip, knee, 0.191 * s)?;
                self.rod(belly, knee, ankle, 0.089 * s)?;
                self.rod(fur, ankle, hoof, 0.058 * s)?;
                self.ball(
                    Ink,
                    hoof + f * (0.042 * s),
                    [0.071 * s, 0.066 * s, 0.11 * s],
                )?;
            }
        }
        let bob = if e.motion == Motion::Windup {
            -0.14
        } else {
            0.
        };
        let head = if hart {
            e.brow()
        } else {
            body + f * 0.725 + UP * (0.241 + bob)
        };
        let muzzle = head + f * (0.35 * s) - UP * (0.166 * s);
        self.rod(fur, body + f * (0.606 * s), head, 0.338 * s)?;
        self.ball(fur, head, [0.22 * s, 0.242 * s, 0.302 * s])?;
        self.rod(belly, head, muzzle, 0.193 * s)?;
        self.ball(
            Ink,
            muzzle + f * (0.042 * s),
            [0.103 * s, 0.069 * s, 0.096 * s],
        )?;
        for side in [-1., 1.] {
            let ear = head + r * (0.135 * side * s) + UP * (0.11 * s);
            self.taper(
                fur,
                ear,
                ear + r * (side * s * if hart { 0.287 } else { 0.094 }) + UP * (0.262 * s)
                    - f * (0.077 * s),
                0.111 * s,
                0.063 * s,
            )?;
            self.ball(
                Ink,
                head + r * (0.172 * side * s) + f * (0.161 * s) + UP * (0.027 * s),
                [0.044 * s, 0.046 * s, 0.046 * s],
            )?;
        }
        let base = body - f * s + UP * (0.139 * s);
        self.rod(
            belly,
            base,
            base - f * (if hart { 0.21 } else { 0.43 }) - UP * 0.255 + r * (breath * 0.072),
            0.145 * s,
        )?;
        if hart {
            self.antlers(e)?;
        }
        Ok(())
    }

    fn antlers(&mut self, e: &Enemy) -> Result<()> {
        let (r, f, p) = (self.right, self.front, e.brow());
        for sign in [-1., 1.] {
            let x = r * sign;
            let a = p + x * 0.124 + UP * 0.154;
            let b = p + x * 0.39 + UP * 0.411 - f * 0.146;
            let c = p + x * 0.627 + UP * 0.75 - f * 0.24;
            let d = p + x * 1.12 + UP * 0.972 - f * 0.386;
            let color = if e.hp == 0 || (e.hp == 1 || e.hp == 2 && sign < 0.) {
                Ivory
            } else {
                Horn
            };
            self.rod(color, a, b, 0.086)?;
            self.rod(color, b, c, 0.067)?;
            self.rod(color, c, d, 0.048)?;
            self.rod(color, d, d + UP * 0.303 - x * 0.06, 0.035)?;
            self.rod(color, b, b + UP * 0.39 + f * 0.35, 0.044)?;
            self.rod(color, c, c + UP * 0.48 + x * 0.12 + f * 0.156, 0.046)?;
            self.rod(color, c, c + UP * 0.33 - x * 0.26, 0.039)?;
            self.rod(
                color,
                (c + d) * 0.5,
                (c + d) * 0.5 + UP * 0.282 - f * 0.25,
                0.034,
            )?;
        }
        for slot in 1..=e.hp {
            let k = e.curse(slot);
            let dir = (UP * 0.98 + r * if slot == 3 { -0.54 } else { 0.41 } - f * 0.24)
                .normalize_or_zero();
            let tail = k + dir * 0.64;
            self.rod(Ink, k - dir * 0.234, tail, 0.031)?;
            self.taper(Ink, tail, tail - dir * 0.25, 0.094, 0.052)?;
            self.rod(Red, tail - dir * 0.128, tail - dir * 0.163, 0.073)?;
            self.ball(Ink, k, [0.149, 0.158, 0.154])?;
            if e.motion == Motion::Recover && e.hp == slot {
                self.ball(Knot, k + f * 0.078, [0.164, 0.164, 0.143])?;
                self.ball(Foam, k + f * 0.21, [0.067, 0.07, 0.052])?;
            }
            if slot == 1 {
                for side in [-1., 1.] {
                    self.rod(Ink, k, k + r * (0.61 * side) - UP * 0.15, 0.033)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn spirit(&mut self, e: &Enemy, tick: u64) -> Result<()> {
        let (r, f) = (self.right, self.front);
        let mud = e.kind == Kind::Mud;
        let body = if e.flash > 0 {
            Red
        } else if mud {
            Clay
        } else {
            Navy
        };
        let shade = if mud { Loam } else { Hair };
        let raise = match e.motion {
            Motion::Windup => 1.,
            Motion::Charge => (e.time as f32 / 34.).min(1.),
            _ => 0.,
        };
        let swing = if e.moving { e.gait.sin() } else { 0. };
        let lean = if mud { 0.19 } else { 0.028 }
            + if e.motion == Motion::Recover {
                0.24
            } else {
                0.
            };
        let hips = e.feet + UP * 0.87;
        let bust = hips + UP * (0.485 + 0.021 * (tick as f32 * 0.06).sin()) + f * lean;
        let head = bust + UP * 0.331 + f * lean;
        self.taper(
            body,
            bust + UP * 0.081,
            hips - UP * 0.21,
            if mud { 0.396 } else { 0.326 },
            0.25,
        )?;
        for side in [-1., 1.] {
            let knee = hips + r * (side * 0.163) - UP * 0.43 + f * (swing * 0.208 * side + 0.13);
            let foot = e.feet + r * (side * 0.2) + UP * 0.075 + f * (swing * 0.32 * side);
            self.rod(body, hips + r * (side * 0.127), knee, 0.168)?;
            self.rod(shade, knee, foot, 0.119)?;
            self.ball(shade, foot, [0.111, 0.086, 0.18])?;
            let shoulder = bust + r * (side * 0.343);
            let elbow =
                shoulder + r * (side * 0.117) - UP * 0.343 + f * (0.12 - 0.103 * side * swing);
            let raise = if mud || side > 0. {
                raise
            } else {
                0.18 * raise
            };
            let hand = elbow
                + f * (0.26 + 0.137 * raise)
                + UP * (if mud { -0.52 } else { -0.154 } + 0.94 * raise);
            self.rod(body, shoulder, elbow, if mud { 0.193 } else { 0.146 })?;
            self.rod(shade, elbow, hand, 0.117)?;
            self.ball(body, hand, [0.106, 0.131, 0.114])?;
            self.ball(
                Ink,
                head + r * (side * 0.074) + f * 0.146,
                [0.034, 0.044, 0.026],
            )?;
            if !mud {
                for i in 0..4 {
                    let offset = UP * (i as f32 * 0.08);
                    self.panel(
                        if i == 1 { Red } else { Ink },
                        shoulder + UP * 0.127 - offset,
                        [0.142, 0.035, 0.239],
                    )?;
                    self.panel(
                        body,
                        hips + UP * 0.084 + r * (side * 0.17) - offset,
                        [0.15, 0.036, 0.222],
                    )?;
                }
                if side > 0. {
                    let end = hand + f * (1.04 - 0.76 * raise) + UP * (raise * 1.1 - 0.21);
                    self.rod(Steel, hand, end, 0.047)?;
                    self.ball(Ochre, hand + f * 0.11, [0.099, 0.083, 0.074])?;
                }
            }
        }
        self.ball(if mud { Clay } else { Skin }, head, [0.16, 0.196, 0.162])?;
        if mud {
            self.rod(
                Moss,
                bust - r * 0.342 + UP * 0.12,
                bust - r * 0.21 + UP * 0.269,
                0.071,
            )?;
            self.ball(Loam, head - r * 0.072 + UP * 0.11, [0.084, 0.091, 0.134])?;
        } else {
            self.ball(Hair, head + UP * 0.092 - f * 0.045, [0.18, 0.146, 0.184])?;
            self.rod(Hair, head - f * 0.132, head - f * 0.29 - UP * 0.44, 0.111)?;
            // Riveted brow, neck lames and a torn cheek guard.
            self.ball(Navy, head + UP * 0.132, [0.214, 0.152, 0.212])?;
            self.panel(Ink, head + UP * 0.08 + f * 0.066, [0.234, 0.024, 0.19])?;
            self.panel(Ochre, head + UP * 0.14 + f * 0.208, [0.038, 0.051, 0.018])?;
            for side in [-1., 1.] {
                self.panel(
                    Navy,
                    head + r * (0.184 * side) - f * 0.033 - UP * 0.036,
                    [0.045, if side > 0. { 0.153 } else { 0.098 }, 0.131],
                )?;
            }
            self.ball(Leather, head + f * 0.093 - UP * 0.09, [0.13, 0.096, 0.091])?;
            let crest = bust - r * 0.126 + f * 0.205;
            self.ball(Cream, crest, [0.071, 0.071, 0.033])?;
            self.ball(Red, crest + f * 0.032, [0.035, 0.035, 0.012])?;
        }
        Ok(())
    }
}
