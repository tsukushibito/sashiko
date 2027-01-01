//! The old logging road continues along the left bank. A narrower path
//! crosses to the foot of the granite, turns up the side valley, then
//! approaches the saddle from behind the higher of the two tors.
use super::*;
use sashiko_world_cook::terrain::RoadGrading;

pub const LAYER: u64 = 9;
pub(super) const TREAD_RADIUS: f32 = 0.89;
pub const CROSSING: [f32; 3] = [179., 4.96, -59.];
pub const LOOKOUT: [f32; 2] = [106., -189.];
const APPROACH: &[[f32; 3]] = &[
    FOREST_ROAD[4],
    [174., -29., 6.55],
    [176., -35., 5.86],
    [179., -41., 5.25],
    [179., -46., 5.04],
    [179., -51., 5.02],
];
const ASCENT: &[[f32; 3]] = &[
    [179., -67., 5.02],
    [179., -73., 5.1],
    [182., -80., 6.19],
    [189., -87., 7.71],
    [197., -92., 8.83],
    [202., -99., 10.96],
    [210., -106., 12.78],
    [215., -114., 14.9],
    [214., -120., 16.45],
    [209., -126., 17.17],
    [199., -132., 18.46],
    [192., -140., 18.61],
    // A shallow descent across the head of the hanging basin.
    [183., -145., 17.4],
    [176., -151., 16.26],
    [164., -154., 14.38],
    [156., -160., 12.93],
    [150., -166., 11.53],
    [146., -173., 11.24],
    [147., -177., 11.91],
    // Switchbacks on the debris apron. Broad turns with a little level
    // ground where the climbing direction reverses.
    [153., -179., 13.02],
    [163., -181., 15.52],
    [172., -184., 18.53],
    [176., -187., 19.74],
    [175., -190., 20.61],
    [168., -192., 22.3],
    [157., -193., 25.17],
    [152., -194., 26.36],
    [151., -197., 27.04],
    [155., -199., 28.19],
    [164., -202., 30.38],
    [174., -207., 32.77],
    [180., -212., 34.48],
    [180., -216., 35.48],
    [175., -220., 37.26],
    [167., -224., 39.85],
    [163., -230., 41.89],
    [159., -239., 44.62],
    // Pass the back of the eastern wall. The two pines frame the last
    // bend before the first view down the valley.
    [152., -245., 45.63],
    [143., -248., 46.65],
    [132., -246., 45.75],
    [115., -242., 46.11],
    [105., -235., 46.64],
    [99., -227., 47.86],
    [98., -220., 49.94],
    [100., -214., 51.68],
    [105., -208., 53.76],
    [109., -202., 55.32],
    [109., -197., 54.37],
    [106., -192., 52.62],
    [LOOKOUT[0], LOOKOUT[1], 51.82],
];

// The two earthworks stop at the banks to leave the river open. Join
// their actual treads across the span for the grass mask and the walk.
pub fn route(doc: &TerrainDocument) -> Vec<[f32; 2]> {
    doc.layers
        .iter()
        .filter(|l| l.enabled && l.id == LAYER)
        .flat_map(|l| &l.strokes)
        .filter(|s| matches!(s.effect, TerrainEffect::Footpath { .. }))
        .flat_map(|s| s.area.polyline())
        .collect()
}

pub(super) fn slopes(doc: &mut TerrainDocument) {
    let mut trail = TerrainLayer::new(11, "岩棚の草地");
    // A thin, patchy sward on the slumped aprons. The cut below removes
    // live cover from the footpath and the steepest exposed faces.
    for (strip, radius, style) in [
        ([[143., -182.], [155., -187.], [178., -183.]], 9., 2),
        ([[157., -194.], [164., -198.], [182., -208.]], 7.2, 1),
        ([[117., -247.], [105., -235.], [103., -220.]], 10., 3),
        ([[190., -101.], [194., -128.], [212., -135.]], 14., 0),
        ([[212., -112.], [217., -96.], [220., -84.]], 9., 1),
        ([[327., -147.], [332., -162.], [343., -178.]], 12., 3),
    ] {
        stroke(
            &mut trail,
            path(&strip, radius, 0.34),
            TerrainEffect::GroundCover {
                style: Some(doc.palette[style].id.clone()),
                strength: 0.89,
            },
        );
    }
    doc.layers.push(trail);
}

