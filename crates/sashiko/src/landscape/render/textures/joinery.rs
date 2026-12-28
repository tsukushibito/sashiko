//! One swatch per sawn member or masonry block. Keep flat tints in short rows so the deck
//! can use the bulk of the atlas. The most detailed layout fits 124 boards,
//! the compact one all 512. Gutters survive the last stored mip.
use super::*;
use crate::terrain::{BlockFinish, TerrainBlock};

const WIDTH: u32 = 2048;
const LEVELS: u32 = 4;
const SOLID: u32 = 16;
const STONE: u32 = 128;

struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

struct Layout {
    width: u32,
    grain_end: u32,
    stone_end: u32,
    height: u32,
}

impl Layout {
    fn new(blocks: &[TerrainBlock]) -> Self {
        let n = blocks
            .iter()
            .filter(|b| b.finish == BlockFinish::Timber)
            .count() as u32;
        let rocks = blocks
            .iter()
            .filter(|b| b.finish == BlockFinish::Masonry)
            .count() as u32;
        let m = blocks.len() as u32 - n - rocks;
        let width = if n <= 124 && rocks <= 64 { 512 } else { 256 };
        let grain_end = n.div_ceil(WIDTH / width) * (width / 8);
        let stone_end = grain_end + rocks.div_ceil(WIDTH / STONE) * (STONE / 2);
        let height = stone_end + m.div_ceil(WIDTH / SOLID) * SOLID;
        Self {
            width,
            grain_end,
            stone_end,
            height,
        }
    }

    fn regions(self, blocks: &[TerrainBlock]) -> impl Iterator<Item = Rect> + '_ {
        let mut counts = [0, 0, 0];
        blocks.iter().map(move |b| {
            let (y, width, height) = match b.finish {
                BlockFinish::Timber => (0, self.width, self.width / 8),
                BlockFinish::Masonry => (self.grain_end, STONE, STONE / 2),
                BlockFinish::Plain => (self.stone_end, SOLID, SOLID),
            };
            let next = &mut counts[b.finish as usize];
            let i = *next;
            *next += 1;
            Rect {
                x: i % (WIDTH / width) * width,
                y: y + i / (WIDTH / width) * height,
                width,
                height,
            }
        })
    }
}

pub(in crate::landscape::render) fn cuts(
    blocks: &[TerrainBlock],
) -> impl Iterator<Item = [[f32; 2]; 4]> + '_ {
    let layout = Layout::new(blocks);
    let height = layout.height;
    let textured = layout.stone_end != 0;
    layout.regions(blocks).enumerate().map(move |(i, r)| {
        if !textured {
            return [[(i as f32 + 0.5) / blocks.len() as f32, 0.5]; 4];
        }
        let x = [r.x + 6, r.x + r.width - 6].map(|u| u as f32 / WIDTH as f32);
        let y = [r.y + 6, r.y + r.height - 6].map(|v| v as f32 / height as f32);
        [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]
    })
}

pub(super) fn descs(blocks: &[TerrainBlock]) -> [ImageDesc; 2] {
    let layout = Layout::new(blocks);
    if layout.stone_end == 0 {
        return [
            ImageDesc::rgba8_srgb(blocks.len() as u32, 1),
            ImageDesc::rgba8(1, 1),
        ];
    }
    [
        ImageDesc::rgba8_srgb(WIDTH, layout.height).with_mip_levels(LEVELS),
        ImageDesc::rgba8(WIDTH / 2, layout.height / 2).with_mip_levels(LEVELS - 1),
    ]
}

