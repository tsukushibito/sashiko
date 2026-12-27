//! Species material banks shared across all seeds. The bark height field
//! wraps on both axes. Leaf veins, cutout, transmitted light and tangent
//! perturbations are rasterised together, with no fixed sun direction.
mod sprays;
use super::{ATTACH, CELLS, Species};
use crate::{cooked::TreeMap, unit};

pub type Pixels = Vec<[u8; 4]>;

pub struct Bank {
    pub bark: Pixels,
    pub normal: Pixels,
    pub orm: Pixels,
    pub twigs: Pixels,
    pub detail: Pixels,
}

pub fn bake(species: Species) -> Bank {
    let (bark, normal, orm) = bark(species);
    let (twigs, detail) = sprays::atlas(species);
    Bank {
        bark,
        normal,
        orm,
        twigs,
        detail,
    }
}

fn tone(c: f32) -> u8 {
    c.round().clamp(0., 255.) as u8
}

fn grid(x: i32, y: i32, columns: i32, rows: i32) -> u64 {
    ((y.rem_euclid(rows) * columns + x.rem_euclid(columns)) as u64) ^ ((columns as u64) << 32)
}
fn noise(x: f32, y: f32, columns: i32, rows: i32) -> f32 {
    let value = |x, y| unit(grid(x, y, columns, rows), 51);
    let (x, y) = (x * columns as f32, y * rows as f32);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let curve = |t: f32| t * t * (3. - 2. * t);
    let (u, v) = (curve(x - i as f32), curve(y - j as f32));
    let line = |k| value(i, k) * (1. - u) + value(i + 1, k) * u;
    (line(j) * (1. - v) + line(j + 1) * v) - 0.5
}

fn fissures(u: f32, v: f32, n: i32, m: i32) -> (f32, f32) {
    let x = u * n as f32;
    let y = v * m as f32;
    let mut first = 10.;
    let mut second = 10.;
    let mut id = 0;
    let a = x.floor() as i32;
    let b = y.floor() as i32;
    for j in b - 1..=b + 1 {
        for i in a - 1..=a + 1 {
            let key = grid(i, j, n, m);
            let dx = i as f32 + 0.13 + 0.74 * unit(key, 1) - x;
            let dy = j as f32 + 0.09 + 0.82 * unit(key, 2) - y;
            let d = dx * dx + dy * dy;
            if d < first {
                second = first;
                first = d;
                id = key;
            } else if d < second {
                second = d;
            }
        }
    }
    (second.sqrt() - first.sqrt(), unit(id, 399) - 0.5)
}

fn bark(species: Species) -> (Pixels, Pixels, Pixels) {
    let n = TreeMap::Bark.side();
    let mut base = Vec::with_capacity(n * n);
    let mut orm = Vec::with_capacity(n * n);
    let mut height = Vec::with_capacity(n * n);
    let (plates, rows, color, depth) = match species {
        Species::Konara => (25, 6, [98., 92., 82.], 1.0),
        Species::Sugi => (46, 3, [118., 78., 55.], 0.95),
        Species::Arakashi => (29, 17, [90., 89., 76.], 0.13),
        Species::Yamatsutsuji => (32, 6, [100., 72., 57.], 0.52),
    };
    for y in 0..n {
        for x in 0..n {
            let (s, t) = (x as f32 / n as f32, y as f32 / n as f32);
            let curl = noise(s, t, 8, 5) * 0.042
                + noise(s, t, 21, 13) * 0.016
                + noise(s, t, 53, 26) * 0.006;
            let fine = noise(s, t, 156, 88) * 0.004;
            let u = s + curl + fine + noise(s, t, 107, 54) * 0.0027;
            let v = t
                + noise(s, t, 18, 6) * 0.12
                + noise(s, t, 66, 29) * 0.043
                + noise(s, t, 144, 78) * 0.011;
            let (gap, flake) = fissures(u, v, plates, rows);
            let (split, chip) = fissures(u + 0.37 * curl, t + fine, plates * 3, rows * 3);
            let fibres = noise(u, t, 186, 20) + 0.71 * noise(u, v, 241, 68);
            let coarse = noise(u, t, 32, 11);
            let grain = unit((x + y * n) as u64, 608) - 0.5;
            let width = 4.25 + coarse * 1.98 + fibres * 1.45;
            let groove = (1. - gap * width).clamp(0., 1.).powf(1.52);
            let fissure = (1. - split * 5.6).clamp(0., 1.);
            let crack = depth * (groove * 0.89 + fissure * (0.29 + chip * 0.26));
            let moss = (noise(s, t, 9, 8) + noise(s, t, 57, 56) * 0.53 + grain * 0.34 - 0.21)
                .clamp(0., 0.5)
                * 2.;
            let lichen = (noise(s, t, 17, 19) + noise(s, t, 73, 75) * 0.69 + grain * 0.27 - 0.31)
                .clamp(0., 0.23)
                * 4.;
            let k =
                (0.26 + depth * 0.74) * (flake * 39. + chip * 13. + fibres * 34. + coarse * 19.);
            let light =
                k + grain * 31. + noise(s, t, 4, 4) * 47. - crack * 48. + moss * 17. + lichen * 47.;
            let [r, g, b] = color;
            base.push([
                tone(r + light - moss * 21. - lichen * 9.),
                tone(g + light),
                tone(b + light - moss * 19. - lichen * 2.),
                255,
            ]);
            orm.push([
                tone(252. - 144. * crack),
                tone(211. + grain * 20. + coarse * 20. + 14. * crack),
                0,
                255,
            ]);
            height.push(
                (0.64 + 0.4 * depth)
                    * (fibres * 0.28 + grain * 0.19 + coarse * 0.51 + flake * depth * 0.27)
                    - 1.15 * crack
                    + 0.13 * moss,
            );
        }
    }
    let mut normals = Vec::with_capacity(n * n);
    let at = |x: usize, y: usize| height[(y % n) * n + x % n];
    for y in 0..n {
        for x in 0..n {
            let dx = (at(x + n - 1, y) - at(x + 1, y)) * 2.3;
            let dy = (at(x, y + n - 1) - at(x, y + 1)) * 2.3;
            let scale = 127.5 / (1. + dx * dx + dy * dy).sqrt();
            normals.push([
                tone(127.5 + dx * scale),
                tone(127.5 + dy * scale),
                tone(127.5 + scale),
                255,
            ]);
        }
    }
    (base, normals, orm)
}
