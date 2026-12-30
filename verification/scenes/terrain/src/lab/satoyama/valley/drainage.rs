//! Two spring-fed valleys above the old pine. Heights are absolute metres.
//! Work from broad divides down to the thalweg so that the initial erosion
//! solve also sees the side valleys, before cutting the perennial beds.
use super::*;
use sashiko_world_cook::terrain::RiverProfile;

// X, Z, free surface, depth, speed. Let the last reach run with the
// main current. The main channel owns the overlap at each confluence.
const WEST_FORK: &[[f32; 5]] = &[
    [227., -245., 47.6, 0.56, 0.58],
    [221., -232., 40.3, 0.38, 1.93],
    [222., -223., 37.9, 0.57, 0.83],
    [216., -213., 36.8, 0.65, 0.63],
    [212., -200., 32.5, 0.42, 1.84],
    [214., -189., 30.7, 0.53, 1.12],
    [207., -176., 26.2, 0.47, 1.85],
    [205., -168., 24.7, 0.59, 0.82],
    [208., -157., 21.4, 0.42, 1.94],
    [205., -147., 19.55, 0.62, 0.71],
    [209., -137., 17.58, 0.48, 1.26],
    [218., -128., 16.4, 0.58, 0.81],
    [223., -118., 13.56, 0.43, 1.55],
    [221., -107., 10.24, 0.39, 2.04],
    [225., -96., 7.62, 0.5, 1.69],
    [223., -87., 6.94, 0.56, 0.99],
    [216., -76., 6.5, 0.65, 1.14],
];
const EAST_FORK: &[[f32; 5]] = &[
    [341., -259., 51.6, 0.61, 0.67],
    [334., -244., 45.8, 0.45, 1.77],
    [331., -235., 43.2, 0.44, 1.48],
    [335., -225., 42.6, 0.66, 0.72],
    [343., -216., 40.8, 0.48, 1.17],
    [345., -203., 37.4, 0.47, 1.75],
    [339., -195., 33.4, 0.6, 1.32],
    [340., -186., 29.7, 0.42, 2.08],
    [336., -180., 25.8, 0.48, 1.96],
    [339., -171., 21.48, 0.46, 2.12],
    [338., -164., 18.96, 0.55, 1.82],
    [333., -157., 18.03, 0.62, 0.81],
    [329., -145., 17.38, 0.55, 0.93],
    [316., -137., 16.9, 0.64, 1.08],
];
const FORKS: [&[[f32; 5]]; 2] = [WEST_FORK, EAST_FORK];

// Intermittent drainage: narrow head cuts, branching runs and a blunt
// tongue of transported granite at the foot. These are dry in summer.
pub(super) const WASHES: &[[[f32; 2]; 4]] = &[
    [[188., -267.], [193., -243.], [205., -228.], [216., -213.]],
    [[275., -252.], [251., -233.], [240., -216.], [214., -189.]],
    [[259., -216.], [247., -208.], [236., -211.], [232., -207.]],
    [[249., -194.], [239., -175.], [220., -167.], [208., -157.]],
    [[182., -206.], [186., -184.], [195., -163.], [205., -147.]],
    [[279., -280.], [293., -249.], [315., -242.], [331., -235.]],
    [[308., -230.], [315., -216.], [325., -203.], [339., -195.]],
    [[397., -248.], [381., -216.], [368., -202.], [340., -186.]],
    [[34., -213.], [39., -184.], [49., -168.], [44., -143.]],
    [[64., -185.], [61., -168.], [52., -159.], [44., -143.]],
    [[-8., -176.], [8., -161.], [27., -150.], [44., -143.]],
    [[44., -143.], [49., -126.], [39., -108.], [33., -88.]],
];

