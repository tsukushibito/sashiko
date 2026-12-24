//! Grain and the smaller generations of peeling cork shared by the
//! authoring surfaces and the exported pine materials.

/// V runs along a primary root or branch. The shared bark covers the
/// insertion, with a transition to weathered root or younger branch wood
/// before the chart used by secondary organs. Keep a margin for mipmaps.
pub const COLLAR_END: f32 = 0.26;
pub const DISTAL_START: f32 = 0.62;
pub const SHAFT_MARGIN: f32 = 0.02;

// One integral wrap stays continuous at the seam. To show fewer
// fissures on thinner rings we shrink the source footprint in the bake.
// The taper here is a proxy for each organ's typical narrowing, not
// a replacement for its measured circumference.
const END: f32 = 1. - SHAFT_MARGIN;
const LIMB_TIP: f32 = 0.135;
const ROOT_TIP_SQRT: f32 = 0.20;

/// Source tile widths within one wrap of a baked cylindrical chart.
/// Roots narrow earlier than branches. The quadratic profile leaves
/// particularly little width for the finest part of a root.
pub fn shaft_width(kind: super::Surface, v: f32) -> f32 {
    let t = ((v - COLLAR_END) / (END - COLLAR_END)).clamp(0., 1.);
    if kind == super::Surface::Root {
        (1. - (1. - ROOT_TIP_SQRT) * t).powi(2)
    } else {
        1. - (1. - LIMB_TIP) * t
    }
}

