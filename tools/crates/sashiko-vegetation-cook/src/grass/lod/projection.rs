//! Three sets of projected clumps and a vertical projection in one texture.
//! Sample unlit blade maps, not colours from an already lit render.
use super::*;
pub const SIDE: usize = 2048;
const HALF: usize = SIDE / 2;
const PAD: usize = 9;
pub type Surface = [[u8; 4]; 3];
pub struct Atlas {
    pub footprint: Vec<[u8; 4]>,
    pub maps: [Vec<[u8; 4]>; 3],
    pub coverage: [f32; 3],
    pub white: [f32; 3],
}
struct View {
    offset: [usize; 2],
    axis: usize,
    count: usize,
    pitch: usize,
    span: f32,
    height: f32,
    side: f32,
    level: usize,
}
impl View {
    fn new(index: usize, side: f32, height: f32) -> Self {
        let count = match index {
            0 | 1 => side as usize * 2,
            2 => side as usize,
            _ => 1,
        };
        let span = match index {
            0 | 1 => 0.91,
            2 => 1.35,
            _ => side,
        };
        Self {
            offset: [(index % 2) * HALF, (index / 2) * HALF],
            axis: index,
            count,
            pitch: HALF / count,
            span,
            height: if index == 3 { side } else { height },
            side,
            level: 3 + index.saturating_sub(1),
        }
    }
    fn cell(&self, origin: Vec3) -> [usize; 2] {
        [origin.x(), origin.z()]
            .map(|v| ((v + self.side * 0.5) * self.count as f32 / self.side).floor() as usize)
            .map(|i| i.min(self.count - 1))
    }
    fn anchor(&self, ij: [usize; 2]) -> [f32; 2] {
        ij.map(|i| ((i as f32 + 0.5) / self.count as f32 - 0.5) * self.side)
    }
    fn base(&self, ij: [usize; 2]) -> [usize; 2] {
        std::array::from_fn(|i| self.offset[i] + ij[i] * self.pitch + PAD)
    }
    fn extent(&self) -> usize {
        self.pitch - 2 * PAD
    }
    fn project(&self, p: Vec3) -> [f32; 3] {
        match self.axis {
            1 => [-p.z(), p.y(), p.x()],
            3 => [p.x(), p.z() + self.span * 0.5, p.y()],
            _ => [p.x(), p.y(), p.z()],
        }
    }
    fn draw(
        &self,
        a: &Axis,
        depth: &mut [f32],
        maps: &mut [Vec<[u8; 4]>; 3],
        tex: &impl Fn(usize, f32, f32) -> Surface,
    ) {
        let ij = self.cell(a.origin);
        let [x, z] = self.anchor(ij);
        let origin = Vec3::new(x, 0., z);
        let [u, v] = self.base(ij);
        let extent = self.extent() as f32;
        let scale = extent / self.span;
        let project = |t| {
            let [x, y, d] = self.project(a.point(t) - origin);
            [(x + self.span * 0.5) * scale, y * extent / self.height, d]
        };
        let mut p = project(0.);
        let segments = if a.part == Part::Leaf { 9 } else { 2 };
        for j in 1..=segments {
            let q = project(j as f32 / segments as f32);
            let steps = ((q[0] - p[0]).abs().max((q[1] - p[1]).abs()).ceil() as usize).max(1);
            for i in 0..steps {
                let f = i as f32 / steps as f32;
                let t = (j as f32 - 1. + f) / segments as f32;
                let x = p[0] + (q[0] - p[0]) * f;
                let y = p[1] + (q[1] - p[1]) * f;
                let d = p[2] + (q[2] - p[2]) * f;
                if !(0.0..extent).contains(&x) || !(0.0..extent).contains(&y) {
                    continue;
                }
                let radius = (a.width * scale * 0.42 * (1. - t * t * 0.75)).min(5.) as usize;
                let center = (v + y as usize) * SIDE + u + x as usize;
                for k in 0..=2 * radius {
                    let index = center + k - radius;
                    if d <= depth[index] {
                        continue;
                    }
                    let mut sample = tex(
                        a.tile as usize,
                        (k as f32 + 0.5) / (2 * radius + 1) as f32,
                        t,
                    );
                    if sample[0][3] < 84 {
                        continue;
                    }
                    let normal = self.project(a.side);
                    sample[1][0] = (128. + normal[0] * 55.) as u8;
                    sample[1][1] = (128. + normal[2] * 36.) as u8;
                    sample[1][2] = (sample[1][2] as f32 * (a.ambient + t * (1. - a.ambient))) as u8;
                    sample[0][3] = 255;
                    depth[index] = d;
                    for m in 0..3 {
                        maps[m][index] = sample[m]
                    }
                }
            }
            p = q;
        }
    }
}