pub(super) fn carve(doc: &mut TerrainDocument) -> Result<Vec<GrassStroke>> {
    let TerrainSource::Generated { landform } = &mut doc.recipe.source else {
        return Err("missing valley landform".into());
    };
    let mut cuts = TerrainLayer::new(GULLY_LAYER, "小尾根と涸れ沢");
    // Stagger the projecting noses. The fans broaden towards the floor.
    for (spine, radius, height) in [
        ([[250., -265.], [237., -241.], [230., -225.]], 17., 5.7),
        ([[267., -217.], [240., -203.], [222., -185.]], 19., 6.8),
        ([[250., -189.], [228., -174.], [221., -171.]], 12., 3.7),
        ([[182., -205.], [191., -187.], [201., -177.]], 14., 4.4),
        ([[266., -186.], [236., -164.], [215., -141.]], 22., 5.5),
        ([[309., -234.], [316., -226.], [330., -215.]], 17., 5.1),
        ([[367., -254.], [352., -230.], [349., -222.]], 14., 4.3),
        ([[380., -237.], [368., -222.], [355., -205.]], 19., 5.6),
        ([[311., -210.], [317., -195.], [328., -181.]], 21., 5.2),
        ([[65., -180.], [74., -147.], [55., -118.]], 18., 4.8),
        ([[6., -187.], [23., -169.], [34., -159.]], 16., 3.6),
        // Divide the lower reaches from the broad shelf of the trunk river.
        ([[231., -130.], [228., -107.], [227., -91.]], 18., 2.08),
        ([[213., -131.], [216., -110.], [222., -86.]], 12., 1.4),
        ([[343., -177.], [338., -161.], [325., -145.]], 16., 1.62),
    ] {
        landform.stamps.push(Stamp {
            kind: StampKind::Ridge { height },
            area: path(&spine, radius, 0.04),
        });
    }
    // A second, narrower incision cuts through the intervening spur on
    // hanging reaches. Elsewhere the natural fall already drains the fan.
    let floors: [(f32, Option<f32>); WASHES.len()] = [
        (44., None),
        (48., Some(37.1)),
        (40., Some(38.9)),
        (39., Some(34.5)),
        (23., None),
        (65., None),
        (42., Some(39.)),
        (47., Some(42.)),
        (31., None),
        (31., None),
        (21., Some(16.6)),
        (10., None),
    ];
    for (index, (run, (floor, notch))) in WASHES.iter().zip(floors).enumerate() {
        let scale = 0.72 + 0.12 * (index % 4) as f32;
        let [x, z] = run[3];
        let [a, b] = run[2];
        let mouth = [x * 0.73 + a * 0.27, z * 0.73 + b * 0.27];
        // Keep the small channels open where they join one another.
        landform.stamps.push(Stamp {
            area: path(run, 9.4 * scale, 0.03),
            kind: StampKind::Valley {
                floor,
                roughness: 0.63,
            },
        });
        if let Some(floor) = notch {
            let lip = std::array::from_fn(|i| run[1][i] * 0.54 + run[2][i] * 0.46);
            landform.stamps.push(Stamp {
                area: path(&[lip, run[2], run[3]], 8.27 * scale, 0.03),
                kind: StampKind::Valley {
                    floor,
                    roughness: 0.46,
                },
            });
        }
        stroke(
            &mut cuts,
            path(&run[2..], 2.75 * scale, 0.08),
            TerrainEffect::Lower {
                metres: 1.28 * scale,
            },
        );
        stroke(
            &mut cuts,
            path(run, 3.2 * scale, 0.21),
            TerrainEffect::Paint {
                material: [105, 37, 0, 113],
            },
        );
        stroke(
            &mut cuts,
            path(&[mouth, [x, z]], 4.4 * scale, 0.18),
            TerrainEffect::Raise {
                metres: 0.66 * scale,
            },
        );
        stroke(
            &mut cuts,
            path(&[mouth, [x, z]], 4.6 * scale, 0.19),
            TerrainEffect::Paint {
                material: [26, 57, 0, 172],
            },
        );
    }
    doc.layers.push(cuts);
    let mut springs = TerrainLayer::new(8, "岩峰の東の二つの沢");
    let mut clear = Vec::new();
    for (fork, radius) in FORKS.into_iter().zip([4.4, 4.05]) {
        // Use overlapping short valleys to incise a concave longitudinal
        // profile without flattening the banks across the meanders.
        for pair in fork.windows(2) {
            let [[x, z, y, ..], [a, b, h, ..]] = [pair[0], pair[1]];
            let [gx, gz] = landform.grade;
            // The downstream cut overlaps the preceding bend. Use the
            // upstream level plus freeboard, especially at a steep step.
            let floor = y - gx * x - gz * z + 1.42 + 0.29 * (y - h);
            landform.stamps.push(Stamp {
                kind: StampKind::Valley {
                    floor,
                    roughness: 0.78,
                },
                area: path(&[[x, z], [a, b]], 13.8 - (y - h).min(5.) * 0.71, 0.025),
            });
        }
        let area = path(
            &fork.iter().map(|&[x, z, ..]| [x, z]).collect::<Vec<_>>(),
            radius,
            0.36,
        );
        clear.push(GrassStroke {
            path: area.polyline().collect(),
            radius: 2.15,
            paint: GrassPaint::Exclude(true),
        });
        let profile = |i: usize| fork.iter().map(|p| p[i]).collect();
        stroke(
            &mut springs,
            area,
            TerrainEffect::River {
                levels: profile(2),
                depth: RiverProfile::Knots(profile(3)),
                speed: RiverProfile::Knots(profile(4)),
            },
        );
    }
    doc.layers.push(springs);
    Ok(clear)
}
