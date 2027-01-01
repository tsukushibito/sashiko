//! Timber has lengthwise fibres on the shaft and growth rings on cuts.
//! The second image stores tangent XY, local occlusion and roughness.
use super::*;

fn sat(x: f32) -> f32 {
    x.clamp(0., 1.)
}

// Static contact shadows are part of the wood swatch. A fork bears on
// the sill, and the sill on the treads. Work in metres, following the
// grain even when the treads run lengthwise on the footbridge.
struct Contact {
    centre: [f32; 2],
    half: [f32; 2],
}

impl Contact {
    fn on(lower: &TerrainBlock, upper: &TerrainBlock) -> Option<Self> {
        let [x, height, z] = lower.size;
        let [w, _, l] = upper.size;
        let d = Vec3::from(upper.base) - Vec3::from(lower.base);
        let (s, c) = lower.yaw.sin_cos();
        let a = d.x() * c + d.z() * s;
        let b = d.z() * c - d.x() * s;
        let (u, v, du, dv, hu, hv) = match (lower.finish, upper.finish) {
            (BlockFinish::Log(_), BlockFinish::ForkedPost(_)) if d.y() >= 0. && d.y() < height => {
                (a, b, x, z, w * 0.33, l * 0.33)
            }
            (BlockFinish::CrossPlank(_) | BlockFinish::SplitPlank(_), BlockFinish::Log(_))
                if (d.y() - height).abs() < 0.01 =>
            {
                let (sin, cos) = (upper.yaw - lower.yaw).sin_cos();
                if sin.abs() > 0.001 && cos.abs() > 0.001 {
                    return None;
                }
                let (hu, hv) = if cos.abs() > 0.5 { (l, w) } else { (w, l) };
                (b, a, z, x, hu * 0.5, hv * 0.5)
            }
            _ => return None,
        };
        (u.abs() < du * 0.5 + hu + 0.1 && v.abs() < dv * 0.5 + hv + 0.1).then_some(Self {
            centre: [u, v],
            half: [hu, hv],
        })
    }

    fn coverage(&self, u: f32, v: f32, grain: f32) -> f32 {
        let x = ((u - self.centre[0]).abs() - self.half[0]).max(0.);
        let y = ((v - self.centre[1]).abs() - self.half[1]).max(0.);
        sat(1. - 13. * (x * x + y * y).sqrt() + 0.12 * grain)
    }
}

// Work in the same grain coordinates as the rail mesh. The shaded
// underside bears on the post. Each side of the binding also leaves a
// narrow, darker band on top where hands and sunlight can't polish it.
struct Seat {
    u: f32,
    scale: f32,
}

impl Seat {
    fn on_rail(rail: &TerrainBlock, post: &TerrainBlock) -> Option<Self> {
        let [length, height, width] = rail.size;
        let [x, h, z] = post.size;
        let (level, waist) = match post.finish {
            BlockFinish::ForkedPost(_) => (h * BlockFinish::FORK_SEAT, 0.88),
            _ => return None,
        };
        let delta = Vec3::from(post.base) - Vec3::from(rail.base);
        let (s, c) = rail.yaw.sin_cos();
        let along = delta.x() * c + delta.z() * s;
        let r = x.min(z) * 0.5;
        if (delta.y() + level - height * 0.5).abs() > 0.5 * height
            || (delta.z() * c - delta.x() * s).abs() > 0.5 * width
            || along.abs() > length * 0.5 + r
        {
            return None;
        }
        let centre = 0.5 + along / length;
        let inside = centre - along.signum() * r * waist / length;
        let u = pole_u(centre);
        Some(Self {
            u,
            scale: (pole_u(inside) - u).abs().recip(),
        })
    }

    fn coverage(&self, u: f32, v: f32) -> f32 {
        let d = (u - self.u).abs() * self.scale;
        let across = (v - 0.5).abs();
        let bottom = sat(1.42 - 1.05 * d) * sat(7. * across - 2.22);
        let over = 1. - 3.6 * across * across;
        let rope = sat(1.63 - 3.9 * (d - over).abs()) * sat(1.38 - 4.8 * across);
        bottom.max(rope)
    }
}

