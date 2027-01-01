//! Short scars break up the road cut, high crags and tributary banks.
//! A single fall line locates the exposed joint, the debris tongue, and
//! the two strips of regrowth on its flanks.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Slip {
    pub head: [f32; 2],
    pub toe: [f32; 2],
    pub radius: f32,
    bend: f32,
}

impl Slip {
    pub fn at(self, t: f32, offset: f32) -> [f32; 2] {
        let [x, z] = self.head;
        let [u, v] = [self.toe[0] - x, self.toe[1] - z];
        let side = (offset + self.bend * (4. * t * (1. - t))) / u.hypot(v);
        [x + u * t - v * side, z + v * t + u * side]
    }
    fn flank(self, side: f32) -> [[f32; 2]; 3] {
        let r = self.radius * side;
        [
            self.at(0.12, r * 0.82),
            self.at(0.53, r * 0.91),
            self.at(0.91, r * 1.15),
        ]
    }
}

// Heads and toes surveyed in metres on the graded bed. The two steeper
// joint sets either side of the tor shed much larger plates than the
// weathered cut beside the forest path.
pub(super) fn scars() -> impl Iterator<Item = Slip> {
    [
        [140.3, -0.1, 134.6, -8.1, 1.64, 0.69],
        [155.6, 1.3, 153.6, -8.3, 2.19, -0.81],
        [172.7, -2.7, 165.7, -9.6, 1.86, 1.15],
        [180.3, -92.8, 183.4, -85.4, 1.62, -0.77],
        [190., -103.7, 195.8, -94.5, 2.25, 0.93],
        [209.6, -115.8, 210.9, -111.4, 1.46, -0.34],
        [200., -140.6, 194.7, -140.9, 1.67, 0.66],
        [194.3, -150.4, 187.4, -145.5, 2.04, -0.88],
        [175.5, -159.6, 170.5, -155., 1.39, 0.51],
        [139.1, -187.6, 144.7, -178.3, 2.47, 1.13],
        [151.6, -189., 150.5, -181., 2.09, -0.83],
        [155.7, -187.7, 158.7, -182.7, 1.53, 0.56],
        [182.7, -187., 178.3, -185.8, 1.71, -0.38],
        [175.7, -203.8, 174.7, -193., 2.15, 1.17],
        [164.5, -198.5, 167.1, -194.7, 1.47, -0.53],
        [140.9, -199.7, 148.3, -196.4, 2.35, -0.77],
        [146.9, -209.9, 154.2, -201.4, 2.71, 0.82],
        [152.5, -211.8, 159.5, -203.1, 1.86, 1.08],
        [157.5, -213.3, 165.5, -205.4, 2.07, -0.73],
        [181.7, -227.8, 179.6, -220., 1.51, -0.39],
        [153.8, -219.2, 163.8, -223.7, 2.24, 0.77],
        [150.5, -226.1, 158.8, -233.6, 2.04, -1.14],
        [135.3, -233.4, 135.8, -244.3, 2.32, 1.05],
        [109.8, -218.8, 101., -225.2, 2.01, -1.07],
        [107.1, -214.3, 102.6, -214.7, 1.46, 0.41],
        [113.1, -210.6, 107., -209.6, 2.24, 0.68],
        [116.6, -206., 111.9, -201.1, 1.58, 0.39],
        [104.3, -200.4, 104.9, -195.2, 1.51, -0.55],
        // Small failures where the two tributaries undercut the outside
        // of a bend. Keep the aprons on the bank, clear of the thalweg.
        [214.3, -142.8, 210.9, -137.3, 1.39, -0.46],
        [217.9, -138.4, 214.2, -134.2, 1.17, 0.52],
        [219.7, -135.8, 216.5, -132.4, 1.68, -0.37],
        [222.7, -132.2, 219.3, -130.3, 1.28, 0.32],
        [331.3, -177.8, 335.7, -174., 1.65, -0.75],
        [346.6, -174.4, 341.1, -172., 1.32, 0.53],
        [332.2, -168.7, 335.96, -165.76, 1.12, -0.26],
    ]
    .into_iter()
    .map(|[x, z, a, b, radius, bend]| Slip {
        head: [x, z],
        toe: [a, b],
        radius,
        bend,
    })
}

