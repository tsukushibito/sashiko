//! The meadow is a terrain document. No background mesh, sky photograph
//! or camera-space planting. The same file can be cooked for Terrain Walk.
use crate::Result;
pub mod valley;
use sashiko::{
    math::Vec3,
    terrain::{
        GrassPaint, GrassStroke, GridSpec, Plant, ProbeSite, RockKind, RockPose, TerrainSnapshot,
    },
};
use sashiko_world_cook::terrain::{
    BedrockSettings, BrushPath, Stamp, StampKind, TerrainCook, TerrainDocument, TerrainEffect,
    TerrainSource, TerrainStroke,
    granite::{RockPin, RockRecipe},
    planting::{CrownSet, ForestLayer, Stock, fit_crowns},
};
pub const EYE: [f32; 2] = [13.0, 18.85];
pub const OAK: [f32; 2] = [-29., -37.];
pub const TRAIL: [[f32; 2]; 11] = [
    [11., 34.],
    [13.25, 22.],
    [14.79, 16.25],
    [15.29, 15.25],
    [16.93, 13.17],
    [18.91, 11.47],
    [22.45, 9.2],
    [28.4, 6.2],
    [34.3, -2.5],
    [39., -14.],
    [51., -40.],
];
const SUMMITS: [[f32; 2]; 2] = [[82., -178.], [132., -209.]];
fn path(points: &[[f32; 2]], radius: f32, core: f32) -> BrushPath {
    BrushPath {
        points: points.to_owned(),
        radius,
        core,
        spline: points.len() > 2,
    }
}