// The knot deflects growth rings. The open checks follow the grain.
// Local height modulates the normal independently of sun and weather.
fn timber(i: u32, j: u32, r: &Rect, tint: [u8; 3]) -> ([u8; 3], f32) {
    let u = (i - r.x) as f32;
    let v = (j - r.y) as f32;
    let (x, y) = (i as f32, j as f32);
    let (a, b) = (r.x as f32, r.y as f32);
    let dx = (u - r.width as f32 * (0.5 + 0.39 * noise(a + 1., b + 9.))) * 0.56;
    let dy = v - r.height as f32 * (0.5 + 0.68 * noise(a + 4., b + 1.));
    let pore = noise(x, y);
    let knot = (dx * dx + dy * dy).sqrt() * (0.86 + 0.15 * noise(x * 0.1, y * 0.1));
    let warp = 4.2 * noise(x * 0.007, y * 0.027) + 1.8 * noise(x * 0.021, y * 0.071);
    let t = y + warp + 6.4 * dy / (knot + 1.) * (1. - knot / 37.).max(0.);
    let grain = noise(x * 0.043, t * 0.72);
    let ring = (t * 1.92 + 0.42 * grain).sin();
    let split = (noise(x * 0.018, t + pore * 0.18) * 1.64 - 0.61).clamp(0., 1.);
    let side = v.min(r.height as f32 - v - 1.);
    let edge = ((11. - side) * 0.17).clamp(0., 1.);
    let knot = ((7. - knot) * 0.25).clamp(0., 1.);
    let age = noise(x * 0.022, y * 0.125);
    let gain = 1. + 0.123 * ring + 0.194 * grain + 0.13 * age + 0.114 * pore
        - 0.52 * split
        - 0.21 * edge
        - 0.53 * knot;
    let relief = 0.116 * ring + 0.185 * grain + 0.066 * pore - 0.41 * split - 0.29 * knot;
    let rgb = std::array::from_fn(|k| {
        ((f32::from(tint[k]) + [1., 7., 12.][k] * (0.64 + age)) * gain) as u8
    });
    (rgb, relief)
}

// Roughly hewn masonry with mottled feldspar, a little retained moss
// and recessed joints. This is reflectance and local relief only.
fn masonry(i: u32, j: u32, r: &Rect, tint: [u8; 3]) -> ([u8; 3], f32) {
    let (x, y) = (i as f32, j as f32);
    let edge = (i - r.x)
        .min(r.x + r.width - 1 - i)
        .min(j - r.y)
        .min(r.y + r.height - 1 - j);
    let pore = noise(x, y);
    let patch = noise(x * 0.053, y * 0.064);
    let grain = noise(x * 0.27, y * 0.325);
    let fold = noise(0.08 * x - 0.032 * y, 0.046 * y + 0.033 * x);
    let joint = ((12.5 - edge as f32 + 2.4 * grain + 1.4 * patch) * 0.14).clamp(0., 1.);
    let moss = (0.76 * fold + 0.46 * patch + 0.18 * grain + 0.21 * joint - 0.22).clamp(0., 1.);
    let stain = noise(x * 0.123 + patch * 0.36, y * 0.026);
    let relief = 0.25 * pore + 0.34 * grain + 0.46 * patch - 0.83 * joint;
    let gain =
        (1. + 0.24 * pore + 0.19 * grain + 0.22 * patch - 0.13 * stain - 0.32 * joint).max(0.);
    let rgb = std::array::from_fn(|k| {
        (f32::from(tint[k]) * gain * (1. - [0.34, 0.17, 0.68][k] * moss)) as u8
    });
    (rgb, relief)
}

