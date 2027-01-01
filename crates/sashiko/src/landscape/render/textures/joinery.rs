//! Swatches for the single static structures draw. Reproduce the layout
//! for both mesh UVs and image preparation, without retaining a CPU atlas.
use super::*;
use crate::terrain::{BlockFinish, TerrainBlock};

mod fibres;
#[cfg(test)]
mod tests;

const LEVELS: u32 = 4;
const GUTTER: u32 = 8;
const DETAIL: u32 = 128;
const CLASSES: usize = 8;
type Quad = [[f32; 2]; 4];

#[derive(Clone, Copy)]
struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Rect {
    fn uv(self, layout: &Layout) -> Quad {
        let inset =
            |lo, span, total| [lo + GUTTER, lo + span - GUTTER].map(|a| a as f32 / total as f32);
        let [s, u] = inset(self.x, self.width, layout.width);
        let [t, v] = inset(self.y, self.height, layout.height);
        [[s, t], [u, t], [u, v], [s, v]]
    }

    fn detail(i: u32) -> Self {
        // Six different cuts, two dark peg heads, two lays of hemp.
        let (x, width) = if i < 8 {
            (i * DETAIL, DETAIL)
        } else {
            (1024 + (i - 8) * 512, 512)
        };
        Self {
            x,
            y: 0,
            width,
            height: DETAIL,
        }
    }
}

fn class(block: &TerrainBlock) -> usize {
    match block.finish {
        BlockFinish::Plain => 0,
        BlockFinish::Timber => 1,
        BlockFinish::Masonry | BlockFinish::Fieldstone => 2,
        // A full-span girder needs a longer swatch than a short rail.
        BlockFinish::Log(_) if block.size[0] > 10. => 7,
        BlockFinish::Log(_) => 3,
        BlockFinish::CrossPlank(_) => 4,
        BlockFinish::SplitPlank(_) => 6,
        BlockFinish::ForkedPost(_) => 5,
    }
}

struct Layout {
    width: u32,
    height: u32,
    shelves: [Rect; CLASSES],
    details: bool,
}

impl Layout {
    fn new(blocks: &[TerrainBlock]) -> Self {
        let mut counts = [0u32; CLASSES];
        for block in blocks {
            counts[class(block)] += 1;
        }
        let details = counts[3..].iter().any(|&n| n > 0);
        let width = if details && blocks.len() > 32 {
            4096
        } else {
            2048
        };
        // Spend fewer texels on stone and hidden sides. Preserve the
        // grain density across a tread, including its chipped arrises.
        let pack = |sizes: [[u32; 2]; CLASSES]| {
            let mut height = if details { DETAIL } else { 0 };
            let shelves = std::array::from_fn(|i| {
                let [w, h] = sizes[i];
                let y = height;
                height += counts[i].div_ceil(width / w) * h;
                Rect {
                    x: 0,
                    y,
                    width: w,
                    height: h,
                }
            });
            Self {
                width,
                height,
                shelves,
                details,
            }
        };
        if counts[0] as usize == blocks.len() {
            let mut out = pack([[16, 16]; CLASSES]);
            out.height = 0;
            return out;
        }
        let layout = pack([
            [16, 16],
            [256, 48],
            [104, 56],
            [584, 72],
            [680, 80],
            [512, 176],
            [1024, 64],
            [1024, 80],
        ]);
        if layout.height <= 4096 {
            layout
        } else {
            // At most 6 rows per member on average at width 4096,
            // plus one partially filled row per shelf and the details.
            pack([
                [16, 16],
                [256, 48],
                [128, 64],
                [256, 96],
                [512, 48],
                [256, 96],
                [512, 48],
                [512, 48],
            ])
        }
    }

    fn regions<'a>(&self, blocks: &'a [TerrainBlock]) -> impl Iterator<Item = Rect> + use<'a> {
        let mut counts = [0; CLASSES];
        let width = self.width;
        let shelves = self.shelves;
        blocks.iter().map(move |b| {
            let k = class(b);
            let shelf = shelves[k];
            let cols = width / shelf.width;
            let n = counts[k];
            counts[k] += 1;
            Rect {
                x: n % cols * shelf.width,
                y: shelf.y + n / cols * shelf.height,
                ..shelf
            }
        })
    }
}

pub(in crate::landscape::render) struct Cut {
    pub face: Quad,
    pub end: Quad,
    pub peg: Quad,
    pub rope: Quad,
    pub seed: u32,
}

fn seed(block: &TerrainBlock) -> u32 {
    block.base.into_iter().fold(0, |s, x| hash(s ^ x.to_bits()))
}

/// Spend more of the grain image at the exposed ends and bindings.
/// Keep a strictly increasing coordinate with fixed end points.
pub(in crate::landscape::render) fn pole_u(u: f32) -> f32 {
    let t = 2. * u - 1.;
    u + 0.12 * (t.powi(7) - t)
}

pub(in crate::landscape::render) fn cuts(
    blocks: &[TerrainBlock],
) -> impl Iterator<Item = Cut> + '_ {
    let layout = Layout::new(blocks);
    layout.regions(blocks).enumerate().map(move |(i, r)| {
        let seed = seed(&blocks[i]);
        let face = if layout.height == 0 {
            [[(i as f32 + 0.5) / blocks.len() as f32, 0.5]; 4]
        } else {
            r.uv(&layout)
        };
        let detail = |i| {
            if layout.details {
                Rect::detail(i).uv(&layout)
            } else {
                face
            }
        };
        Cut {
            face,
            end: detail(seed % 6),
            peg: detail(6 + seed % 2),
            rope: detail(8 + seed % 2),
            seed,
        }
    })
}