pub fn bake(
    d: &GrassDesign,
    g: &GrassSkeleton,
    height: f32,
    tex: impl Fn(usize, f32, f32) -> Surface,
    cancel: impl Fn() -> bool,
) -> Result<Atlas, Error> {
    d.validate()?;
    let mut maps =
        [[68, 90, 39, 0], [128, 128, 178, 68], [177, 163, 224, 255]].map(|p| vec![p; SIDE * SIDE]);
    let mut depth = vec![f32::NEG_INFINITY; SIDE * SIDE];
    let mut footprint = vec![[0u8; 4]; 64 * 64];
    let mut white = [0.; 3];
    let mut coverage = [0.; 3];
    for i in 0..4 {
        let view = View::new(i, d.stand.side, height);
        let l = view.level;
        let settings = d.lod[l];
        let keep = if l == 5 {
            1.
        } else {
            Plumes.value(settings, l)
        };
        for (j, a) in g.axes.iter().enumerate() {
            if j % 256 == 0 && cancel() {
                return Err(Error::Cancelled);
            }
            if matches!(a.part, Part::Silk | Part::Culm) && unit(a.plant, 181) >= keep {
                continue;
            }
            view.draw(a, &mut depth, &mut maps, &tex);
        }
        let amount = Retention.value(settings, l);
        let blend = Detail.value(settings, l);
        let [x, y] = view.offset;
        if l == 5 {
            // Downsample premultiplied, before the opaque studio soil is added.
            for (j, texel) in footprint.iter_mut().enumerate() {
                let mut sum = [0u32; 3];
                let mut n = 0;
                for row in 0..16 {
                    let start = (y + (j / 64) * 16 + row) * SIDE + x + j % 64 * 16;
                    for p in &maps[0][start..start + 16] {
                        if p[3] > 0 {
                            n += 1;
                            for k in 0..3 {
                                sum[k] += p[k] as u32;
                            }
                        }
                    }
                }
                for k in 0..3 {
                    texel[k] = (sum[k] / n.max(1)) as u8;
                }
                texel[3] = (n as f32 * amount * (0.4 + blend * 0.56)) as u8;
            }
        }
        let f = if l == 3 { 0.5 } else { 1. } / (HALF * HALF) as f32;
        let [colors, normals, _] = &mut maps;
        for row in y..y + HALF {
            let start = row * SIDE + x;
            for (idx, pixel) in colors[start..start + HALF].iter_mut().enumerate() {
                let k = start + idx;
                let [r, g, _, a] = *pixel;
                if a > 0 {
                    coverage[l - 3] += f;
                    if r > 190 && g > 180 {
                        white[l - 3] += f;
                        // Subpixel silk only fills part of a card texel. Limit
                        // bright contributions to the projected fibre area.
                        if l < 5 {
                            let alpha = if l == 3 { 0.70 } else { 0.54 };
                            for (c, base) in [70., 93., 45.].into_iter().enumerate() {
                                pixel[c] = (pixel[c] as f32 * alpha + base * (1. - alpha)) as u8;
                            }
                        }
                    }
                }
                if l == 5 {
                    // The far surface is opaque, including between the leaves.
                    let noise = unit(d.seed, k as u64) - 0.5;
                    let w = if a == 0 {
                        0.
                    } else {
                        (amount * (0.4 + blend * 0.56)).min(1.)
                    };
                    for (channel, base) in [65., 69., 39.].into_iter().enumerate() {
                        let c = pixel[channel] as f32;
                        pixel[channel] = (base * (1. + noise * 0.36) * (1. - w)
                            + c * w * (1.03 + 0.15 * (amount - 1.)))
                            as u8;
                    }
                    if d.stand.track > 0. {
                        let pos = |i: usize| {
                            ((i as f32 + 0.5 - PAD as f32) / view.extent() as f32 - 0.5) * view.side
                        };
                        let pressure = d.stand.pressure_at(pos(idx), pos(row - y), noise * 0.07);
                        for (c, soil) in [101., 72., 45.].into_iter().enumerate() {
                            pixel[c] = (pixel[c] as f32 * (1. - pressure)
                                + soil * (1. + noise * 0.42) * pressure)
                                as u8;
                        }
                    }
                    pixel[3] = 255;
                    normals[k][3] = 0;
                    // Avoid vertical clump normals on the far horizontal substrate.
                    normals[k][0] = (128. + (normals[k][0] as f32 - 128.) * 0.28) as u8;
                    normals[k][1] = (128. + (normals[k][1] as f32 - 128.) * 0.28) as u8;
                } else if a > 0 {
                    if amount < 1. && unit(d.seed, k as u64) > amount {
                        pixel[3] = 0;
                        coverage[l - 3] -= f;
                        if r > 190 && g > 180 {
                            white[l - 3] -= f;
                        }
                    } else {
                        pixel[3] = (amount * 196.) as u8;
                    }
                }
            }
        }
    }
    Ok(Atlas {
        footprint,
        maps,
        coverage,
        white,
    })
}

