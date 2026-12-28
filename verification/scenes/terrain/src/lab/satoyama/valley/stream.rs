//! Keep the broad valley floor independent of the short steps in the water.
use super::*;
use sashiko::terrain::{Meadow, TerrainDetail, WaterSheet};
use sashiko_world_cook::terrain::RiverProfile;
use sashiko_world_cook::terrain::granite::RIVER_STONES;

// X, Z, water elevation, channel depth and current. A short apron at
// each end blends into the original channel before the next bend.
const REACH: &[[f32; 5]] = &[
    [112., -42., 0.66, 0.51, 1.22],
    [106., -37.7, 0.57, 0.34, 1.10],
    [103., -35.48, 0.49, 0.22, 2.04],
    [100., -33.34, 0.10, 0.29, 1.86],
    [96., -32.18, 0.048, 0.37, 0.58],
    [90., -30.82, 0.004, 0.45, 0.67],
    [86., -29.92, -0.075, 0.21, 2.17],
    [82., -28.38, -0.375, 0.31, 1.65],
    [78., -25.5, -0.408, 0.47, 0.73],
    [74., -22.1, -0.505, 0.21, 2.05],
    [71., -19.6, -0.812, 0.26, 1.85],
    [68., -16., -0.89, 0.35, 1.04],
    [66.45, -10.7, -0.936, 0.24, 1.87],
    [66., -8., -1.045, 0.32, 1.68],
    [66., 0., -1.15, 0.48, 1.15],
    [66., 9., -1.24, 0.67, 1.04],
];

pub(super) fn river() -> (BrushPath, TerrainEffect) {
    let mut knots: Vec<_> = CHANNEL
        .iter()
        .map(|&[x, z, y]| [x, z, y, 0.81, 1.55])
        .collect();
    knots.splice(12..19, REACH.iter().copied());
    let brush = path(
        &knots.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>(),
        8.4,
        0.225,
    );
    let samples = |i: usize| knots.iter().map(|p| p[i]).collect();
    (
        brush,
        TerrainEffect::River {
            levels: samples(2),
            depth: RiverProfile::Knots(samples(3)),
            speed: RiverProfile::Knots(samples(4)),
        },
    )
}

struct Seed(u32);

/// One pass, including both endpoints, takes STREAM_STEPS + 1 samples.
pub const STREAM_STEPS: u32 = 600;

/// A low downstream traverse of the whole reach. A continuous tangent on
/// each bend lets the same path drive motion captures and timing samples.
pub fn stream_run(tick: u32) -> (Vec3, Vec3) {
    const ROUTE: [[f32; 3]; 11] = [
        [108., 1.60, -38.95],
        [103., 1.39, -35.38],
        [98., 0.96, -32.34],
        [92.55, 0.83, -30.86],
        [86.55, 1.08, -29.92],
        [81.22, 1.46, -27.78],
        [76.66, 1.04, -24.2],
        [72.52, 0.52, -20.89],
        [68.23, -0.05, -16.45],
        [66.4, -0.21, -10.74],
        [66.05, -0.36, -4.76],
    ];
    let point = |t: f32| {
        let i = (t as usize).min(ROUTE.len() - 2);
        let u = t - i as f32;
        let [a, b, c, d] = [i.saturating_sub(1), i, i + 1, (i + 2).min(ROUTE.len() - 1)]
            .map(|k| Vec3::from(ROUTE[k]));
        let p = (b - c) * 3. + (d - a);
        b + ((c - a) + ((c - b) * 2. - (c - a) - p + p * u) * u) * (0.5 * u)
    };
    let t = (tick.saturating_sub(1) % (2 * STREAM_STEPS)) as f32 / 60.;
    let t = 10. - (10. - t).abs();
    let p = point(t);
    let forward = (point((t + 0.92).min(10.)) - point((t - 0.32).max(0.))).normalize_or_zero();
    (
        p,
        p + Vec3::new(
            forward.x(),
            -0.131 + 0.18 * (t - 8.).clamp(0., 1.),
            forward.z(),
        ),
    )
}

impl Seed {
    fn draw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
    fn offset(&mut self, spread: f32) -> f32 {
        (self.draw() - 0.5) * 2. * spread
    }
}

pub(super) const WINDOW: sashiko::terrain::StreamReach = sashiko::terrain::StreamReach {
    min: [55., -47.],
    max: [117., 9.],
    seed: 195075,
};

