//! Beyond the divide, continue the land at progressively coarser spacing.
//! All heights are baked in the world document. No second simulation grid.
use super::*;
use sashiko::terrain::{TerrainRing, TerrainSurround};

fn relief(x: f32, z: f32, period: f32) -> f32 {
    let a = x / period;
    let b = z / period;
    let sample = |u: i32, v: i32| {
        let mut h = (u as u32).wrapping_mul(0x9e37_79b9) ^ (v as u32).wrapping_mul(0x85eb_ca6b);
        h = (h ^ (h >> 16)).wrapping_mul(0x7feb_352d);
        h = (h ^ (h >> 15)).wrapping_mul(0x846c_a68b);
        (h >> 8) as f32 / 8_388_608. - 1.
    };
    let mix = |p, q, t: f32| p + (q - p) * (t * t * (3. - 2. * t));
    let (i, j) = (a.floor() as i32, b.floor() as i32);
    let row = |y| mix(sample(i, y), sample(i + 1, y), a - i as f32);
    mix(row(j), row(j + 1), b - j as f32)
}

pub(super) fn hills(surface: &TerrainSnapshot) -> Result<TerrainSurround> {
    let grid = surface.grid();
    let mut rings = Vec::new();
    for i in 1..=60 {
        let offset_m = (12 * i + 3 * i * i / 4) as u16;
        let t = f32::from(offset_m);
        let mut heights_m = Vec::with_capacity(TerrainRing::SAMPLES);
        for k in 0..TerrainRing::SAMPLES {
            let [x, z] = TerrainRing::xz(grid, offset_m, k);
            let edge = surface
                .height(TerrainRing::xz(grid, 0, k))
                .ok_or("missing edge")?;
            // Change the direction and spacing of each successive ridge.
            // Keep the saddle beyond the meadow low against the sky.
            let u = 0.77 * x + 0.63 * z + 76. * relief(x, z, 290.);
            let v = 0.77 * z - 0.63 * x + 59. * relief(x, z, 230.);
            let peaks = 46. * relief(u, 1.45 * v, 281.)
                + 24. * relief(v, u, 116.)
                + 13. * relief(x, z, 66.)
                + 6. * relief(u, v, 33.)
                + 3. * relief(z, x, 16.);
            let shelter = ((z + 470.) / 400.).clamp(0., 1.);
            let target = 22. + t * 0.057 + 76. * shelter + peaks * (0.83 + t / 4300.);
            let mix = (t / 272.).min(1.);
            heights_m.push((edge + (target - edge) * mix).round() as i16);
        }
        rings.push(TerrainRing {
            offset_m,
            heights_m,
        });
    }
    Ok(TerrainSurround {
        tint: [35, 54, 27],
        rings,
    })
}