pub(super) fn descs(blocks: &[TerrainBlock]) -> [ImageDesc; 2] {
    let layout = Layout::new(blocks);
    if layout.height == 0 {
        return [
            ImageDesc::rgba8(blocks.len() as u32, 1),
            ImageDesc::rgba8(1, 1),
        ];
    }
    [
        ImageDesc::rgba8(layout.width, layout.height).with_mip_levels(LEVELS),
        ImageDesc::rgba8(layout.width / 2, layout.height / 2).with_mip_levels(LEVELS - 1),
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

// A greyscale height for local details, plus the measured scan normal.
// Ambient occlusion and roughness are independent of colour and weather.
#[derive(Default, Clone, Copy)]
struct Sample {
    rgb: [u8; 3],
    film: u8,
    relief: f32,
    slope: [f32; 2],
    ao: u8,
    rough: u8,
}

impl Sample {
    fn dry((rgb, relief): ([u8; 3], f32)) -> Self {
        Self {
            rgb,
            film: 0,
            relief,
            slope: [0.; 2],
            ao: 255,
            rough: 222,
        }
    }
}

struct Atlas {
    linear: [u8; 256],
    width: usize,
    colour: Vec<u8>,
    fibre: Vec<u8>,
    scratch: Vec<Sample>,
}

impl Atlas {
    fn paint(&mut self, r: Rect, sample: impl Fn(u32, u32) -> Sample) {
        let stride = r.width as usize;
        self.scratch
            .resize(stride * r.height as usize, Sample::default());
        for y in 0..r.height {
            for x in 0..r.width {
                let edge = |t: u32, span: u32| t.clamp(GUTTER - 1, span - GUTTER);
                let q = sample(edge(x, r.width), edge(y, r.height));
                self.scratch[(y * r.width + x) as usize] = q;
                let p = 4 * ((r.y + y) as usize * self.width + (r.x + x) as usize);
                self.colour[p..p + 3].copy_from_slice(&q.rgb.map(|v| self.linear[v as usize]));
                self.colour[p + 3] = q.film;
            }
        }
        for y in (0..r.height).step_by(2) {
            for x in (0..r.width).step_by(2) {
                let i = (y * r.width + x) as usize;
                let quad = [i, i + 1, i + stride, i + stride + 1].map(|k| self.scratch[k]);
                let [a, b, c, d] = quad.map(|q| q.relief);
                let slope = |j: usize| quad.iter().map(|q| q.slope[j]).sum::<f32>() * 0.25;
                let n = Vec3::new(
                    (a - b + c - d) * 0.5 + slope(0),
                    (a - c + b - d) * 0.5 + slope(1),
                    1.,
                )
                .normalize_or_zero();
                let p = (r.y + y) as usize * self.width + 2 * (r.x + x) as usize;
                let avg = |f: fn(&Sample) -> u8| {
                    ((quad.iter().map(|q| u32::from(f(q))).sum::<u32>() + 2) / 4) as u8
                };
                self.fibre[p..p + 4].copy_from_slice(&[
                    (128. + n.x() * 127.) as u8,
                    (128. + n.y() * 127.) as u8,
                    avg(|q| q.ao),
                    avg(|q| q.rough),
                ]);
            }
        }
    }
}

pub(in crate::landscape::render) fn diffuse(v: u8) -> f32 {
    let x = f32::from(v) / 255.;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn texels(
    blocks: &[TerrainBlock],
    scan: Option<&Texture>,
    bark: Option<&Texture>,
    stone: &Texture,
) -> [Vec<u8>; 2] {
    let [rgb, n] = descs(blocks);
    // Both the albedo and a scalar film input read the same view.
    // Supply linear RGB, leaving the alpha channel linear as well.
    let linear: [u8; 256] = std::array::from_fn(|v| (255. * diffuse(v as u8)).round() as u8);
    if rgb.mip_levels == 1 {
        let tints = blocks
            .iter()
            .flat_map(|b| {
                let [r, g, b] = b.tint.map(|v| linear[v as usize]);
                [r, g, b, 0]
            })
            .collect();
        return [tints, vec![128, 128, 255, 222]];
    }
    let layout = Layout::new(blocks);
    let mut atlas = Atlas {
        linear,
        width: rgb.width as usize,
        colour: vec![0; (4 * rgb.width * rgb.height) as usize],
        fibre: [128, 128, 255, 222].repeat((n.width * n.height) as usize),
        scratch: Vec::new(),
    };
    if layout.details {
        for i in 0..10 {
            let r = Rect::detail(i);
            atlas.paint(r, |x, y| fibres::detail(i, x, y));
        }
    }
    for (block, r) in blocks.iter().zip(layout.regions(blocks)) {
        let tint = block.tint;
        match block.finish {
            BlockFinish::Plain => atlas.paint(r, |_, _| Sample::dry((tint, 0.))),
            BlockFinish::Timber => {
                atlas.paint(r, |x, y| Sample::dry(timber(r.x + x, r.y + y, &r, tint)))
            }
            BlockFinish::Masonry => {
                atlas.paint(r, |x, y| Sample::dry(masonry(r.x + x, r.y + y, &r, tint)))
            }
            BlockFinish::Fieldstone => atlas.paint(r, |x, y| fibres::granite(x, y, r, tint, stone)),
            _ => {
                let wood =
                    fibres::Board::new(block, r, scan.expect("shaped member scan"), bark, blocks);
                atlas.paint(r, |x, y| wood.sample(x, y));
            }
        }
    }
    [
        super::swatches::mip_chain(rgb, atlas.colour, false),
        super::swatches::mip_chain(n, atlas.fibre, false),
    ]
}