pub(super) fn dress(
    doc: &mut TerrainDocument,
    bed: &TerrainDetail,
    water: &WaterSheet,
) -> Result<()> {
    let rocks = doc
        .bedrock
        .as_mut()
        .and_then(|r| r.rocks.as_mut())
        .ok_or("missing granite")?;
    let meadow = doc.scene.meadow.as_mut().ok_or("missing valley grass")?;
    shape_shelves(&mut rocks.pins, bed)?;
    bank_grass(meadow);
    place_stones(rocks, bed, water)
}

fn shape_shelves(pins: &mut [RockPin], bed: &TerrainDetail) -> Result<()> {
    // Preserve the shallows between the two runs. Lower the submerged
    // sill as the bed rises, retaining the original bank silhouettes.
    for pin in pins {
        let [x, _, z] = pin.pose.center.to_array();
        if pin.kind != RockKind::Wall
            && REACH.windows(2).any(|s| {
                let [a, b, ..] = s[0];
                let (u, v) = (s[1][0] - a, s[1][1] - b);
                let t = (((x - a) * u + (z - b) * v) / (u * u + v * v)).clamp(0., 1.);
                (x - a - u * t).hypot(z - b - v * t) < 6.4
            })
        {
            pin.prototype = (RIVER_STONES.start + pin.id as usize % RIVER_STONES.len()) as u16;
        }
        if (94. ..99.).contains(&x) && (-34.2..-30.).contains(&z) {
            let size = pin.pose.size;
            pin.pose.size = Vec3::new(size.x() * 0.73, size.y() * 0.33, size.z() * 0.74);
            pin.pose.tilt *= 0.43;
        }
        if (91. ..96.).contains(&x) && (-36. ..-35.).contains(&z) {
            let q = pin.pose.size;
            let s = if x < 93. { 0.74 } else { 0.58 };
            pin.pose.size = Vec3::new(q.x() * s, q.y() * s * 1.04, q.z() * s);
            pin.pose.tilt *= 0.62;
            if x < 93. {
                pin.pose.center += Vec3::new(-0.24, 0., 0.05);
            }
        }
        // Separate the toes of the two shelves from the adjacent grass.
        if (60.5..62.).contains(&x) && (-8.6..-6.5).contains(&z) {
            pin.pose.center += Vec3::new(0.54, 0., -0.37);
        }
        if (69. ..71.).contains(&x) && (-8.6..-7.).contains(&z) {
            pin.pose.center += Vec3::new(-0.22, 0., -0.27);
            pin.prototype = RIVER_STONES.start as u16;
        }
        if RIVER_STONES.contains(&(pin.prototype as usize)) {
            let [x, _, z] = pin.pose.center.to_array();
            let y = bed.height([x, z]).ok_or("missing stream bed")?;
            pin.pose.center = Vec3::new(x, y + 0.03 * pin.pose.size.y(), z);
        }
    }
    Ok(())
}

fn dense_patch(meadow: &mut Meadow, path: Vec<[f32; 2]>, radius: f32, cogon: u8, stature: u8) {
    for paint in [
        GrassPaint::Exclude(false),
        GrassPaint::Density(Some(97)),
        GrassPaint::Cogon(Some(cogon)),
        GrassPaint::Stature(Some(stature)),
    ] {
        meadow.strokes.push(GrassStroke {
            path: path.clone(),
            radius,
            paint,
        });
    }
}