/// Invert the integral of 1/width along the chart. Matching that
/// integral to arc length measured in local circumferences preserves
/// the aspect of the grain even on an irregular taper.
pub(super) fn shaft_v(kind: super::Surface, start: f32, fraction: f32) -> f32 {
    let w = shaft_width(kind, start);
    let t = if kind == super::Surface::Root {
        // The integral of a reciprocal square is a reciprocal.
        let ratio = ROOT_TIP_SQRT / w.sqrt();
        fraction / (ratio + fraction * (1. - ratio))
    } else {
        // The integral of a reciprocal linear width is logarithmic.
        let ratio = LIMB_TIP / w;
        (1. - ratio.powf(fraction)) / (1. - ratio)
    };
    start + (END - start) * t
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

/// Root and limb sweeps are coarser than the bole. Keep broad ridges
/// in the mesh and leave the fine cracking to the cork bake.
pub(super) fn relief(uv: [f32; 2]) -> f32 {
    0.008 * noise(uv, 7, 3) + 0.003 * noise(uv, 24, 13) + 0.001 * noise(uv, 94, 58)
}

/// Small peeling scales in the common studio and glTF material. The
/// tile is made of the same breakable sheets as the large relief, with
/// a continuous new layer under three drying generations.
pub struct CorkTile {
    grid: super::fracture::Grid,
    cells: Vec<super::fracture::Cell>,
}

pub struct Cork {
    pub age: f32,
    pub height: f32,
    pub recess: f32,
    pub edge: f32,
}

/// Larger remnants on the orange bed, shared by stem and branch charts.
/// The periods count *patches*, not texture repeats. Both axes wrap.
/// Keep the slow changes in pigment separate from the local occlusion.
#[derive(Clone, Copy, Default)]
pub struct Weather {
    /// Remaining coverage of the oldest grey layer.
    pub grey: f32,
    /// Colour variation of the exposed intermediate layer.
    pub stain: f32,
    /// Relief relative to fresh bark, in millimetres.
    pub rise: f32,
}

impl Weather {
    // An integer number of patches closes around every ring. Crossfade two
    // periodic fields instead of rounding the pitch at a diameter threshold.
    // Keep the established nine patches over the broad basal flare.
    pub(super) fn stem(uv: [f32; 2], girth: f32, age: f32) -> Self {
        let (lo, hi, t) = Self::bands(girth);
        let a = Self::sample(uv, [lo, 16], age);
        if t == 0. {
            return a;
        }
        let b = Self::sample(uv, [hi, 16], age);
        Self {
            grey: a.grey + t * (b.grey - a.grey),
            // Preserve contrast when mixing two independent patterns.
            stain: ((a.stain + t * (b.stain - a.stain)) / (t * t + (1. - t) * (1. - t)).sqrt())
                .clamp(-1., 1.),
            rise: a.rise + t * (b.rise - a.rise),
        }
    }

    pub(super) fn bands(girth: f32) -> (i32, i32, f32) {
        let patches = (girth / 0.26).clamp(1., 9.);
        let (lo, hi) = match patches {
            x if x >= 9. => return (9, 9, 0.),
            x if x >= 6. => (6, 9),
            x if x >= 4. => (4, 6),
            x if x >= 2. => (2, 4),
            _ => (1, 2),
        };
        let t = (patches - lo as f32) / (hi - lo) as f32;
        (lo, hi, t * t * (3. - 2. * t))
    }

    pub fn bed(uv: [f32; 2]) -> Self {
        Self::sample(uv, [5, 2], 0.39)
    }

    /// Healed twig sockets on the primary shaft. Use the bole's roll and
    /// hollow profile at a smaller scale. The charts use the branch's own
    /// angular offset and a longer axis than the common wood tile.
    pub fn limb([u, v]: [f32; 2], age: f32) -> Self {
        let arc = (v - COLLAR_END) * 10.;
        let knot = super::periderm::scar(617, u, arc);
        let uv = [u - knot.drift[0], v - knot.drift[1] * 0.1];
        let mut w = Self::sample(uv, [4, 17], 0.59 * age);
        w.rise += 145. * knot.rise;
        w.stain = (w.stain + 35. * knot.rise).clamp(-1., 1.);
        w
    }

    pub(super) fn sample(uv: [f32; 2], [nx, ny]: [i32; 2], age: f32) -> Self {
        let band = |d: f32| {
            let t = (0.5 + d * 5.).clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        let drift = noise(uv, nx, ny);
        let cut = noise(uv, 4 * nx, 3 * ny);
        let fray = noise(uv, 13 * nx, 12 * ny);
        let q = [
            uv[0] + (0.17 * drift + 0.043 * cut + 0.013 * fray) / nx as f32,
            uv[1] + (0.20 * cut + 0.045 * fray) / ny as f32,
        ];
        let shelter = noise(q, nx + 1, ny + 1);
        let fibre = noise(q, nx * 4, ny * 2);
        let split = noise(q, nx * 8, ny * 3);
        // Long strips tear through a larger weathered patch. Only the
        // portion with an intact intermediate layer can carry old bark.
        let bond = 0.35 * shelter + 0.55 * fibre + 0.26 * split + 0.085 * fray + 0.59 * (age - 0.5);
        let middle = band(bond + 0.12);
        let grey = middle * band(bond - 0.17 + 0.16 * cut);
        // Bleached fibres run down a retained strip. Adjacent strips
        // can differ in value without outlining the edge of every flake.
        let bleach = band(fibre + 0.36 * split - 0.40);
        let strip = band(shelter - 0.25 + 0.38 * fibre + 0.12 * fray);
        let stain = (0.21 * drift + 0.35 * split + 0.52 * bleach - 0.54 * middle
            + 0.68 * strip * grey
            + 0.06)
            .clamp(-1., 1.);
        Self {
            grey,
            stain,
            rise: (1.42 * middle + 1.66 * grey + 0.41 * shelter + 0.64 * split)
                * (0.65 + 0.72 * age),
        }
    }
}

impl CorkTile {
    pub fn grow(seed: u64) -> Self {
        let grid = super::fracture::Grid {
            columns: 160,
            rows: 73,
            tile: true,
        };
        let Ok(cells) = super::fracture::grow(
            grid,
            seed,
            0.089,
            3,
            |i| {
                let u = (i % grid.columns) as f32 / grid.columns as f32;
                let v = (i / grid.columns) as f32 / grid.rows as f32;
                0.642 + 0.194 * noise([u, v], 8, 5) + 0.086 * noise([u, v], 32, 20)
            },
            &|| Ok::<_, std::convert::Infallible>(()),
        );
        Self { grid, cells }
    }

    pub fn sample(&self, uv: [f32; 2]) -> Cork {
        // Wander along the grain, then blend coverage for each island.
        // Only the interface between *different* islands can open a seam.
        // Small runs in the fibres deflect adjacent crack fronts together.
        let chip = noise(uv, 224, 139);
        let fine = noise(uv, 94, 54) + 0.37 * chip;
        let x = (uv[0] + 0.013 * noise(uv, 11, 4) + 0.0051 * noise(uv, 32, 15) + 0.00236 * fine)
            .rem_euclid(1.)
            * self.grid.columns as f32;
        let y = (uv[1] + 0.018 * noise(uv, 12, 7) + 0.0068 * noise(uv, 65, 44) + 0.003 * fine)
            .rem_euclid(1.)
            * self.grid.rows as f32;
        let col = x as usize % self.grid.columns;
        let shifted = y + self.grid.rows as f32 - 0.5 * (col % 2) as f32;
        let i = col + ((shifted as usize) % self.grid.rows) * self.grid.columns;
        let [r, t, _, _, _, b] = self.grid.neighbours(i);
        let (u, v) = (x.fract(), shifted.fract());
        let (points, weights) = if v < 0.5 * u {
            ([i, b, r], [1. - u, 0.5 * u - v, 0.5 * u + v])
        } else if v > 1. - 0.5 * u {
            (
                [t, r, self.grid.neighbours(t)[0]],
                [1. - u, 0.5 * u + 1. - v, 0.5 * u + v - 1.],
            )
        } else {
            ([i, r, t], [1. - v - 0.5 * u, u, v - 0.5 * u])
        };
        let span = points.map(|k| self.cells[k]);
        let mut chosen = span[0];
        let mut coverage = 0.;
        for cell in span {
            let mut area = 0.;
            for j in 0..3 {
                if span[j].island == cell.island {
                    area += weights[j];
                }
            }
            if area > coverage {
                chosen = cell;
                coverage = area;
            }
        }
        // Adjacent points on one remnant can have different exposure
        // dates and attachment states. Interpolate inside that remnant
        // only, otherwise the triangles show through the wood grain.
        let mut exposed = 0.;
        let mut loose = 0.;
        for (cell, w) in span.into_iter().zip(weights) {
            if cell.island == chosen.island {
                exposed += w * cell.weathering();
                if cell.loose {
                    loose += w;
                }
            }
        }
        let lip = loose / coverage;
        let survival = f32::from(chosen.layer) / 3.;
        let age = 0.79 * exposed / coverage + 0.21 * survival;
        let rim = (3.79 * (0.72 + 0.056 * chip + 0.032 * fine - coverage)).clamp(0., 1.);
        let wear = (0.65 + 0.22 * lip + 0.31 * fine + 0.16 * chip).clamp(0.16, 1.);
        let recess = rim * rim * wear;
        let edge = 4. * rim * (1. - rim) * wear;
        Cork {
            age,
            height: 0.169 * survival + 0.073 * edge * (0.58 + lip) - 0.093 * recess,
            recess,
            edge,
        }
    }
}