/// The four corners store a tuft's placement and material coordinates.
/// Only the ground footprint (level 5) is rendered as a flat quad.
pub fn frames(d: &GrassDesign, height: f32, l: usize) -> Result<Level, Error> {
    d.validate()?;
    if !(3..=5).contains(&l) {
        return Err(Error::Invalid("invalid projection level"));
    }
    let mut mesh = Mesh::default();
    let side = d.stand.side;
    for i in match l {
        3 => 0..2,
        4 => 2..3,
        _ => 3..4,
    } {
        let view = View::new(i, side, height);
        for z in 0..view.count {
            for x in 0..view.count {
                let [cx, cz] = view.anchor([x, z]);
                let p = Vec3::new(cx, 0., cz);
                let uv = |extra: usize| view.base([x, z]).map(|v| (v + extra) as f32 / SIDE as f32);
                let lo = uv(0);
                let hi = uv(view.extent());
                if l == 5 {
                    let a = Vec3::X * (side * 0.5);
                    let b = Vec3::new(0., 0., side * 0.5);
                    quad(&mut mesh, [-a - b, -a + b, a - b, a + b], lo, hi, Vec3::Y);
                    continue;
                }
                let key = (z * view.count + x) as u64;
                let density = Detail.value(d.lod[l], l);
                let copies = if l == 4 { 3 } else { 1 };
                for copy in 0..copies {
                    if unit(d.seed ^ key, 300 + i as u64 + copy * 13) >= density {
                        continue;
                    }
                    // Each projection samples its own root and orientation.
                    // Do not pair orthogonal copies at the same grid point.
                    let seed = d.seed ^ key ^ ((i as u64 + 1) << 32) ^ (copy << 48);
                    let yaw = std::f32::consts::TAU * unit(seed, 404);
                    let offset = if l == 3 { 0.38 } else { 0.82 };
                    let p =
                        p + Vec3::new(unit(seed, 501) - 0.5, 0., unit(seed, 510) - 0.5) * offset;

                    let (sn, cs) = yaw.sin_cos();
                    let a = Vec3::new(cs, 0., -sn) * (view.span * 0.5);
                    let tilt = Vec3::new(sn, 0., cs) * (0.09 + unit(seed, 405) * 0.25);
                    let b = (Vec3::Y + tilt) * view.height;
                    let n = Vec3::new(sn, 2.8, cs).normalize_or_zero();
                    let mut points = [p - a, p - a + b, p + a, p + a + b];
                    // Keep both the projection and its perpendicular spread
                    // on the same shoulder. Sliding along the track normal
                    // leaves the edge's component parallel to the track intact.
                    if d.stand.track > 0. && d.stand.pressure > 0. {
                        let stand = &d.stand;
                        let (s, c) = stand.direction.to_radians().sin_cos();
                        let sign = stand.track_distance(cx, cz).signum();
                        let depth = 0.54 * view.span * (sn * c - cs * s).abs();
                        let edge = stand.track * 0.39 * stand.pressure + depth;
                        let flatten = 1. - stand.pressure_at(cx, cz, 0.) * 0.85;
                        for v in &mut points {
                            let offset = stand.track_distance(v.x(), v.z()) * sign;
                            let shift = (edge - offset).max(0.) * sign * stand.pressure;
                            *v = Vec3::new(v.x() + shift * c, v.y() * flatten, v.z() - shift * s);
                        }
                    }
                    quad(&mut mesh, points, lo, hi, n);
                }
            }
        }
    }
    let cells = if mesh.indices.is_empty() {
        Vec::new()
    } else {
        vec![Patch {
            center: [0.; 2],
            mesh,
        }]
    };
    Ok(Level { cells })
}