fn bank_grass(meadow: &mut Meadow) {
    for pair in REACH.windows(2) {
        let [[x, z, ..], [a, b, ..]] = [pair[0], pair[1]];
        if b > -3. {
            continue;
        }
        for (radius, paint) in [
            (7.2, GrassPaint::Exclude(false)),
            (7.2, GrassPaint::Density(Some(83))),
            (7.2, GrassPaint::Cogon(Some(78))),
            (7.6, GrassPaint::Stature(Some(43))),
            (4.4, GrassPaint::Stature(Some(16))),
            (3.84, GrassPaint::Density(Some(36))),
        ] {
            meadow.strokes.push(GrassStroke {
                path: vec![[x, z], [a, b]],
                radius,
                paint,
            });
        }
    }
    // Low grazed areas below the pine and around the bridge landings.
    for (path, radius, stature) in [
        (vec![[88., -35.72], [93.1, -35.5], [99.1, -36.75]], 3.6, 17),
        (vec![[92., -34.9], [98.6, -35.5]], 1.9, 10),
        (vec![[61.3, -14.98], [62., -10.], [61.6, -4.3]], 1.9, 40),
        (vec![[70., -10.6], [70.7, -4.]], 1.7, 34),
    ] {
        meadow.strokes.push(GrassStroke {
            path,
            radius,
            paint: GrassPaint::Stature(Some(stature)),
        });
    }
    // Short woodland grass around the exposed roots, thinning into
    // patches of washed gravel on the inside bend of the stream.
    dense_patch(
        meadow,
        vec![[88.7, -36.8], [93.6, -41.9], [96.1, -43.3]],
        3.80,
        72,
        27,
    );
    // A well-trodden strip beneath the pine, and upright tufts growing
    // back where the ground drops toward the shingle.
    for (path, radius, paint) in [
        (
            vec![[88.1, -36.9], [90.42, -38.27], [92.64, -39.1]],
            0.50,
            GrassPaint::Cogon(Some(35)),
        ),
        (
            vec![[88.6, -37.04], [90.46, -38.33], [92.38, -38.98]],
            0.39,
            GrassPaint::Density(Some(68)),
        ),
        (
            vec![[89.15, -36.21], [90.43, -36.88], [92.22, -37.93]],
            1.06,
            GrassPaint::Stature(Some(43)),
        ),
        (
            vec![[93.29, -36.68], [96.5, -37.44]],
            0.84,
            GrassPaint::Stature(Some(37)),
        ),
    ] {
        meadow.strokes.push(GrassStroke {
            path,
            radius,
            paint,
        });
    }
    for (path, radius) in [
        (
            vec![
                [90.1, -35.25],
                [93.8, -36.22],
                [96.42, -36.56],
                [99.17, -37.12],
            ],
            0.86,
        ),
        (
            vec![[97.9, -28.41], [100.87, -29.1], [104.85, -31.82]],
            0.62,
        ),
        (vec![[69.84, -10.02], [69.8, -7.66], [69.62, -5.]], 0.85),
    ] {
        meadow.strokes.push(GrassStroke {
            path,
            radius,
            paint: GrassPaint::Density(Some(11)),
        });
    }
    // Tufts behind the exposed gravel, clear of the bridge approach.
    dense_patch(
        meadow,
        vec![
            [72.31, -10.64],
            [71.29, -8.1],
            [71.95, -6.43],
            [71.14, -4.69],
            [71.6, -3.71],
            [70.91, -2.98],
        ],
        1.19,
        83,
        86,
    );
    dense_patch(
        meadow,
        vec![
            [100.06, -27.17],
            [102.44, -28.68],
            [103.9, -30.07],
            [105.36, -31.14],
            [106.72, -32.49],
        ],
        0.97,
        83,
        72,
    );
}

