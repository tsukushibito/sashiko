//! Continuous periodic bark field shared by bole displacement and map baking.
//! All coordinates are in bark tiles. On the bole a tile spans four courses.
#[derive(Debug, Clone, Copy)]
pub struct Plate {
    pub height_m: f32,
    pub fissure: f32,
    pub variation: f32,
}

fn hash(x: i32, y: i32, nx: i32, ny: i32) -> u64 {
    super::mix((x.rem_euclid(nx) as u64 + 1) << 32 | (y.rem_euclid(ny) as u64 + 1))
}

pub fn noise([u, v]: [f32; 2], nx: i32, ny: i32) -> f32 {
    let (x, y) = (u * nx as f32, v * ny as f32);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let smooth = |t: f32| t * t * (3. - 2. * t);
    let (tx, ty) = (smooth(x - i as f32), smooth(y - j as f32));
    let value = |a, b| (hash(a, b, nx, ny) >> 40) as f32 / 8_388_608. - 1.;
    let line = |b| value(i, b) * (1. - tx) + value(i + 1, b) * tx;
    line(j) * (1. - ty) + line(j + 1) * ty
}

/// Elongated, warped cellular plates. The discontinuity in the colour of
/// adjacent flakes is hidden at the bottom of the continuous furrow.
pub fn plate(uv: [f32; 2]) -> Plate {
    let drift = noise(uv, 7, 3);
    let curl = noise(uv, 24, 13);
    let edge = noise(uv, 94, 58);
    let x = uv[0] * 16. + drift * 0.66 + curl * 0.21 + edge * 0.063;
    let y = uv[1] * 6. + noise(uv, 11, 8) * 0.4 + edge * 0.054;
    let mut first = 10.;
    let mut second = 10.;
    let mut variation = 0.;
    for j in y.floor() as i32 - 1..=y.floor() as i32 + 1 {
        for i in x.floor() as i32 - 1..=x.floor() as i32 + 1 {
            let h = hash(i, j, 16, 6);
            let dx = i as f32 + 0.12 + 0.76 * (h as u16) as f32 / 65535. - x;
            let dy = j as f32 + 0.12 + 0.76 * (h >> 16) as u16 as f32 / 65535. - y;
            let d = dx * dx + dy * dy;
            if d < first {
                second = first;
                first = d;
                variation = (h >> 40) as f32 / 8_388_608. - 1.;
            } else if d < second {
                second = d;
            }
        }
    }
    let t = ((second.sqrt() - first.sqrt()) * 4.7).min(1.);
    let fissure = (1. - t) * (1. - t);
    Plate {
        height_m: 0.008 * drift + 0.0026 * curl + 0.001 * edge + 0.004 * variation * (1. - fissure)
            - 0.013 * fissure,
        variation,
        fissure,
    }
}