pub(super) struct Board<'a> {
    scan: &'a [u8],
    bark: Option<&'a [u8]>,
    tint: [u8; 3],
    scale: [f32; 2],
    offset: [f32; 2],
    knot: [f32; 2],
    check: [f32; 2],
    length: f32,
    width: f32,
    round: bool,
    binding: Option<f32>,
    bleach: f32,
    foot: Option<f32>,
    contacts: Vec<Contact>,
    seats: Vec<Seat>,
}

impl<'a> Board<'a> {
    pub fn new(
        b: &TerrainBlock,
        r: Rect,
        scan: &'a Texture,
        bark: Option<&'a Texture>,
        blocks: &[TerrainBlock],
    ) -> Self {
        let s = seed(b);
        let r01 = |i| unit(s ^ i);
        let w = (r.width - 2 * GUTTER) as f32;
        let h = (r.height - 2 * GUTTER) as f32;
        let log = matches!(b.finish, BlockFinish::Log(_));
        let round = log || matches!(b.finish, BlockFinish::ForkedPost(_));
        let foot = matches!(b.finish, BlockFinish::ForkedPost(_)).then_some(0.09);
        Self {
            scan: &scan.data,
            bark: if round {
                bark.map(|t| t.data.as_slice())
            } else {
                None
            },
            tint: b.tint,
            scale: [w.recip(), h.recip()],
            offset: [1024. * r01(33), 1024. * r01(47)],
            knot: [0.12 + 0.76 * r01(2), 1.85 * r01(3) - 0.4],
            check: [0.15 + 0.7 * r01(12), 0.15 + 0.7 * r01(13)],
            length: if log { b.size[0] } else { b.size[2] },
            width: if log { b.size[2] } else { b.size[0] },
            round,
            binding: match b.finish {
                BlockFinish::ForkedPost(_) => Some(BlockFinish::FORK_SEAT - 0.131),
                _ => None,
            },
            bleach: r01(96) * 1.6 - 0.8,
            foot,
            contacts: blocks.iter().filter_map(|p| Contact::on(b, p)).collect(),
            seats: if log && b.size[0] > b.size[1].max(b.size[2]) {
                blocks.iter().filter_map(|p| Seat::on_rail(b, p)).collect()
            } else {
                Vec::new()
            },
        }
    }