fn hills(doc: &mut TerrainDocument, wide: bool) -> Result<()> {
    // At 1.5 m base spacing the 16 tiles cover 0.59 km². Road relief
    // is refined independently; rock meshes own the non-heightfield faces.
    doc.recipe.grid = GridSpec {
        origin: [-256, -256],
        spacing_mm: 1500,
        tile_cells: 128,
        tiles: [4, 4],
    }
    .try_into()?;
    doc.recipe.erosion.steps = 4;
    if let Some(r) = &mut doc.rivers {
        r.stride = 2;
        r.width_m = 2.;
    }
    let TerrainSource::Generated { landform: l } = &mut doc.recipe.source else {
        return Err("expected a generated terrain".into());
    };
    l.grade = [0.009, -0.009];
    l.datum = -4.2;
    l.wavelength = 94.;
    l.relief = 7.8;
    l.detail = 0.33;
    l.stamps.clear();
    let mut ridge = |pts: &[[f32; 2]], r, h| {
        l.stamps.push(Stamp {
            area: path(pts, r, 0.02),
            kind: StampKind::Ridge { height: h },
        })
    };
    ridge(
        &[
            [-369., -237.],
            [-206., -254.],
            [-92., -263.],
            [-32., -339.],
            [144., -310.],
            [282., -356.],
            [366., -338.],
        ],
        110.,
        8.,
    );
    ridge(
        &[
            [-342., -170.],
            [-189., -148.],
            [-117., -112.],
            [-53., -156.],
            [35., -204.],
            [65., -201.],
            [152., -235.],
            [274., -255.],
            [363., -262.],
        ],
        112.,
        4.78,
    );
    ridge(
        &[[-20., -263.], [54., -257.], [166., -291.], [271., -306.]],
        103.,
        9.5,
    );
    ridge(&[[-35., -209.], [15., -198.], [97., -220.]], 77., 4.4);
    ridge(
        &[
            [-29., -228.],
            [22., -168.],
            [86., -183.],
            [124., -214.],
            [201., -222.],
            [265., -193.],
        ],
        91.,
        10.1,
    );
    ridge(
        &[[88., -269.], [168., -264.], [248., -183.], [308., -171.]],
        108.,
        11.,
    );
    ridge(
        &[[-198., -107.], [-123., -23.], [-117., 72.], [-163., 144.]],
        66.,
        13.,
    );
    ridge(&[[-195., -143.], [-122., -197.], [-77., -211.]], 68., 5.);
    ridge(&[[-121., -327.], [-79., -313.], [-45., -335.]], 66., 7.);
    ridge(
        &[
            [-63., -211.],
            [-12., -211.],
            [26., -230.],
            [56., -219.],
            [78., -213.],
        ],
        78.,
        7.3,
    );
    ridge(&[[16., -196.], [38., -215.], [69., -226.]], 77., 9.2);
    ridge(&[[209., -228.], [256., -210.], [333., -144.]], 86., 7.2);
    ridge(
        &[[228., -158.], [132., -48.], [125., 69.], [174., 102.]],
        86.,
        if wide { 7. } else { 18. },
    );
    ridge(&[[188., -270.], [305., -225.], [366., -213.]], 98., 10.7);
    ridge(
        &[
            [231., -349.],
            [257., -322.],
            [283., -302.],
            [301., -311.],
            [334., -325.],
            [370., -317.],
        ],
        94.,
        46.2,
    );
    ridge(&[[308., -328.], [334., -326.], [367., -321.]], 43., 17.75);
    ridge(&[[261., -321.], [291., -317.]], 46., 9.7);
    ridge(
        &[
            [-247., -282.],
            [-171., -294.],
            [-104., -270.],
            [-61., -301.],
        ],
        105.,
        5.,
    );
    ridge(
        &[[-105., -288.], [-63., -292.], [-17., -308.], [27., -327.]],
        99.,
        3.2,
    );
    ridge(
        &[
            [-30., -311.],
            [42., -325.],
            [82., -322.],
            [145., -309.],
            [235., -294.],
        ],
        84.,
        14.7,
    );
    ridge(
        &[
            [84., -306.],
            [117., -325.],
            [164., -306.],
            [197., -302.],
            [234., -292.],
        ],
        54.,
        5.6,
    );
    ridge(
        &[[-201., 122.], [-58., 112.], [27., 142.], [121., 127.]],
        75.,
        if wide { 3.5 } else { 18. },
    );
    ridge(
        &[
            [-117., -72.],
            [-105., -97.],
            [-65., -117.],
            [-16., -121.],
            [18., -126.],
            [48., -142.],
        ],
        48.,
        5.8,
    );
    ridge(
        &[[26., -84.], [44., -93.], [82., -127.], [144., -132.]],
        36.,
        6.,
    );
    ridge(&[[79., -178.], [89., -186.]], 41., 17.55);
    ridge(&[[125., -205.], [137., -216.]], 39., 30.2);
    ridge(&[[72., -185.], [90., -188.]], 18., 7.8);
    ridge(&[[126., -215.], [142., -219.]], 19., 7.51);
    // The western spur recedes into a saddle. Keep the old pines
    // on the open shelf clear of the crest of the taller east bank.
    for (points, width, floor, roughness) in [
        (
            vec![[-126., -142.], [-83., -112.], [-67., -101.], [-48., -94.]],
            53.,
            5.8,
            2.5,
        ),
        (
            vec![[-61., -148.], [-66., -192.], [-71., -228.], [-83., -312.]],
            91.,
            9.4,
            3.3,
        ),
    ] {
        l.stamps.push(Stamp {
            area: path(&points, width, 0.015),
            kind: StampKind::Valley { floor, roughness },
        });
    }
    l.stamps.push(Stamp {
        area: path(
            &[[-69., -13.], [-36., 1.], [16., -1.], [73., -18.]],
            71.,
            0.61,
        ),
        kind: StampKind::Plateau { elevation: 0. },
    });
    l.stamps.push(Stamp {
        area: path(
            &[[-38., -11.], [-12., -8.], [26., -19.], [76., -18.]],
            27.,
            0.0,
        ),
        kind: StampKind::Ridge { height: 0.52 },
    });
    l.stamps.push(Stamp {
        area: path(&[[-18., -1.], [3., 0.]], 8., 0.),
        kind: StampKind::Ridge { height: 0.16 },
    });
    // Shallow folds left at the foot of the hill break up the meadow.
    // The trail follows them, including the arc around the main tree.
    for (points, span, height) in [
        (
            vec![[-22., 15.], [-10., 12.], [4., 11.], [10., 9.1], [16., 5.6]],
            6.56,
            0.235,
        ),
        (
            vec![
                [1., 16.],
                [9.2, 15.2],
                [11.7, 14.8],
                [13.5, 13.6],
                [14.3, 11.68],
            ],
            1.88,
            0.124,
        ),
        (
            vec![[10., -18.], [24., -14.], [37., -11.], [49., -8.8]],
            14.41,
            0.238,
        ),
        (vec![[16., 15.4], [26., 9.], [31., 8.]], 4.21, 0.153),
    ] {
        l.stamps.push(Stamp {
            area: path(&points, span, 0.18),
            kind: StampKind::Ridge { height },
        });
    }
    doc.layers[2].strokes.clear();
    let style = doc.palette[1].id.clone();
    // A stonier bed continues under the shoulders of the worn path.
    // Re-establish live cover above it before compacting the centre.
    doc.layers[2].strokes.push(TerrainStroke {
        id: 5,
        area: path(&TRAIL, 3.2, 0.37),
        effect: TerrainEffect::Paint {
            material: [0, 13, 0, 242],
        },
    });
    doc.layers[2].strokes.push(TerrainStroke {
        id: 4,
        area: path(&[[0., -85.]], 325., 0.89),
        effect: TerrainEffect::GroundCover {
            style: Some(doc.palette[3].id.clone()),
            strength: 0.75,
        },
    });
    doc.layers[2].strokes.push(TerrainStroke {
        id: 1,
        area: path(&[[-56., -11.], [55., -10.]], 61., 0.83),
        effect: TerrainEffect::GroundCover {
            style: Some(style),
            strength: 1.,
        },
    });
    doc.layers[2].strokes.push(TerrainStroke {
        // A sparse, dry sward over exposed mineral soil flanks the
        // pressure line. The fine track below leaves its own irregular rim.
        id: 6,
        area: path(&TRAIL, 1.64, 0.34),
        effect: TerrainEffect::GroundCover {
            style: Some(doc.palette[2].id.clone()),
            strength: 0.38,
        },
    });
    doc.layers[2].strokes.push(TerrainStroke {
        id: 7,
        area: path(&TRAIL, 1.36, 0.28),
        effect: TerrainEffect::GroundCover {
            style: None,
            strength: 0.57,
        },
    });
    doc.layers[2].strokes.push(TerrainStroke {
        id: 2,
        area: path(&TRAIL, 0.264, 0.47),
        effect: TerrainEffect::Footpath { depth_m: 0.032 },
    });
    Ok(())
}

