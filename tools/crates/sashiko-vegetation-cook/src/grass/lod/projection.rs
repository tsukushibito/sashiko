//! Overhead projection for LOD 5 and the terrain footprint. Never sampled
//! by the five geometric levels. Keep the padded 1024² ground quadrant so
//! existing ground coordinates and mip sampling remain stable.
use super::*;
pub const SIDE: usize = 2048;
const HALF: usize = SIDE / 2;
const PAD: usize = 9;
pub type Surface = [[u8; 4]; 3];
pub struct Atlas {
    pub footprint: Vec<[u8; 4]>,
    pub maps: [Vec<[u8; 4]>; 3],
    pub coverage: f32,
    pub white: f32,
}
const EXTENT: usize = HALF - 2 * PAD;
struct View {
    side: f32,
}
impl View {
    fn project(&self, p: Vec3) -> [f32; 3] {
        [p.x(), p.z() + self.side * 0.5, p.y()]
    }
    fn draw(
        &self,
        a: &Axis,
        depth: &mut [f32],
        maps: &mut [Vec<[u8; 4]>; 3],
        tex: &impl Fn(usize, f32, f32) -> Surface,
    ) {
        let [u, v] = [HALF + PAD; 2];
        let extent = EXTENT as f32;
        let scale = extent / self.side;
        let project = |t| {
            let [x, y, d] = self.project(a.point(t));
            [(x + self.side * 0.5) * scale, y * extent / self.side, d]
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
    tex: impl Fn(usize, f32, f32) -> Surface,
    cancel: impl Fn() -> bool,
) -> Result<Atlas, Error> {
    d.validate()?;
    let mut maps =
        [[68, 90, 39, 0], [128, 128, 178, 68], [177, 163, 224, 255]].map(|p| vec![p; SIDE * SIDE]);
    let mut depth = vec![f32::NEG_INFINITY; SIDE * SIDE];
    let mut footprint = vec![[0u8; 4]; 64 * 64];
    let mut white = 0.;
    let mut coverage = 0.;
    let view = View { side: d.stand.side };
    let settings = d.lod[5];
    for (j, a) in g.axes.iter().enumerate() {
        if j % 256 == 0 && cancel() {
            return Err(Error::Cancelled);
        }
        view.draw(a, &mut depth, &mut maps, &tex);
    }
    let amount = Retention.value(settings, 5);
    let blend = Detail.value(settings, 5);
    let [x, y] = [HALF; 2];
    {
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
    let f = 1. / (HALF * HALF) as f32;
    let [colors, normals, _] = &mut maps;
    for row in y..y + HALF {
        let start = row * SIDE + x;
        for (idx, pixel) in colors[start..start + HALF].iter_mut().enumerate() {
            let k = start + idx;
            let [r, g, _, a] = *pixel;
            if a > 0 {
                coverage += f;
                if r > 190 && g > 180 {
                    white += f;
                }
            }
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
                    + c * w * (1.03 + 0.15 * (amount - 1.))) as u8;
            }
            if d.stand.track > 0. {
                let pos =
                    |i: usize| ((i as f32 + 0.5 - PAD as f32) / EXTENT as f32 - 0.5) * view.side;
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
        }
    }
    Ok(Atlas {
        footprint,
        maps,
        coverage,
        white,
    })
}

pub fn ground(d: &GrassDesign) -> Result<Level, Error> {
    d.validate()?;
    let mut mesh = Mesh::default();
    let a = Vec3::X * (d.stand.side * 0.5);
    let b = Vec3::new(0., 0., d.stand.side * 0.5);
    let uv = |i: usize| [(HALF + PAD + i) as f32 / SIDE as f32; 2];
    quad(
        &mut mesh,
        [-a - b, -a + b, a - b, a + b],
        uv(0),
        uv(EXTENT),
        Vec3::Y,
    );
    Ok(Level {
        cells: vec![Patch {
            center: [0.; 2],
            mesh,
        }],
    })
}