fn place_stones(rocks: &mut RockRecipe, bed: &TerrainDetail, water: &WaterSheet) -> Result<()> {
    let mut random = Seed(97413);
    let mut stone =
        |x: f32, z: f32, width: f32, height: f32, length: f32, rise: f32| -> Result<()> {
            let y = bed.height([x, z]).ok_or("stream stone outside terrain")?;
            rocks.pins.push(RockPin {
                id: 1 + rocks.pins.len() as u64,
                kind: if width < 0.43 {
                    RockKind::Scree
                } else {
                    RockKind::Block
                },
                prototype: (RIVER_STONES.start
                    + (RIVER_STONES.len() as f32 * random.draw()) as usize)
                    as u16,
                pose: RockPose {
                    center: Vec3::new(x, y + height * rise, z),
                    size: Vec3::new(width, height, length),
                    yaw: random.offset(std::f32::consts::PI),
                    tilt: random.offset(0.39),
                },
            });
            Ok(())
        };
    // Staggered ledges constrict the current without closing the central run.
    for [x, z, w, h, d] in [
        [99.5, -32.01, 1.68, 1.16, 1.42],
        [101.4, -32.51, 1.17, 0.65, 1.53],
        [102.26, -33.5, 0.99, 0.58, 1.27],
        [101.2, -35.93, 1.04, 0.87, 0.84],
        [102.38, -36.34, 1.19, 0.49, 1.05],
        [103.55, -38.3, 1.54, 1.28, 1.73],
        [105.6, -36.76, 0.77, 0.63, 1.39],
        [105.8, -39.75, 1.94, 1.58, 2.35],
        [110.7, -40.42, 0.9, 0.85, 1.12],
        [111.12, -38.5, 2.48, 1.85, 2.05],
        [107.4, -35.07, 1.56, 1.30, 2.14],
        [84.8, -31.58, 1.34, 0.96, 1.96],
        [83.7, -27.53, 2.16, 1.07, 2.3],
        [82.31, -31.09, 1.93, 1.38, 2.28],
        [78.7, -28.49, 2.35, 1.44, 1.75],
        [74.8, -20.62, 1.66, 1.32, 1.74],
        [72.76, -22.48, 1.2, 0.97, 1.11],
        [70.49, -21.1, 1.64, 1.11, 1.06],
        [72.31, -18.64, 1.31, 0.91, 1.29],
        [94.1, -34.36, 1.29, 0.74, 1.56],
        [104.1, -35.15, 0.93, 0.61, 0.83],
        [91.4, -26.22, 1.34, 0.85, 1.46],
    ] {
        stone(x, z, w, h, d, 0.035)?;
    }
    // Trace the two actual wet lines every half metre, including under
    // the approach to the bridge. The small fans reach under the water.
    let mut rng = Seed(12818);
    for pair in REACH.windows(2) {
        let [[x, z, ..], [a, b, ..]] = [pair[0], pair[1]];
        let length = (a - x).hypot(b - z);
        let count = (length * 1.8).ceil() as usize;
        for i in 0..count {
            let t = (i as f32 + 0.5 + rng.offset(0.28)) / count as f32;
            let p = [x + t * (a - x), z + t * (b - z)];
            if p[1].abs() < 2.6 {
                continue;
            }
            for side in [-1., 1.] {
                let at = |s: f32| {
                    [
                        p[0] - (b - z) * s * side / length,
                        p[1] + (a - x) * s * side / length,
                    ]
                };
                let mut edge = 0.;
                while edge < 7.
                    && bed
                        .hit(at(edge))
                        .and_then(|h| water.visible_height(h, 0.))
                        .is_some()
                {
                    edge += 0.16;
                }
                if edge < 1. || edge >= 7. {
                    continue;
                }
                let n = if rng.draw() < 0.45 { 1 } else { 2 };
                for k in 0..n {
                    let [u, v] = at(edge + rng.offset(1.32));
                    if (u - 88.).hypot(v + 36.) < 1.36 || (u - 61.).hypot(v + 15.) < 1.48 {
                        continue;
                    }
                    let width =
                        0.13 + rng.draw().powi(2) * if k == 0 && p[1] < -15. { 0.68 } else { 0.28 };
                    stone(
                        u + rng.offset(0.34),
                        v + rng.offset(0.34),
                        width,
                        width * (0.58 + rng.offset(0.16)),
                        width * (0.9 + rng.offset(0.28)),
                        rng.offset(0.1),
                    )?;
                }
            }
        }
    }
    // Let the gravel fan taper into an upstream shelf of exposed stones.
    for [x, z, w, h, d] in [
        [91.29, -34.02, 1.12, 0.95, 1.23],
        [96.25, -35.71, 0.56, 0.31, 0.47],
        [97.18, -35.99, 0.39, 0.27, 0.40],
        [112.76, -43.49, 1.69, 1.51, 1.52],
        [114.94, -41.29, 2.14, 1.96, 1.85],
        [115.96, -44.65, 2.42, 1.65, 2.66],
        [122.54, -38.18, 2.23, 2.15, 2.51],
        [123.45, -39.71, 1.92, 1.76, 1.38],
        [61.83, -9.56, 0.73, 0.62, 0.88],
        [61.49, -9.67, 0.54, 0.39, 0.42],
        [69.84, -2.4, 0.71, 0.74, 0.96],
        [70.12, -2.1, 0.59, 0.54, 0.57],
        // Scour pulls the smaller fragments out of the shadow of the
        // masonry and leaves a tongue of gravel along the far bank.
        [69.68, -3.05, 0.49, 0.49, 0.73],
        [69.93, -3.24, 0.38, 0.43, 0.35],
        [69.44, -4.35, 0.45, 0.43, 0.57],
        [69.51, -5.68, 0.47, 0.60, 0.89],
        [69.69, -5.43, 0.91, 0.79, 0.66],
        [69.38, -6.45, 0.82, 0.56, 0.66],
        [68.48, -8.87, 0.52, 0.34, 0.58],
        [68.16, -9.16, 0.58, 0.28, 0.71],
        [68.71, -9.54, 0.45, 0.41, 0.62],
        [62.61, -8.94, 0.43, 0.52, 0.68],
        [63.08, -9.41, 0.32, 0.32, 0.31],
        [62.58, -9.16, 0.57, 0.62, 0.63],
        [118.41, -41.96, 1.48, 1.26, 1.86],
        [119.14, -40.84, 1.14, 1.06, 1.61],
        [117.43, -42.77, 2.12, 1.59, 1.65],
        [121.81, -42.33, 1.73, 1.05, 1.4],
        [124.72, -42.46, 1.57, 1.62, 1.96],
    ] {
        stone(x, z, w, h, d, 0.11)?;
    }
    Ok(())
}