fn granite(doc: &mut TerrainDocument, land: &TerrainCook) -> Result<()> {
    let surface = land.surface();
    let mut recipe = RockRecipe::default();
    // A fractured granite shoulder. Each block intersects the slope;
    // the clearings are world-space, independent of the viewing route.
    for (index, [x, z]) in SUMMITS.into_iter().enumerate() {
        let k = if index == 0 { 0.928 } else { 0.879 };
        for (i, [dx, dz, dy, w, h, d, yaw, tilt]) in [
            [0., 1., -2., 9.3, 21., 11., 0.22, 0.62],
            [-6.8, 3.6, -3.4, 9., 21., 10., -0.16, 0.58],
            [5.8, 3.1, -1.6, 6.8, 23., 11., 0.39, 0.5],
            [-1.9, 7.1, -1.65, 9.3, 14., 7.8, 0.16, 0.78],
            [9.9, -0.3, -2.4, 8.6, 13., 13., 0.54, 0.57],
            [-10., 3.4, -2.7, 9., 18., 13., -0.19, 0.82],
            [4., 8., -2.3, 7., 16., 11., 0.23, 0.56],
            [-4.95, -1.1, -2.4, 7.2, 15., 9.2, -0.21, 0.69],
            [1.6, -0.9, -0.7, 12.4, 16., 10., 0.13, 0.54],
            [9., 6.4, -2.2, 6.1, 16., 9., 0.35, 0.48],
            [-9., 12.4, -1.9, 8.1, 13., 8., 0.15, 0.74],
            [-4., 15.4, -2.7, 8.1, 14., 9., -0.18, 0.72],
            [4., 13.4, -1.4, 9.1, 12., 8., 0.25, 0.77],
            [-8.7, -2.3, -2.7, 9.7, 12.4, 12., 0.33, 0.78],
            [-5.3, -4.9, -3.4, 7.6, 13.2, 9.6, 0.41, 0.88],
            [-12.1, -1.7, -3.2, 6.4, 11.7, 11., 0.21, 0.62],
            [-12.7, 5.0, -3.4, 7.6, 12.7, 12., 0.4, 0.82],
            [-14.1, 7.2, -2.8, 5.6, 10.1, 12., 0.3, 0.72],
            // Shattered lip at the roots. Bury the smaller blocks
            // along the same joint set as the outcrop below.
            [-5.8, -7.8, -4., 6.3, 10.5, 8.4, -0.34, 0.11],
            [-1.6, -7.3, -3.5, 4.5, 9.1, 8.7, 0.11, 1.17],
            [2.7, -7.2, -4.1, 6.1, 11.8, 7.3, 0.43, 1.06],
            [6.0, -6.9, -3.1, 5.2, 10.5, 6.9, 0.48, -0.22],
            [7.5, -3.1, -2.3, 6.3, 12.7, 10.6, 0.36, 0.98],
            [12.5, -3.4, -2.8, 4.4, 9.5, 7.7, 0.64, 0.21],
            [-9.1, -5.1, -4.2, 6.9, 10.6, 7.5, 0.56, 0.76],
        ]
        .into_iter()
        .enumerate()
        {
            let (x, z) = (x + (dx - 0.58 * dz) * k, z + dz * k + 5.53);
            let y = surface.height([x, z]).ok_or("summit outside terrain")?;
            recipe.pins.push(RockPin {
                id: 1 + recipe.pins.len() as u64,
                kind: RockKind::Wall,
                prototype: ((3 * i + index * 5 + i / 4) % 12) as u16,
                pose: RockPose {
                    center: Vec3::new(x, y + (dy + 4.36) * k, z),
                    size: Vec3::new(w * 1.24, h * 0.99, d * 0.976) * k,
                    yaw: yaw * 0.38 - 0.964,
                    tilt: -tilt * 0.26 - 0.552,
                },
            });
        }
    }
    // Expose a few clusters of broken gravel on the less compact
    // shoulders. These are ordinary pins and can be moved independently.
    // Their elevation follows the refined tread before terrain partitioning.
    let bed = &land.prepared()?.detail;
    let mut seed = 0x48b10cf3_u32;
    let mut unit = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 16_777_216.
    };
    for pair in TRAIL.windows(2) {
        let [[x, z], [a, b]] = [pair[0], pair[1]];
        let length = (a - x).hypot(b - z);
        let (dx, dz) = ((a - x) / length, (b - z) / length);
        let mut d = unit() * 0.38;
        while d < length {
            let side = if unit() < 0.5 { -1. } else { 1. };
            let verge = side * (0.123 - 0.111 * unit().powi(2));
            let count = 1 + (unit() * 4.) as usize;
            for i in 0..count {
                let along = d + 0.21 * (unit() - 0.5);
                let off = verge + 0.14 * (unit() - 0.5);
                let (px, pz) = (x + dx * along - dz * off, z + dz * along + dx * off);
                let y = bed.height([px, pz]).ok_or("gravel outside landscape")?;
                let width = 0.027 + unit().powi(2) * if i == 0 { 0.039 } else { 0.021 };
                let h = (width * (0.44 + unit() * 0.32)).max(0.02);
                recipe.pins.push(RockPin {
                    id: 1 + recipe.pins.len() as u64,
                    kind: RockKind::Scree,
                    prototype: [3, 6, 7, 9, 11][(5. * unit()) as usize],
                    pose: RockPose {
                        center: Vec3::new(px, y + h * (unit() * 0.16 - 0.073), pz),
                        size: Vec3::new(width, h, (width * (0.64 + 0.35 * unit())).max(0.02)),
                        yaw: unit() * std::f32::consts::TAU,
                        tilt: 0.62 * unit() - 0.31,
                    },
                });
            }
            d += 0.071 + unit() * 0.246;
        }
    }
    doc.bedrock = Some(BedrockSettings {
        rocks: Some(recipe),
        ..Default::default()
    });
    Ok(())
}