pub(super) fn carve(doc: &mut TerrainDocument) {
    let mut layer = TerrainLayer::new(12, "切土の崩れと岩屑の舌");
    for s in scars() {
        let r = s.radius;
        let upper = [s.head, s.at(0.31, 0.), s.at(0.61, 0.)];
        let apron = [s.at(0.59, 0.), s.at(0.86, 0.)];
        // Only the deepest failures cut a new channel into the bed.
        // The narrow spalls shed loose rock onto the existing cut face.
        if r >= 1.85 {
            stroke(
                &mut layer,
                path(&upper, 0.62 * r, 0.12),
                TerrainEffect::Lower { metres: 0.29 * r },
            );
        }
        stroke(
            &mut layer,
            path(&apron, 0.75 * r, 0.16),
            TerrainEffect::Raise { metres: 0.13 * r },
        );
        stroke(
            &mut layer,
            path(&upper, r, 0.25),
            TerrainEffect::Paint {
                material: [133, 34, 0, 88],
            },
        );
        stroke(
            &mut layer,
            path(&apron, r.min(1.67), 0.34),
            TerrainEffect::Paint {
                material: [47, 19, 0, 189],
            },
        );
        stroke(
            &mut layer,
            path(&[s.head, s.at(0.45, 0.), s.toe], 0.85 * r, 0.33),
            TerrainEffect::GroundCover {
                style: None,
                strength: 1.,
            },
        );
        for side in [-1., 1.] {
            let shade = side * s.bend > 0.;
            stroke(
                &mut layer,
                path(&s.flank(side), r * if shade { 0.53 } else { 0.31 }, 0.12),
                TerrainEffect::GroundCover {
                    style: Some(doc.palette[if shade { 3 } else { 2 }].id.clone()),
                    strength: if shade { 0.8 } else { 0.56 },
                },
            );
        }
    }
    doc.layers.push(layer);
}

fn flanks() -> Vec<GrassStroke> {
    let mut flanks = Vec::new();
    let mut seed = Seed(69114);
    for s in scars() {
        for side in [-1., 1.] {
            let p = s.flank(side);
            let run = GrassStroke {
                path: p.to_vec(),
                radius: s.radius * (0.55 + seed.draw() * 0.46),
                paint: GrassPaint::Exclude(false),
            };
            flanks.push(run);
        }
    }
    flanks
}

pub(super) fn tufts(m: &mut sashiko::terrain::Meadow) {
    let mut seed = Seed(5163);
    for (i, run) in flanks().into_iter().enumerate() {
        for paint in [
            GrassPaint::Density(Some(72)),
            GrassPaint::Cogon(Some(59)),
            GrassPaint::Stature(Some(36 + (41. * seed.draw()) as u8)),
        ] {
            m.strokes.push(GrassStroke {
                path: run.path[i % 2..i % 2 + 2].to_vec(),
                radius: run.radius,
                paint,
            });
        }
    }
}

pub(super) fn regrow(
    scene: &mut TerrainLayout,
    surface: &TerrainSnapshot,
    stock: &[Stock<'_>],
    roads: &[GrassStroke],
) -> Result<()> {
    let flanks = flanks();
    // Low and discontinuous, tallest on the shelves that retain soil.
    ForestLayer {
        seed: 14129,
        bounds: [[96., -252.], [349., 6.]],
        spacing: 1.42,
        clearance: 1.08,
    }
    .scatter(scene, surface, stock, |p| {
        if p.surface.slope_rad > 0.92
            || p.patch(817, 3.72) + 0.52 * p.variation(3) < 0.11
            || !flanks.iter().any(|f| f.touches(p.xz))
            || roads.iter().any(|r| r.touches(p.xz))
        {
            return None;
        }
        let vigor = (1. - p.surface.slope_rad * 0.67) * (0.29 + 0.57 * p.variation(2));
        Some((3, vigor))
    })?;
    Ok(())
}