    pub fn sample(&self, x: u32, y: u32) -> Sample {
        let u = (x as f32 + 0.5 - GUTTER as f32) * self.scale[0];
        let v = (y as f32 + 0.5 - GUTTER as f32) * self.scale[1];
        let [a, b] = self.offset;
        let dx = (u - self.knot[0]) * if self.round { 3.2 } else { 10. };
        let dy = v - self.knot[1];
        let x = x as f32 + a;
        let y = y as f32 + b;
        let cloud = noise(x * 0.014, y * 0.046);
        let knot = (dx * dx * 0.54 + dy * dy).sqrt() * (1. + cloud * 0.15);
        let warp = 4.8 * noise(x * 0.008, y * 0.021)
            + 0.92 * cloud
            + 9. * dy / (knot + 0.02) * sat(1. - knot * 3.);
        let across = y + warp;
        let grain = noise(x * 0.05, across * 0.59);
        let i = 4 * ((x as usize & 1023) * 1024 + (across as usize & 1023));
        let value = (self.scan[i] as f32 - 99.) / 99.;
        let pore = noise(x, y);
        let along = u.min(1. - u);
        let cross = v.min(1. - v);
        let rim = if self.round {
            0.
        } else {
            sat(1. - cross * 16. + 0.24 * grain)
        };
        let check_v = self.check[usize::from(u >= 0.5)];
        let check = v - check_v + 0.006 * cloud + 0.013 * noise(x * 0.02, b);
        let split = sat(1.47 - 104. * check.abs() - 10.4 * along + 0.22 * pore);
        let split = if self.foot.is_some() {
            // Short drying checks cut down from the two sawn limbs.
            let f = (check * 4. + along * 0.25).fract().abs();
            split.max(sat(1.8 - 54. * f.min(1. - f) - 7.1 * along + 0.41 * grain))
        } else {
            split
        };
        let tear = sat(4.2 * noise(x * 0.008, across * 0.21) + 0.53 * pore - 2.72)
            * sat(0.66 + cloud + 0.31 * grain);
        let scar = sat(1.22 * noise(x * 0.048 + 0.047 * y, y * 0.079) + 0.35 * grain - 0.57);
        let heart = sat(1.25 - 11.5 * knot);
        let rings = if knot < 0.19 {
            (knot * 222. + pore * 0.56).sin() * sat(1. - knot * 5.4)
        } else {
            0.
        };
        let end = sat(1. - along * 12. + 0.24 * cloud + 0.21 * grain);
        let hand = if !self.seats.is_empty() {
            // The top of the rail is at v=0.5. A burnished crest,
            // broken up by worn facets from the drawknife.
            sat(1.2 - 5. * (v - 0.5).abs() + 0.28 * grain)
        } else {
            0.
        };
        let mut socket = self.foot.map_or(0., |height| {
            sat(1.14 - 6.8 * (u - height) + 0.25 * cloud + 0.14 * grain)
        });
        let moss = sat(socket + 0.68 * cloud + 0.41 * grain + 0.2 * pore - 0.79) * socket;
        if let Some(seat) = self.binding {
            socket = socket.max(sat(1.32 - 16. * (u - seat).abs() + 0.14 * grain));
        }
        for contact in &self.contacts {
            socket = socket.max(contact.coverage(
                (u - 0.5) * self.length,
                (v - 0.5) * self.width,
                grain,
            ));
        }
        for seat in &self.seats {
            socket = socket.max(seat.coverage(u, v));
        }
        // Bark stays on the stem, with worn patches on the side of a
        // branch. A pole has been stripped where the hand slides over it.
        // Use the same sugi as the stand, without a second GPU map.
        let (rind, ridge) = self.bark.map_or((0., 0.), |data| {
            let mask = if self.binding.is_some() {
                sat(1.27 + cloud + 0.57 * grain - 1.22 * scar - 0.72 * end)
            } else {
                sat(0.54 + cloud + 0.41 * grain - 0.5 * hand - 0.7 * end)
            };
            let row = x as usize & 511;
            let col = (y + warp * 0.42) as usize & 511;
            let i = 4 * (row * 512 + col);
            let bark = (data[i + 1] as f32 - 101.) / 94.;
            (mask, mask * bark)
        });
        let dark =
            0.67 * split + 0.28 * rim + 0.20 * end + 0.36 * heart + 0.34 * socket + 0.46 * tear;
        let scuff = hand * 0.64 * (1. - socket);
        let contrast = (1.03 - 0.65 * rind) * value
            + 1.03 * ridge
            + 0.177 * grain
            + 0.095 * pore
            + 0.135 * cloud
            + 0.19 * rings
            + 0.38 * scar;
        let gain = (1. + contrast * (1. - 0.38 * scuff) + 0.145 * scuff) * (1. - dark).max(0.13);
        let silver = 0.5 + self.bleach + 0.68 * cloud + 0.27 * scuff + 0.22 * grain;
        let rgb = std::array::from_fn(|j| {
            let fibre = self.tint[j] as f32
                + [6., 1., -3.][j]
                + [-5., 4.5, 16.][j] * silver
                + [1., 6., 10.][j] * rind;
            ((fibre + [-31., 8., -20.][j] * moss) * gain) as u8
        });
        Sample {
            rgb,
            film: (227. + 21. * cloud + 16. * scuff) as u8,
            relief: (grain * 0.196 + pore * 0.087 + rings * 0.16 + 0.89 * ridge
                - 0.81 * split
                - 0.25 * heart
                - 0.43 * scar
                - 0.46 * tear)
                * (1. - scuff * 0.62),
            slope: [1, 2]
                .map(|j| (self.scan[i + j] as f32 - 128.) * (0.013 - 0.006 * scuff - 0.005 * rind)),
            ao: (255.
                - 100. * rim
                - 98. * split
                - 34. * end
                - 18. * heart
                - 108. * socket
                - 87. * tear
                + 57. * ridge.min(0.)) as u8,
            rough: (195. + 1.44 * (self.scan[i + 3] as f32 - 130.) + 13. * grain + 15. * cloud
                - 58. * scuff
                + 32. * dark
                + 13. * rind) as u8,
        }
    }
}

