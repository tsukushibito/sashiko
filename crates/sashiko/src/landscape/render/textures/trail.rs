//! Material atlas for walkable trail debris. The two images share UVs,
//! silhouettes and mip footprints, including in the shadow pass.
use super::{ImageDesc, noise};
use crate::math::Vec3;
mod leaves;
mod moss;
mod stone;
#[cfg(test)]
mod tests;

const TILE: usize = 128;
const SIDE: usize = 8 * TILE;
const LEVELS: u32 = 6;
const PITCH: f32 = 0.36 * TILE as f32;

pub(super) fn descs() -> [ImageDesc; 2] {
    let n = SIDE as u32;
    [ImageDesc::rgba8_srgb(n, n), ImageDesc::rgba8(n, n)].map(|d| d.with_mip_levels(LEVELS))
}

#[derive(Clone, Copy, Default)]
struct Sample {
    // sRGB in byte units, height in texels
    rgb: [f32; 3],
    height: f32,
    rough: f32,
    mask: f32,
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(a: [f32; 3], b: [f32; 3], w: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * w)
}

// Coordinates are in the tangent and bitangent directions. Use the same
// seed for the pigment, height, pores and gloss of a given fragment.
struct Site {
    variant: usize,
    x: f32,
    y: f32,
    key: f32,
    low: f32,
    mid: f32,
    grain: f32,
}

impl Site {
    fn new(k: usize, i: usize) -> Self {
        let uv = |c: usize| (c as f32 + 0.5 - TILE as f32 * 0.5) / PITCH;
        let x = uv(i % TILE);
        let y = uv(i / TILE);
        let key = k as f32 * 37.41 + 16.22;
        let n = |f| noise(x * f + key, y * f - key);
        Self {
            variant: k % 16,
            x,
            y,
            key,
            low: n(2.3),
            mid: n(9.7),
            grain: n(39.),
        }
    }

    fn n(&self, u: f32, v: f32) -> f32 {
        noise(u + self.key, v - self.key)
    }

    fn wood(&self) -> Sample {
        let [x, y] = [self.x, self.y];
        let bark = self.n(x * 23. + self.low * 0.9, y * 2.5);
        let cleft = smooth((-bark - 0.18) * 3.);
        let grain = self.n(x * 39. + self.mid, y * 4.);
        let tint = [
            [108., 75., 48.],
            [131., 99., 67.],
            [99., 75., 54.],
            [128., 99., 73.],
        ][self.variant % 4];
        let value = 1. + 0.24 * self.low + 0.24 * grain + 0.21 * self.grain - 0.32 * cleft;
        Sample {
            rgb: tint.map(|c| c * value * (1. - 0.51 * x.abs().min(1.).powi(2))),
            height: 0.32 * bark + 0.15 * grain - 0.7 * cleft + 0.17 * self.grain,
            rough: 0.8 + 0.09 * self.mid,
            mask: 1.,
        }
    }
}

fn encode(n: Vec3, rough: f32) -> [u8; 4] {
    let [r, g, b] = n.to_array().map(|v| (127.5 + 127.5 * v).round() as u8);
    [r, g, b, (rough * 255.).round() as u8]
}

pub(super) fn atlas() -> [Vec<u8>; 2] {
    let bytes: usize = (0..LEVELS).map(|i| (SIDE >> i).pow(2) * 4).sum();
    let [mut skin, mut grain] = [(); 2].map(|()| {
        let mut image = Vec::with_capacity(bytes);
        image.resize(SIDE * SIDE * 4, 0);
        image
    });
    let mut tile = vec![Sample::default(); TILE * TILE];
    for k in 0..64 {
        for (i, p) in tile.iter_mut().enumerate() {
            let site = Site::new(k, i);
            *p = match k / 16 {
                0 => site.pebble(),
                1 => site.leaf(),
                2 => site.moss(),
                _ => site.wood(),
            };
        }
        if (32..44).contains(&k) {
            moss::shoots(&mut tile, k as u32);
        }
        let origin = (k / 8 * SIDE + k % 8) * TILE;
        for (i, p) in tile.iter().enumerate() {
            let (x, y) = (i % TILE, i / TILE);
            let at = 4 * (origin + y * SIDE + x);
            let h = |j: usize| tile[j].height;
            let n = if x == 0 || y == 0 || x + 1 == TILE || y + 1 == TILE {
                Vec3::Z
            } else {
                Vec3::new(h(i - 1) - h(i + 1), h(i - TILE) - h(i + TILE), 2.).normalize_or_zero()
            };
            let [r, g, b] = p.rgb.map(|v| v.round() as u8);
            skin[at..at + 4].copy_from_slice(&[r, g, b, (p.mask * 255.).round() as u8]);
            grain[at..at + 4].copy_from_slice(&encode(n, p.rough));
        }
    }
    mips(&mut skin, &mut grain);
    [skin, grain]
}

// Downsample in approximately linear light, excluding the cut-away parts of
// serrated leaves. Preserve normal variance in the roughness. All cuts align
// to the coarsest 4x4 tile so adjacent materials never share a filter box.
fn mips(rgb: &mut Vec<u8>, grain: &mut Vec<u8>) {
    let mut start = 0;
    let mut edge = SIDE;
    for _ in 1..LEVELS {
        for j in (0..edge).step_by(2) {
            for i in (0..edge).step_by(2) {
                let a = start + (j * edge + i) * 4;
                let mut weight = 0.;
                let mut coverage = 0.;
                let mut color = Vec3::ZERO;
                let mut normal = Vec3::ZERO;
                let mut alpha = 0.;
                for k in [a, a + 4, a + edge * 4, a + edge * 4 + 4] {
                    let read =
                        |map: &[u8]| Vec3::new(map[k] as f32, map[k + 1] as f32, map[k + 2] as f32);
                    let c = read(rgb);
                    // Retain an unassociated edge colour for bilinear filtering.
                    let opacity = f32::from(rgb[k + 3]);
                    coverage += opacity;
                    let w = opacity.max(1.);
                    weight += w;
                    color += Vec3::from(c.to_array().map(|v| v * v)) * w;
                    normal += (read(grain) * (1. / 127.5) - Vec3::new(1., 1., 1.)) * w;
                    alpha += (f32::from(grain[k + 3]) / 255.).powi(2) * w;
                }
                rgb.extend(color.to_array().map(|v| (v / weight).sqrt().round() as u8));
                rgb.push((coverage * 0.25).round() as u8);
                let variance = (1. - normal.length() / weight).max(0.);
                grain.extend(encode(
                    normal.normalize_or_zero(),
                    (alpha / weight + variance).sqrt(),
                ));
            }
        }
        start += edge * edge * 4;
        edge /= 2;
    }
}
