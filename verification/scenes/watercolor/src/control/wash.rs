//! The background is a collection of broad, partly overlapping brush loads.
//! Its density is attached to the wall, so the camera can move across it.
use super::Map;

pub const EXTENT: [u32; 2] = [768, 416];

fn noise(x: f32, y: f32) -> f32 {
    let f = |a: f32| {
        let t = a - a.floor();
        t * t * (3. - 2. * t)
    };
    let tx = f(x);
    let ty = f(y);
    let cell = |i: i32, j: i32| {
        let q = (x.floor() as i32 + i) as u32;
        let r = (y.floor() as i32 + j) as u32;
        let h = q.wrapping_mul(0x51633e2d) ^ r.wrapping_mul(0x68bc21eb);
        let h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
        (h ^ (h >> 13)) as f32 / u32::MAX as f32 - 0.5
    };
    let row = |j| cell(0, j) * (1. - tx) + cell(1, j) * tx;
    row(0) * (1. - ty) + row(1) * ty
}

pub fn backdrop() -> Map {
    let [w, h] = EXTENT;
    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
    for j in 0..h {
        for i in 0..w {
            let x = 22. * (i as f32 + 0.5) / w as f32 - 11.;
            let y = 12. * (j as f32 + 0.5) / h as f32 - 2.;
            let cloud = noise(x * 1.5, y * 1.5)
                + 0.54 * noise(x * 3.7, y * 3.7)
                + 0.28 * noise(x * 11.2, y * 11.2);
            let fibre = noise(x * 2., y * 34. + x * 6.);
            let dab = |u: f32, v: f32, slope: f32, rx: f32, ry: f32| {
                let row = y - v - slope * (x - u);
                let d = ((x - u) / rx).powi(2) + (row / ry).powi(2);
                let t = (1. - d + 0.53 * cloud + 0.16 * fibre).clamp(0., 1.);
                t * (2. - t)
            };
            let wash = 0.76 * dab(-1.8, 1.3, -0.44, 2.82, 1.54)
                + 0.58 * dab(0.42, 1.13, 0.58, 2.9, 1.30)
                + 0.48 * dab(0.26, 2.44, -0.33, 3.13, 0.89)
                + 0.33 * dab(-2.67, 2.52, 0.12, 1.48, 0.48)
                + 0.33 * dab(1.74, 0.52, -0.34, 2.6, 0.55);
            let weight = (wash * (0.95 + 0.28 * cloud + 0.12 * fibre)).clamp(0., 1.5);
            bytes.extend([157, 138, 172, (143. * weight) as u8]);
        }
    }
    Map {
        size: EXTENT,
        bytes,
    }
}

/// Long strokes along the grain leave dry paper at the sides of the table.
/// The thin joins share the table UVs so they fade with the wood.
pub fn tabletop() -> Map {
    let [w, h] = EXTENT;
    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
    for j in 0..h {
        for i in 0..w {
            let x = 14. * (i as f32 + 0.5) / w as f32 - 7.;
            let z = 5. - 7.55 * (j as f32 + 0.5) / h as f32;
            let long = noise(x * 0.83, z * 6.);
            let streak = noise(x * 0.7, z * 48. + x.sin());
            let clouds = noise(x * 1.9, z * 1.4);
            let rough = 0.87 + 0.32 * clouds + 0.28 * long + 0.14 * streak;
            let shape = 1.35 - (x * 0.265).powi(2) - ((z + 0.21) * 0.27).powi(2);
            let weight = (shape + 0.30 * long + 0.15 * streak).clamp(0., 1.);
            bytes.extend([147, 118, 155, (145. * rough * weight) as u8]);
        }
    }
    Map {
        size: EXTENT,
        bytes,
    }
}