// Eccentric end grain, interrupted rings and a radial shrinkage crack.
// Two darker cuts serve the drive pegs. The last pair wrap the cordage.
pub(super) fn detail(i: u32, x: u32, y: u32) -> Sample {
    let x = x as f32;
    let y = y as f32;
    let a = i as f32 * 131.;
    let pore = noise(x + a, y);
    let grain = noise(x * 0.18, y * 0.18 + a);
    if i >= 8 {
        // Thirty-five turns lengthwise, three strands round the rope.
        let twist = (x - 8.) * (std::f32::consts::TAU * 35. / 496.)
            + (y - 8. + 2.4 * grain)
                * (std::f32::consts::TAU * 3. / 112.)
                * if i == 8 { 1. } else { -1. };
        let lay = (0.5 + 0.5 * twist.cos()).sqrt();
        let fibre = noise((x + 0.54 * y) * 0.76, y * 0.19);
        let stain = noise(x * 0.038, y * 0.075 + a);
        let value = 0.45 + 0.63 * lay + 0.26 * pore + 0.17 * fibre + 0.12 * grain + 0.16 * stain;
        return Sample {
            rgb: [202., 171., 126.].map(|v| (value * v) as u8),
            film: 214,
            relief: 0.78 * lay + 0.127 * pore + 0.12 * fibre,
            slope: [0.; 2],
            ao: (153. + 102. * lay) as u8,
            rough: (222. + 24. * pore) as u8,
        };
    }
    let (s, c) = (a * 3.21).sin_cos();
    let u = x - 64. + s * 10.;
    let v = y - 64. + c * 14.;
    let r = (u * u + v * v).sqrt() + 1.8 * grain + 0.4 * pore + 3.4 * noise(x * 0.03, y * 0.03 + a);
    let ring = (r * (0.97 + i as f32 * 0.055)).sin();
    let line = u * c + v * s + noise(x * 0.11, y * 0.11) * 2.4;
    let cross = u * s - v * c;
    let check = sat(1.67 - (line + 1.5 * grain).abs()) * sat((cross - 9.) * 0.15);
    let check =
        check.max(sat(1.6 - (cross - 0.39 * line + grain).abs()) * sat((line - 22.) * 0.18));
    let rim = sat((r - 43.) * 0.09);
    let v = 1. + ring * 0.094 + pore * 0.127 + grain * 0.135 - 0.66 * check - 0.24 * rim;
    let tint = if i < 6 {
        [174., 139., 99.]
    } else {
        [117., 86., 54.]
    };
    Sample {
        rgb: tint.map(|t| (t * v) as u8),
        film: 241,
        relief: ring * 0.103 - 0.82 * check + pore * 0.138,
        slope: [0.; 2],
        ao: (255. - 121. * check - 66. * rim) as u8,
        rough: (203. + 16. * pore + 15. * grain) as u8,
    }
}

// Ground-facing joints retain more moisture than the fractured faces.
pub(super) fn granite(x: u32, y: u32, r: Rect, tint: [u8; 3], stone: &Texture) -> Sample {
    let v = (y as f32 - 8.) / (r.height - 16) as f32;
    let x = (r.x + x) as f32;
    let y = (r.y + y) as f32;
    let sample = stone.sample(x * 0.0071 + y * 0.0016, y * 0.0071 - x * 0.0016);
    let pore = noise(x, y);
    let grain = noise(x * 0.34, y * 0.29);
    let seam = noise(x * 0.061, y * 0.069);
    let basin = sat(1.23 - v * 3.4 + 0.42 * seam + 0.29 * grain);
    let patch = noise(x * 0.023, y * 0.034);
    let moss = sat(1.66 * seam + 1.34 * patch + 0.71 * grain + 0.77 * basin + 0.42 * pore - 0.96);
    let joint = sat(1.15 - v.min(1. - v) * 7.5 + 0.19 * seam + 0.15 * grain);
    let gain = (1. + 0.16 * pore + 0.16 * grain + 0.17 * seam + 0.13 * patch)
        * (1. - 0.22 * basin - 0.17 * joint);
    Sample {
        rgb: std::array::from_fn(|k| {
            let hue = tint[k] as f32 + 0.49 * (sample[k] - 125.);
            (hue * gain * (1. - [0.32, 0.11, 0.61][k] * moss)) as u8
        }),
        film: (143. + 72. * basin + 23. * seam) as u8,
        relief: 0.28 * pore + 0.26 * grain + 0.33 * seam + 0.42 * moss + 0.006 * sample[1],
        slope: [0.; 2],
        ao: (255. - 68. * joint - 28. * basin) as u8,
        rough: (213. + 14. * pore + 21. * moss - 34. * basin) as u8,
    }
}