pub(super) fn grade(doc: &mut TerrainDocument) -> GrassStroke {
    let mut trail = TerrainLayer::new(LAYER, "沢沿いの登山道と岩峰の鞍部");
    // Level the landings a little above the boards to keep the ends buried.
    for [x, z, y] in [APPROACH[APPROACH.len() - 1], ASCENT[0]] {
        stroke(
            &mut trail,
            path(&[[x, z]], 5.4, 0.52),
            TerrainEffect::Flatten { elevation: y },
        );
    }
    stroke(
        &mut trail,
        path(&[[106., -190.]], 6.6, 0.45),
        TerrainEffect::Flatten { elevation: 51.82 },
    );
    for knots in [APPROACH, ASCENT] {
        let area = line(knots, 1.42, 0.74);
        stroke(
            &mut trail,
            area.clone(),
            TerrainEffect::Road {
                elevations: knots.iter().map(|k| k[2]).collect(),
                grading: Some(RoadGrading {
                    cut_tangent: 1.12,
                    fill_tangent: 0.78,
                    reach_m: 7.,
                    end_scale: 1.12,
                    wheel_ruts: false,
                    ..Default::default()
                }),
            },
        );
        // One continuous foot-worn strip edged by granitic sand.
        stroke(
            &mut trail,
            area.clone(),
            TerrainEffect::Paint {
                material: [12, 145, 0, 98],
            },
        );
        stroke(
            &mut trail,
            BrushPath {
                radius: TREAD_RADIUS,
                ..area
            },
            TerrainEffect::Footpath { depth_m: 0.035 },
        );
    }
    doc.layers.push(trail);
    GrassStroke {
        path: route(doc),
        radius: 0.58,
        paint: GrassPaint::Exclude(true),
    }
}

// Reconnect the path after the wider forest bench has been cut. People
// round the inside of the turn instead of walking to the survey knot.
pub(super) fn turn_into_trail(layer: &mut TerrainLayer) {
    let bend = path(
        &[[171.2, -20.5], [173.2, -22.5], [174.3, -24.9], [174., -29.]],
        1.03,
        0.54,
    );
    stroke(
        layer,
        bend.clone(),
        TerrainEffect::Paint {
            material: [6, 211, 0, 38],
        },
    );
    stroke(layer, bend, TerrainEffect::Footpath { depth_m: 0.039 });
}

// Open swaths of talus below the eastern tor and on the sunny bank.
// Leave islands of taller trees between them to frame the climb.
pub(super) fn exposed([x, z]: [f32; 2]) -> bool {
    let rim = 1. + 0.1 * (x * 0.39 + z * 0.06).cos() + 0.08 * (z * 0.55).sin();
    [
        (161., -190., 25., 20.),
        (146., -176., 11., 12.),
        (171., -208., 13., 8.),
        (212., -121., 16., 20.),
        (219., -86., 15., 11.),
        (337., -171., 15., 23.),
        (238., -210., 15., 18.),
        (73., -153., 18., 16.),
        (112., -235., 11., 14.),
    ]
    .into_iter()
    .any(|(a, b, w, d)| ((x - a) / w).hypot((z - b) / d) < rim)
}

pub(super) fn verges(doc: &mut TerrainDocument) {
    let mut shoulders = TerrainLayer::new(10, "林道の側溝と崩積斜面");
    // The uphill ditch empties at the ends of the cuts. Keep a lip of
    // gravel between it and the tread. Break at the switch in grade.
    for run in [
        &[
            [123., -3.],
            [131., -7.8],
            [139., -10.1],
            [148., -9.55],
            [156., -8.6],
            [162., -8.95],
            [170., -14.8],
        ][..],
        &[
            [181., -21.3],
            [192., -22.],
            [201., -24.4],
            [212., -30.1],
            [225., -38.8],
        ],
        &[
            [239., -41.],
            [252., -42.7],
            [263., -47.6],
            [277., -56.2],
            [287., -61.7],
        ],
    ] {
        stroke(
            &mut shoulders,
            path(run, 1.44, 0.09),
            TerrainEffect::Lower { metres: 0.29 },
        );
        stroke(
            &mut shoulders,
            path(run, 1.67, 0.18),
            TerrainEffect::Paint {
                material: [21, 62, 0, 172],
            },
        );
        stroke(
            &mut shoulders,
            path(run, 2.38, 0.31),
            TerrainEffect::GroundCover {
                style: Some(doc.palette[4].id.clone()),
                strength: 0.55,
            },
        );
    }
    doc.layers.push(shoulders);
}