const STOCK: [Stock<'static>; 4] = [
    Stock {
        material: "konara",
        variants: &["konara-42", "konara-43", "konara-44"],
        trunk: 0.235,
    },
    Stock {
        material: "arakashi",
        variants: &["arakashi-42", "arakashi-43", "arakashi-44"],
        trunk: 0.19,
    },
    Stock {
        material: "sugi-ravine",
        variants: &["sugi-ravine-42", "sugi-ravine-43", "sugi-ravine-44"],
        trunk: 0.215,
    },
    Stock {
        material: "yamatsutsuji",
        variants: &["yamatsutsuji-42", "yamatsutsuji-43", "yamatsutsuji-44"],
        trunk: 0.,
    },
];

fn forest(
    doc: &mut TerrainDocument,
    surface: &TerrainSnapshot,
    valley: Option<&valley::Valley>,
) -> Result<()> {
    let scene = &mut doc.scene;
    let pine: sashiko_vegetation_cook::tree::pine::Design =
        serde_json::from_str(include_str!("../../satoyama-pine.json"))?;
    let asset = "akamatsu-ridge";
    scene.grove = Some(sashiko::terrain::TreeGrove {
        asset: asset.to_owned(),
        stem: sashiko_vegetation_cook::tree::pine::game::stem_profile(&pine)?,
    });
    scene.plants = vec![Plant {
        id: 1,
        asset: asset.to_owned(),
        trunk: pine.diameter_cm * 0.005,
        xz: [0., 0.],
        scale: 1.,
        yaw: -0.326,
    }];
    for (i, [x, z, k]) in [
        [-43.5, -47., 0.61],
        [-24., -56., 0.55],
        [-8.9, -51.4, 0.55],
        [12.1, -39.6, 0.944],
        [35.42, -32.8, 1.03],
        [57., -35.8, 0.924],
        [76., -49., 0.85],
        [86., -51., 0.77],
        [66., -184.3, 1.04],
        [74., -185.1, 1.24],
        [83., -185.4, 1.25],
        [94., -187., 0.95],
        [118., -215.5, 1.28],
        [131., -215.8, 1.44],
        [145., -216., 1.06],
        [-54., -6., 0.61],
        [62., 20., 0.92],
        [51., 44., 0.72],
        [-25., 33., 0.63],
    ]
    .into_iter()
    .enumerate()
    {
        let mut tree = scene.plants[0].clone();
        tree.id = (i + 2) as u64;
        tree.xz = [x, z];
        tree.yaw = (i as f32 * 2.4) % std::f32::consts::TAU;
        if (2..=5).contains(&i) {
            tree.yaw = [-1.31, 2.83, -0.54, 3.33][i - 2];
        }
        if (8..=14).contains(&i) {
            // Most crowns lean away from the prevailing wind, along the
            // crest, with room for isolated pines on each shoulder.
            tree.yaw = [3.09, 2.56, 0.19, 0.96, 2.91, 3.43, 6.14][i - 8];
        }
        tree.scale = k;
        scene.plants.push(tree);
    }
    let stock = STOCK;
    let hero = |p: [f32; 2]| p[0].hypot(p[1]);
    // The shallow, exposed granite soil limits the broadleaf overstorey
    // where the pines take root. Recover tree height on the lower flank.
    let stunted = |x: f32, z: f32| {
        let r = SUMMITS
            .iter()
            .map(|&[a, b]| ((x - a - 1.) / 26.5).hypot((z - b + 10.9) / 19.7))
            .fold(f32::INFINITY, f32::min);
        let t = ((r - 0.33) / 1.01).clamp(0., 1.);
        0.39 + 0.61 * t * t * (3. - 2. * t)
    };
    scene
        .woodland
        .insert("konara-42".to_owned(), "konara".to_owned());
    scene.plants.push(Plant {
        id: 101,
        asset: "konara-42".to_owned(),
        trunk: 0.235,
        xz: OAK,
        scale: 0.93,
        yaw: 0.24,
    });
    for (i, [x, z, k]) in [
        [5., -49., 0.86],
        [6.3, -49.7, 0.66],
        [4.17, -49.8, 0.73],
        [6.4, -51., 1.2],
        [3.4, -50.2, 0.78],
        [3.8, -51.3, 1.19],
        [6.3, -53.2, 1.05],
    ]
    .into_iter()
    .enumerate()
    {
        let row = if i == 6 { &stock[1] } else { &stock[3] };
        let asset = row.variants[i % 2].to_owned();
        scene
            .woodland
            .insert(asset.clone(), row.material.to_owned());
        scene.plants.push(Plant {
            id: 110 + i as u64,
            asset,
            trunk: row.trunk,
            xz: [x, z],
            scale: k,
            yaw: i as f32,
        });
    }
    if let Some(v) = valley {
        v.landmarks(scene, &stock);
    }
    let first = scene.plants.len();
    let edge = |[x, z]: [f32; 2]| {
        let f = 0.16 * (x - 6.);
        ((x - 9.) / 76.).hypot((z + 6.) / 55.) + 0.063 * f.sin() + 0.042 * (0.22 * z + f).sin()
    };
    // A shallow runnel breaks the edge into two banks. Leave a gap
    // above the shrubs where the first row of cedars meets the meadow.
    let runnel = |[x, z]: [f32; 2]| ((x - 27. - 0.12 * (z + 55.)) / 5.7).hypot((z + 57.) / 11.);
    ForestLayer {
        seed: 1842,
        bounds: [[-346., -367.], [364., 188.]],
        spacing: 5.9,
        clearance: 3.45,
    }
    .scatter(scene, surface, &stock, |p| {
        let [x, z] = p.xz;
        let range = hero(p.xz);
        if valley.is_some_and(|v| !v.inner(p.xz)) {
            return None;
        }
        let edge = edge(p.xz) + p.variation(1) * 0.09;
        if edge < 1.
            || runnel(p.xz) < 0.9
            || p.surface.slope_rad > 0.95
            || (range > 356. && (x < 152. || z > -170. || range > 493.))
        {
            return None;
        }
        let ledge = SUMMITS
            .iter()
            .map(|[a, b]| ((x - a) / 14.8).hypot((z - b + 0.5) / 19.6))
            .fold(f32::INFINITY, f32::min);
        if ledge < 0.94 {
            return None;
        }
        let solar = p.light(Vec3::new(-0.51, 0.73, 0.38));
        let moisture = p.moisture();
        let dark = p.patch(33, 30.) * 0.67
            + p.patch(998, 18.) * 0.33
            + 0.52 * (moisture - 0.59)
            + 0.45 * (0.73 - solar);
        let gully = ((x - 29. + 0.13 * (z + 67.)) / 12.).hypot((z + 104.) / 38.);
        let species = if gully < 0.57 + 0.36 * p.variation(3) + 0.19 * p.patch(455, 10.)
            || dark < -0.57 && edge > 1.28 && moisture > 0.52 && p.surface.elevation < 17.
        {
            2
        } else if dark > 0.135 || p.variation(2) < 0.04 {
            1
        } else {
            0
        };
        let rise = (1. - 0.18 * p.surface.slope_rad).max(0.74)
            * (1. + p.patch(602, 24.) * 0.30 - p.patch(6021, 61.) * 0.11);
        let size = if species == 2 {
            if edge < 1.38 {
                0.56
            } else {
                0.95 - 0.18 * (gully - 0.6).clamp(0., 1.)
            }
        } else {
            // Smaller trees where the runnel opens onto the meadow.
            let lower = ((x - 27.) / 17.).hypot((z + 63.) / 17.);
            let fringe = (1.0 - (edge - 1.).abs() * 3.1).max(0.);
            let hollow = ((x + 29.) / 64.).hypot((z + 130.) / 172.);
            let sheltered = 0.30 * (1.0 - hollow).clamp(0., 1.);
            (0.55 + 0.73 * ((ledge - 0.94) * 1.1).clamp(0., 0.80)).min(1.)
                * (1. - 0.41 * fringe - 0.54 * (1.0 - lower).clamp(0., 1.) - sheltered).max(0.32)
        };
        Some((
            species,
            (0.756 + 0.49 * p.variation(4)) * rise * size * stunted(x, z),
        ))
    })?;
    // Small crowns climb the broken rim and pockets of weathered rock.
    // Leave the centre of the faces open. Seed a second age class on
    // the steep eastern shoulder where large trees seldom establish.
    ForestLayer {
        seed: 1852,
        bounds: [[32., -255.], [225., -114.]],
        spacing: 3.15,
        clearance: 2.17,
    }
    .scatter(scene, surface, &stock, |p| {
        let [x, z] = p.xz;
        let shoulder = SUMMITS
            .iter()
            .map(|[a, b]| ((x - a) / 16.9).hypot((z - b - 4.7) / 15.3))
            .fold(f32::INFINITY, f32::min);
        if shoulder < 0.66 && !(-11.0..-4.2).contains(&(z - SUMMITS[usize::from(x > 107.)][1])) {
            return None;
        }
        if shoulder < 1.24 {
            return Some((
                if p.variation(1) < 0.56 { 1 } else { 0 },
                (0.368 + 0.37 * p.variation(3)) * (0.45 + 0.55 * stunted(x, z)),
            ));
        }
        if p.surface.slope_rad < 0.46 && shoulder > 1.68 {
            return None;
        }
        Some((
            if p.variation(5) > 0.59 { 1 } else { 0 },
            (0.49 + 0.52 * p.variation(3)) * stunted(x, z),
        ))
    })?;
    // Bind the saddle with understorey and juvenile oaks. Their short
    // shadows disclose the crease between the two exposed granite faces.
    ForestLayer {
        seed: 1933,
        bounds: [[82., -210.], [130., -165.]],
        spacing: 2.32,
        clearance: 1.16,
    }
    .scatter(scene, surface, &stock, |p| {
        let [x, z] = p.xz;
        let u = x + 0.55 * (z + 187.);
        if !(94.0..114.0).contains(&u) || p.surface.slope_rad > 1.14 {
            return None;
        }
        let size = 0.28 + 0.42 * p.variation(2);
        Some(if p.variation(6) < 0.26 {
            (3, size * 2.31)
        } else {
            (0, size)
        })
    })?;
    // A patchy heath sits on the back edge of each summit. Keep its
    // roots off the front of the cliff and leave room for the pines.
    for (i, [x, z]) in SUMMITS.into_iter().enumerate() {
        ForestLayer {
            seed: 1892 + i as u64,
            bounds: [[x - 18., z - 12.], [x + 17., z + 5.]],
            spacing: 1.77,
            clearance: 1.11,
        }
        .scatter(scene, surface, &stock, |p| {
            let dx = p.xz[0] - x;
            let dz = p.xz[1] - z;
            let shelf = dz + 0.026 * dx * dx;
            if !(-7.5..1.52).contains(&shelf)
                || p.surface.slope_rad > 1.1
                || p.patch(77, 3.3) < -0.66
            {
                return None;
            }
            if shelf < -3.5 && p.variation(4) < 0.18 {
                Some((1, 0.26 + 0.23 * p.variation(1)))
            } else {
                Some((3, 0.88 + 1.09 * p.variation(2)))
            }
        })?;
    }
    ForestLayer {
        seed: 1853,
        bounds: [[2., -139.], [57., -65.]],
        spacing: 3.75,
        clearance: 2.65,
    }
    .scatter(scene, surface, &stock, |p| {
        let [x, z] = p.xz;
        let gully = ((x - 29. + 0.13 * (z + 67.)) / 16.).hypot((z + 104.) / 39.);
        let cedar = gully + 0.25 * p.variation(5) < 0.72 + 0.22 * p.patch(557, 9.2);
        let clearing = (1. - ((z + 104.) / 43.).abs()).clamp(0., 1.);
        let height = if cedar {
            0.48 + 0.45 * p.variation(7) + 0.276 * clearing
        } else {
            0.58 + 0.55 * p.variation(7)
        };
        (gully < 1.19).then_some((if cedar { 2 } else { 1 }, height))
    })?;
    ForestLayer {
        seed: 1843,
        bounds: [[-104., -95.], [115., 81.]],
        spacing: 3.25,
        clearance: 1.95,
    }
    .scatter(scene, surface, &stock, |p| {
        let edge = edge(p.xz) + p.variation(1) * 0.1;
        if (p.xz[0] - OAK[0]).hypot(p.xz[1] - OAK[1]) < 3.1
            || runnel(p.xz) < 1.
            || !(0.91..1.31).contains(&edge)
        {
            return None;
        }
        let s = if p.variation(2) > 0.75 { 1 } else { 0 };
        Some((s, 0.23 + 0.34 * p.variation(5)))
    })?;
    ForestLayer {
        seed: 1844,
        bounds: [[-94., -80.], [109., 57.]],
        spacing: 2.35,
        clearance: 1.25,
    }
    .scatter(scene, surface, &stock, |p| {
        let edge = edge(p.xz) + p.patch(521, 16.) * 0.095;
        if (p.xz[0] - OAK[0]).hypot(p.xz[1] - OAK[1]) < 3.1
            || runnel(p.xz) < 0.32
            || !(0.785..1.13).contains(&edge)
            || p.variation(1) < 0.17
        {
            return None;
        }
        Some((3, 0.72 + p.variation(2) * 0.88))
    })?;
    ForestLayer {
        seed: 1861,
        bounds: [[13., -91.], [46., -45.]],
        spacing: 1.85,
        clearance: 1.04,
    }
    .scatter(scene, surface, &stock, |p| {
        let band = runnel(p.xz);
        if band > 2.15 || (band < 0.51 && p.variation(8) < 0.58) {
            return None;
        }
        Some((
            if band > 1.1 && p.variation(2) > 0.71 {
                1
            } else {
                3
            },
            0.54 + 0.66 * p.variation(1),
        ))
    })?;
    // The overstorey leaves wide, connected gaps on steep ground.
    // Younger oaks on the valley sides break up bare patches. Keep
    // the cliff faces, the crest of the ridge and the open meadow.
    ForestLayer {
        seed: 1979,
        bounds: [[-182., -123.], [179., 132.]],
        spacing: 2.68,
        clearance: 1.37,
    }
    .scatter(scene, surface, &stock, |p| {
        let slope = p.surface.slope_rad;
        if slope < 0.56 + 0.071 * p.patch(562, 8.) || slope > 0.95 || edge(p.xz) < 1.12 {
            return None;
        }
        let draw = p.variation(7);
        if p.patch(664, 11.) + draw < 0.05 {
            return None;
        }
        if draw < 0.23 {
            return Some((3, 0.96 + 0.69 * p.variation(2)));
        }
        let kind = if p.patch(709, 31.) + 0.43 * p.moisture() < -0.16 {
            0
        } else {
            1
        };
        Some((kind, 0.37 + 0.37 * p.variation(2)))
    })?;
    if let Some(v) = valley {
        v.woodland(scene, surface, &stock)?;
    }
    let families = stock.each_ref().map(|s| {
        let d = sashiko_vegetation_cook::tree::woodland::Design::preset(s.material)
            .expect("known stock");
        CrownSet {
            stock: s,
            height_m: d.height_m,
            spread_m: d.crown_m,
        }
    });
    let mut counts = fit_crowns(scene, surface, first, &families)?;
    if valley.is_some() {
        valley::Valley::prune_cedars(scene, first, &families[2], &mut counts);
    }
    eprintln!(
        "growth forms: {} open, {} edge, {} interior",
        counts[0], counts[1], counts[2]
    );
    Ok(())
}