pub(super) fn texels(blocks: &[TerrainBlock]) -> [Vec<u8>; 2] {
    let [rgb, n] = descs(blocks);
    if rgb.mip_levels == 1 {
        let tints = blocks
            .iter()
            .flat_map(|b| {
                let [r, g, b] = b.tint;
                [r, g, b, 255]
            })
            .collect();
        return [tints, vec![128, 128, 255, 255]];
    }
    let mut colour = vec![255; (4 * rgb.width * rgb.height) as usize];
    let mut normal = [128, 128, 255, 255].repeat((n.width * n.height) as usize);
    let mut relief = vec![0.; 512 * 64];
    for (block, r) in blocks.iter().zip(Layout::new(blocks).regions(blocks)) {
        for j in r.y..r.y + r.height {
            for i in r.x..r.x + r.width {
                let pixel = (4 * (j * WIDTH + i)) as usize;
                let (tint, h) = match block.finish {
                    BlockFinish::Timber => timber(i, j, &r, block.tint),
                    BlockFinish::Masonry => masonry(i, j, &r, block.tint),
                    BlockFinish::Plain => (block.tint, 0.),
                };
                relief[((j - r.y) * r.width + i - r.x) as usize] = h;
                colour[pixel..pixel + 3].copy_from_slice(&tint);
            }
        }
        if block.finish != BlockFinish::Plain {
            let stride = r.width as usize;
            for j in (0..r.height).step_by(2) {
                for i in (0..r.width).step_by(2) {
                    let k = (j * r.width + i) as usize;
                    let [a, b, c, d] = [k, k + 1, k + stride, k + stride + 1].map(|m| relief[m]);
                    let slope = Vec3::new(a - b + c - d, a - c + b - d, 2.).normalize_or_zero();
                    let offset = (4 * ((r.y + j) / 2 * n.width + (r.x + i) / 2)) as usize;
                    normal[offset..offset + 3]
                        .copy_from_slice(&slope.to_array().map(|v| (128. + v * 127.) as u8));
                }
            }
        }
    }
    [
        super::swatches::mip_chain(rgb, colour, true),
        super::swatches::mip_chain(n, normal, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: TerrainBlock = TerrainBlock {
        base: [0.; 3],
        size: [1.; 3],
        top: [1.; 2],
        yaw: 0.,
        tint: [96, 88, 77],
        finish: BlockFinish::Plain,
    };

    #[test]
    fn both_atlas_layouts_fit_the_limit_and_keep_tints_off_the_grain() {
        let mut blocks = vec![BLOCK; TerrainBlock::LIMIT];
        for (count, stone) in [
            (0, 512),
            (1, 0),
            (124, 56),
            (125, 64),
            (255, 0),
            (511, 1),
            (512, 0),
        ] {
            blocks.fill(BLOCK);
            blocks[count..count + stone].fill(TerrainBlock {
                finish: BlockFinish::Masonry,
                ..BLOCK
            });
            blocks
                .iter_mut()
                .take(count)
                .for_each(|b| b.finish = BlockFinish::Timber);
            let layout = Layout::new(&blocks);
            assert!(layout.height <= 2304);
            let end = layout.height;
            let start = layout.grain_end;
            let finish = layout.stone_end;
            for (block, rect) in blocks.iter().zip(layout.regions(&blocks)) {
                assert!(rect.x + rect.width <= WIDTH);
                if block.finish == BlockFinish::Timber {
                    assert!(rect.y + rect.height <= start);
                } else if block.finish == BlockFinish::Masonry {
                    assert!(rect.y >= start && rect.y + rect.height <= finish);
                } else {
                    assert!(rect.y >= finish && rect.y + rect.height <= end);
                }
            }
        }
    }

    #[test]
    fn atlas_carries_a_real_grain_normal_and_a_flat_colour_only_fallback() {
        let [colour, normal] = texels(&[BLOCK]);
        assert_eq!(colour, [96, 88, 77, 255]);
        assert_eq!(normal, [128, 128, 255, 255]);
        let mixed = [
            BLOCK,
            TerrainBlock {
                finish: BlockFinish::Timber,
                ..BLOCK
            },
            BLOCK,
        ];
        let [c, n] = texels(&mixed);
        let bytes = |d: ImageDesc| {
            (0..d.mip_levels)
                .map(|i| 4 * (d.width >> i) * (d.height >> i))
                .sum::<u32>() as usize
        };
        let [rgb, map] = descs(&mixed);
        assert_eq!([c.len(), n.len()], [bytes(rgb), bytes(map)]);
        assert!(n.as_chunks::<4>().0.iter().any(|p| p[1].abs_diff(128) > 15));
        for (slot, uv) in cuts(&mixed).enumerate() {
            for [u, v] in uv {
                assert!(u > 0. && v > 0. && u < 1. && v < 1.);
                if slot == 1 {
                    continue;
                }
                let at = ((v * rgb.height as f32) as u32 * rgb.width
                    + (u * rgb.width as f32) as u32) as usize;
                assert_eq!(c[4 * at..4 * at + 3], BLOCK.tint);
            }
        }
    }
}