pub(super) fn tufts(m: &mut sashiko::terrain::Meadow) {
    // Grass returning between slips and alongside the gravel ditch. Use
    // short runs so the taller seed heads don't read as a continuous hedge.
    for (a, b, radius, stature) in [
        ([135., -14.6], [147., -14.5], 1.45, 62),
        ([146., -10.4], [153., -9.6], 1.14, 47),
        ([139., -8.3], [150., -7.4], 1.22, 88),
        ([158., -14.4], [165., -16.8], 1.23, 64),
        ([173., -20.], [179., -20.9], 1.9, 71),
        ([185., -22.4], [193., -23.2], 1.34, 65),
        ([199., -24.1], [205., -26.5], 1.28, 56),
        ([212., -37.2], [218., -41.1], 1.82, 78),
        ([254., -42.], [265., -47.6], 1.64, 63),
        ([276., -63.7], [285., -70.], 1.78, 49),
        ([290., -63.8], [299., -68.], 2.32, 59),
        ([170., -32.], [174., -39.], 2.85, 67),
        ([177., -33.], [181., -42.], 2.21, 82),
        ([173., -47.], [176., -52.], 2.43, 56),
        ([181., -50.], [184., -53.], 1.97, 71),
        ([168., -66.], [174., -69.], 3.37, 74),
        ([181., -66.], [192., -67.], 2.96, 61),
        ([192., -85.], [201., -91.], 1.09, 43),
        ([201., -104.], [208., -110.], 1.24, 65),
        ([211., -103.], [217., -113.], 1.53, 48),
        ([210., -117.], [218., -127.], 2.7, 80),
        ([221., -128.], [226., -121.], 2.2, 52),
        ([151., -182.], [165., -188.], 2.3, 61),
        ([164., -191.], [173., -187.], 2.1, 41),
        ([153., -197.], [164., -197.], 1.56, 49),
        ([162., -198.], [167., -199.], 1.14, 71),
        ([166., -197.], [171., -195.], 1.78, 63),
        ([169., -200.], [177., -205.], 1.31, 52),
        ([149., -190.], [152., -188.], 1.96, 64),
        ([152., -184.], [155., -183.], 1.03, 49),
        ([159., -189.], [162., -190.], 1.1, 72),
        ([107., -231.], [113., -235.], 2.05, 58),
        ([110., -226.], [113., -223.], 2.84, 73),
        ([117., -239.], [126., -240.], 1.85, 49),
        ([97., -228.], [100., -214.], 3.8, 68),
        ([104., -197.], [103., -189.], 1.9, 54),
        ([109., -191.], [112., -188.], 1.73, 68),
        ([331., -157.], [333., -170.], 2.25, 69),
        ([340., -170.], [341., -160.], 1.75, 77),
        ([37., -156.], [42., -151.], 2.26, 77),
        ([39., -144.], [42., -145.], 1.2, 51),
        ([42., -157.], [44., -163.], 1.57, 59),
        ([49., -155.], [52., -158.], 1.46, 41),
        ([51., -146.], [55., -148.], 2.3, 68),
        ([52., -152.], [54., -153.], 1.7, 61),
    ] {
        for paint in [
            GrassPaint::Density(Some(91)),
            GrassPaint::Cogon(Some(76)),
            GrassPaint::Stature(Some(stature)),
        ] {
            m.strokes.push(GrassStroke {
                path: vec![a, b],
                radius,
                paint,
            });
        }
    }
    let [x, _, z] = CROSSING;
    m.strokes.push(GrassStroke {
        path: vec![[x, z - 10.2], [x, z + 10.2]],
        radius: 1.13,
        paint: GrassPaint::Exclude(true),
    });
}