pub(super) fn canopy(scene: &mut TerrainLayout, stock: &[Stock<'_>]) {
    let mut rng = Seed(858421);
    let mut id = 400;
    let mut plant = |kind: usize, x: f32, z: f32, scale: f32, yaw: f32| {
        let nursery = &stock[kind];
        let asset = nursery.variants[if id == 400 { 0 } else { id as usize % 3 }].to_owned();
        scene
            .woodland
            .insert(asset.clone(), nursery.material.to_owned());
        scene.plants.push(Plant {
            id,
            asset,
            xz: [x, z],
            scale,
            yaw,
            trunk: nursery.trunk,
        });
        id += 1;
    };
    // A darker second row of broadleaves frames a sunny opening on
    // the right bank. Leave the old pine and the approaches in the clear.
    for (kind, x, z, scale, yaw) in [
        (1, 101.52, -45.6, 0.68, 1.01),
        (0, 122.1, -27.6, 0.79, 0.38),
        (1, 110.85, -48.62, 0.95, 1.11),
        (1, 124.1, -49.12, 0.83, 4.75),
        (0, 127.1, -31.18, 0.68, 1.56),
        (2, 127.2, -51.32, 1.02, 0.91),
        (1, 82.8, -36.47, 0.84, 4.72),
        (0, 77.8, -31.92, 0.95, 5.66),
        (0, 78.15, -17.19, 0.85, 4.98),
        (0, 69.84, -27.11, 0.84, 2.3),
        (1, 66.4, -23.88, 0.74, 3.58),
        (0, 75.6, -14.63, 0.72, 1.7),
        (1, 58.21, -21.9, 0.82, 1.66),
        (1, 73.45, 18.51, 0.76, 2.17),
        (0, 88.74, 12.61, 0.81, 2.15),
        (1, 92.44, 18.26, 0.94, 2.91),
        (0, 97.03, 14.75, 1.01, 3.26),
        (0, 101.33, 21.37, 0.88, 2.76),
        (2, 104.33, 25.26, 1.06, 1.1),
        (1, 108.46, 27.95, 0.94, 1.8),
        (0, 106.51, 20.88, 0.89, 3.8),
        (0, 99.73, 32.83, 1.04, 2.3),
        (0, 89.38, 28.54, 1.15, 4.3),
        (0, 133.5, -55.62, 0.83, 1.3),
        (1, 130.54, -33.24, 0.91, 2.3),
        (3, 114.41, -28.18, 1.23, 2.5),
        (3, 117.69, -29.33, 0.97, 1.4),
        (3, 117.1, -26.28, 1.33, 3.6),
        (3, 121.89, -26.37, 1.17, 0.9),
        (3, 125.32, -30.08, 1.37, 4.1),
        (3, 88.93, 9.61, 1.43, 5.6),
        (3, 89.42, 11.83, 1.32, 3.8),
        (3, 95.68, 9.87, 1.63, 1.7),
        (3, 92.34, 9.13, 1.55, 1.85),
        (3, 96.47, 11.28, 1.22, 3.5),
        (0, 106.74, 15.59, 0.89, 1.92),
        (2, 112.18, 22.12, 1.17, 2.97),
        (0, 118.21, 30.78, 0.79, 1.3),
        (1, 113.05, 32.79, 0.88, 1.3),
        (1, 122.06, 26.55, 1.12, 2.5),
        (3, 120.53, -24.7, 1.55, 5.5),
        (3, 121.43, -26.4, 1.78, 4.5),
        (3, 119.32, -27.41, 1.25, 3.5),
        (3, 126.43, -26.18, 1.47, 6.1),
        // Close the understorey at the bend before the open hillside.
        (1, 121.81, -19.01, 0.84, 4.5),
        (0, 126.61, -16.37, 0.91, 1.12),
        (1, 119.23, -13.06, 0.82, 2.23),
        (0, 128.31, -23.33, 1.01, 0.89),
        (1, 132.5, -47.7, 1.05, 2.16),
        (0, 138.16, -49.19, 0.76, 1.06),
        (3, 112.54, -24.32, 1.31, 3.71),
        (3, 113.24, -22.1, 1.62, 2.46),
        (3, 113.94, -19.45, 1.15, 5.2),
        (3, 115.35, -21.74, 1.49, 1.97),
        (3, 115.91, -17.22, 1.63, 1.13),
        (3, 117.71, -17.91, 1.40, 3.44),
        (3, 117.21, -15.21, 1.53, 4.14),
        (3, 111.89, -35.16, 0.92, 1.25),
        (3, 113.89, -35.54, 1.11, 3.8),
        (3, 116.61, -35.8, 1.34, 3.12),
        (3, 120.68, -36.14, 1.31, 4.58),
        (3, 121.33, -46.03, 1.54, 2.7),
        (3, 118.96, -45.89, 1.07, 1.28),
        (3, 116.25, -47.2, 1.33, 0.97),
        (3, 131.18, -44.70, 1.34, 4.45),
        (3, 128.91, -45.07, 1.18, 2.43),
        (3, 135.16, -45.29, 1.56, 5.85),
        (3, 139.41, -46.59, 1.28, 0.52),
        (3, 92.16, 7.87, 1.16, 1.05),
        (3, 97.63, 11.7, 1.38, 3.4),
        (3, 99.45, 12.24, 1.15, 4.32),
        (3, 101.31, 12.94, 1.44, 5.69),
    ] {
        plant(kind, x, z, scale, yaw);
    }
    for pair in REACH.windows(2) {
        let [[x, z, ..], [a, b, ..]] = [pair[0], pair[1]];
        let length = (x - a).hypot(z - b);
        for _ in 0..(length * 0.87) as usize {
            let t = rng.draw();
            let across = (5.9 + rng.draw() * 4.3) * if rng.draw() < 0.5 { -1. } else { 1. };
            let u = x + (a - x) * t - (b - z) * across / length;
            let v = z + (b - z) * t + (a - x) * across / length;
            if v.abs() > 6.4
                && (u - 88.).hypot(v + 36.) > 1.83
                && (u - 60.4).hypot(v + 11.2) > 2.1
                && (u - 95.).hypot(v + 41.2) > 3.28
                && (u - 93.1).hypot(v + 37.8) > 3.2
                && (u - 59.6).hypot(v + 6.4) > 2.32
                && (u - 61.).hypot(v + 15.) > 1.72
                && (u - 101.4).hypot(v + 29.02) > 1.32
            {
                plant(
                    3,
                    u,
                    v,
                    0.34 + rng.draw().powi(2) * 0.83,
                    rng.offset(std::f32::consts::PI),
                );
            }
        }
    }
    // Stop short of the original meadow sightline. From low down in
    // the pool these separate groups break up the far side of the bend.
    for (kind, x, z, scale, yaw) in [
        (0, 53.7, -15.5, 0.86, 1.34),
        (1, 50.4, -10.28, 0.78, 4.23),
        (3, 56.06, -16.37, 1.54, 2.91),
        (3, 54.86, -13.34, 1.78, 3.81),
        (3, 56.84, -12.9, 1.06, 0.61),
        (3, 52.4, -11.28, 1.25, 1.74),
        (3, 52.9, -18.57, 1.88, 4.07),
        (3, 55.9, -18.34, 1.84, 1.85),
        (3, 57.8, -17.6, 1.08, 4.15),
        (3, 112.79, -46.13, 1.11, 3.66),
        (3, 114.81, -45.77, 1.44, 2.1),
        (3, 117.42, -45.25, 1.31, 1.4),
        (3, 127.41, -33.18, 1.73, 1.19),
        (3, 128.89, -32.01, 1.83, 1.86),
        (3, 132.83, -30.71, 1.94, 2.5),
        (3, 135.1, -31.83, 1.47, 3.19),
        (0, 136.41, -31.06, 0.72, 1.79),
    ] {
        plant(kind, x, z, scale, yaw);
    }
}