pub fn document() -> Result<TerrainDocument> {
    generate(false)
}

fn generate(wide: bool) -> Result<TerrainDocument> {
    let mut doc = super::ravine();
    super::pine::plant(&mut doc, true);
    hills(&mut doc, wide)?;
    let valley = wide.then(|| valley::Valley::shape(&mut doc)).transpose()?;
    // Solve the layers, drainage and erosion before placing anything.
    // Even a centimetre of difference can bury a stone in the trail.
    doc.bedrock = Some(BedrockSettings::default());
    let land = TerrainCook::new(doc.clone())?;
    granite(&mut doc, &land)?;
    forest(&mut doc, land.surface(), valley.as_ref())?;
    doc.scene.start = Some(EYE);
    doc.scene.daylight = Some(sashiko::terrain::Daylight {
        latitude_deg: 34.8,
        north_deg: 198.,
        day: 144,
        minute: 515,
        cloud_cover: 0.39,
        cloud_base_m: 1460.,
        cloud_depth_m: 403.,
        cloud_optical_depth: 1.62,
        wind_mps: 6.85,
        haze_per_km: if wide { 0.41 } else { 0.59 },
        haze_height_m: 223.,
        compensation_ev: if wide { 0.15 } else { 0.518 },
    });
    doc.scene.cameras = vec![sashiko::terrain::CameraSite {
        eye: [EYE[0], 1.74, EYE[1]],
        target: [EYE[0], 2.28, EYE[1] - 20.],
    }];
    doc.scene.probes = Some(ProbeSite {
        min: [-8., -2., -15.],
        max: [28., 13., 24.],
        counts: [12, 5, 12],
        updates: 80,
    });
    let m = doc.scene.meadow.as_mut().ok_or("missing meadow")?;
    m.stands[2] = "chigaya-may".to_owned();
    m.patch_size_m = Some(9.);
    m.strokes.clear();
    for (path, radius, paint) in [
        (
            vec![[-24., 1.], [46., 8.]],
            43.,
            GrassPaint::Cogon(Some(92)),
        ),
        (
            vec![[-23., 1.], [46., 8.]],
            29.,
            GrassPaint::Density(Some(100)),
        ),
        (
            vec![[-14., -1.], [1., -1.], [5., 1.], [13., -1.]],
            12.4,
            GrassPaint::Stature(Some(35)),
        ),
        (
            vec![[-17., 0.], [4., -1.9], [13., -1.]],
            6.2,
            GrassPaint::Cogon(Some(75)),
        ),
        (
            vec![[5., -6.], [12., -4.], [23., -6.], [30., -8.]],
            3.8,
            GrassPaint::Stature(Some(37)),
        ),
        (
            vec![[5., 11.1], [9.1, 9.5], [14., 8.9], [19., 5.8]],
            1.78,
            GrassPaint::Stature(Some(33)),
        ),
        // Windbreaks divide the higher grass into broad, curving bands.
        (
            vec![[3., 5.2], [7., 6.4], [11., 6.9], [15.1, 6.], [20., 2.4]],
            2.45,
            GrassPaint::Stature(Some(42)),
        ),
        (
            vec![[8., 12.5], [11., 12.3], [14., 11.6], [17., 8.4]],
            1.42,
            GrassPaint::Stature(Some(38)),
        ),
        (
            vec![[14., 11.6], [16., 10.7], [17.2, 9.]],
            0.75,
            GrassPaint::Cogon(Some(77)),
        ),
        (
            vec![[8., 14.7], [11., 14.05], [13.9, 13.57], [16., 12.32]],
            1.01,
            GrassPaint::Stature(Some(42)),
        ),
        (
            vec![
                [8., 16.22],
                [11.37, 16.26],
                [12.1, 15.98],
                [13.44, 15.12],
                [14.4, 14.12],
            ],
            0.76,
            GrassPaint::Stature(Some(24)),
        ),
        (
            vec![[10., 17.9], [13.2, 17.3], [16., 16.1]],
            1.03,
            GrassPaint::Stature(Some(73)),
        ),
        (
            vec![[10., 17.91], [12.1, 17.7], [16., 16.9]],
            0.73,
            GrassPaint::Cogon(Some(78)),
        ),
        (
            vec![[10.7, 15.34], [12.04, 14.98], [13.8, 14.18]],
            1.18,
            GrassPaint::Stature(Some(100)),
        ),
        (
            vec![[11.55, 16.06], [12.15, 15.92], [12.44, 15.6]],
            0.25,
            GrassPaint::Cogon(Some(63)),
        ),
        (
            vec![[12.5, 16.99], [13.11, 15.95], [14., 15.21]],
            0.62,
            GrassPaint::Stature(Some(54)),
        ),
        (
            vec![[7., 16.4], [10.1, 16.43], [11.7, 15.62]],
            1.06,
            GrassPaint::Stature(Some(100)),
        ),
        (
            vec![[-17., -16.], [5., -11.], [19., -14.], [38., -24.]],
            8.8,
            GrassPaint::Stature(Some(48)),
        ),
        (vec![[0., 0.]], 2.1, GrassPaint::Stature(Some(20))),
        (vec![[0., 0.]], 0.44, GrassPaint::Exclude(true)),
        (vec![OAK], 5., GrassPaint::Stature(Some(34))),
        (
            vec![[4., -50.], [20., -53.], [32., -56.]],
            12.,
            GrassPaint::Stature(Some(25)),
        ),
        // Blend windblown grass into the cropped margin of the footpath.
        (TRAIL.to_vec(), 1.105, GrassPaint::Stature(Some(66))),
        (TRAIL.to_vec(), 0.61, GrassPaint::Stature(Some(34))),
        (TRAIL.to_vec(), 0.748, GrassPaint::Cogon(Some(77))),
        (TRAIL.to_vec(), 0.43, GrassPaint::Cogon(Some(62))),
        (TRAIL.to_vec(), 0.322, GrassPaint::Cogon(Some(33))),
        (TRAIL.to_vec(), 0.162, GrassPaint::Exclude(true)),
    ] {
        m.strokes.push(GrassStroke {
            path,
            radius,
            paint,
        });
    }
    if let Some(v) = valley {
        v.finish(&mut doc, &land)?;
    }
    doc.validate()?;
    Ok(doc)
}
