//! Satoyama-05. All stations share the meadow's metre coordinates and the
//! same watershed. +Z leads from the granite shoulder to the rice fields.
use super::*;
use sashiko::terrain::{GroundTrack, TerrainLayout};
use sashiko_world_cook::terrain::TerrainLayer;

pub mod climb;
mod drainage;
mod outcrops;
mod relief;
mod slips;
mod stream;
pub use stream::{STREAM_STEPS, stream_run};
mod structures;
mod surround;
#[cfg(test)]
mod tests;
mod woods;

struct Seed(u32);

impl Seed {
    fn draw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
    fn offset(&mut self, spread: f32) -> f32 {
        (self.draw() - 0.5) * 2. * spread
    }
}

// Keep the graded sill within one step of the tread. Even a 5 cm
// vertical lip catches the walking capsule on the way up.
pub const DECK: f32 = 0.142;
pub const GULLY_LAYER: u64 = 7;

pub fn document() -> Result<TerrainDocument> {
    super::generate(true)
}

/// Stations after the existing meadow camera, in travel order.
pub const VIEWS: usize = 12;

pub fn views(scene: &TerrainLayout) -> Option<&[sashiko::terrain::CameraSite]> {
    scene.surround.as_ref()?;
    scene.cameras.get(1..=VIEWS)
}

fn stations(land: &TerrainSnapshot) -> Result<[sashiko::terrain::CameraSite; VIEWS]> {
    use sashiko::terrain::CameraSite;
    let (pool, downstream) = stream_run(168);
    let site = |x, z, h| -> Result<[f32; 3]> {
        Ok([
            x,
            land.height([x, z])
                .ok_or("valley station outside the terrain")?
                + h,
            z,
        ])
    };
    Ok([
        CameraSite {
            eye: [280., 161., -257.],
            target: [55., 23., -26.],
        },
        CameraSite {
            eye: [110., 95., -181.],
            target: [12., 1., 68.],
        },
        CameraSite {
            // Match the two survey plates even after regrading the bed.
            eye: [88., 1.7945745, -36.],
            target: [112., 1.55, -42.],
        },
        CameraSite {
            eye: [61., 1.3044609, -15.],
            target: [66., 0.72, 2.],
        },
        CameraSite {
            eye: site(139., -13., 1.72)?,
            target: site(163., -11., 2.)?,
        },
        CameraSite {
            eye: [-32., 34., 118.],
            target: [-117., 1., 241.],
        },
        CameraSite {
            eye: site(-107., 196., 1.75)?,
            target: [-137., 5.1, 236.],
        },
        CameraSite {
            eye: [-175., 120., 343.],
            target: [16., 11., 19.],
        },
        CameraSite {
            eye: pool.to_array(),
            target: downstream.to_array(),
        },
        CameraSite {
            eye: [95.65, 0.88, -31.23],
            target: [98.18, 0.06, -32.55],
        },
        CameraSite {
            eye: [71.2, 0.22, -18.32],
            target: [77.35, -0.51, -24.1],
        },
        CameraSite {
            eye: [65.65, DECK + 1.58, 0.58],
            target: [65., -0.32, -10.7],
        },
    ])
}

// x, z, water level. The straight reach through the meadows carries
// the span. Keep the fall small there and steeper at the headwaters.
pub const CHANNEL: &[[f32; 3]] = &[
    [401., -148., 27.6],
    [379., -152., 23.6],
    [348., -134., 19.8],
    [316., -137., 16.9],
    [295., -111., 14.5],
    [258., -100., 11.2],
    [239., -79., 8.4],
    [216., -76., 6.5],
    [192., -56., 4.1],
    [171., -61., 3.2],
    [148., -45., 2.1],
    [132., -39., 1.46],
    [112., -42., 0.66],
    [98., -32., 0.01],
    [83., -29., -0.46],
    [68., -16., -0.89],
    [66., -8., -1.02],
    [66., 0., -1.15],
    [66., 9., -1.24],
    [61., 23., -1.4],
    [41., 42., -1.64],
    [37., 60., -1.87],
    [43., 84., -2.09],
    [30., 104., -2.41],
    [4., 120., -2.71],
    [-3., 138., -2.92],
    [5., 161., -3.37],
    [-9., 184., -3.67],
    [-42., 199., -3.95],
    [-54., 221., -4.19],
    [-52., 251., -4.54],
    [-68., 281., -4.89],
    [-65., 326., -5.36],
    [-94., 367., -5.92],
    [-132., 397., -6.25],
    [-189., 409., -6.81],
    [-236., 402., -7.2],
    [-264., 380., -7.76],
    [-298., 391., -8.39],
    [-353., 386., -8.88],
    [-387., 348., -9.4],
    [-418., 339., -9.8],
    [-450., 353., -10.3],
    [-487., 337., -10.9],
    [-512., 312., -11.35],
];

// Each road owns the grade at its knots. The two banks stop short of
// one another so that even the coarse water lattice sees the open bed.
pub const WEST: &[[f32; 3]] = &[
    [34.3, -2.5, 0.59],
    [41., -1.3, 0.42],
    [50., 0., 0.21],
    [58., 0., 0.18],
];
const EAST: &[[f32; 3]] = &[
    [74., 0., 0.18],
    [83., 0., 0.18],
    [93., 2., 0.66],
    [110., 12., 1.80],
    [115., 25., 2.85],
    [108., 43., 3.51],
    [96., 66., 4.1],
    [81., 83., 3.5],
    [64., 112., 1.6],
    [44., 122., 1.63],
    [33., 146., 0.9],
    [40., 171., 1.7],
];
const FOREST_ROAD: &[[f32; 3]] = &[
    [110., 12., 1.80],
    [119., -4., 2.3],
    [139., -13., 3.9],
    [162., -12., 5.8],
    [175., -23., 6.8],
    [199., -27., 7.7],
    [227., -43., 9.1],
    [253., -46., 11.3],
    [283., -65., 14.86],
    [315., -79., 20.1],
    [348., -77., 21.6],
];
const HAMLET_ROAD: &[[f32; 3]] = &[
    [11., 34., 0.08],
    [4., 45., 0.14],
    [-18., 61., 0.49],
    [-34., 83., 0.72],
    [-41., 108., 0.88],
    [-59., 133., 1.18],
    [-76., 148., 1.35],
    [-94., 170., 1.03],
    [-104., 190., 1.68],
    [-115., 210., 1.87],
    [-127., 220., 2.32],
    [-137., 241., 3.22],
    [-136., 259., 3.83],
    [-149., 286., 4.7],
    [-159., 311., 5.36],
    [-182., 329., 5.88],
];
const FOREST_LANE: usize = 2;
const TRACKS: &[(&[[f32; 3]], f32)] = &[
    (WEST, 2.0),
    (EAST, 2.0),
    (FOREST_ROAD, 2.15),
    (HAMLET_ROAD, 1.67),
];
/// Homestead centres, pad elevation and yaw in radians. A common footprint
/// controls both the cut into the slope and woodland clearance.
pub const FARMS: &[[f32; 4]] = &[
    [-115., 181., 2.1, -0.32],
    [-130., 201., 3.1, -0.54],
    [-114., 231., 1.8, -0.24],
    [-153., 231., 4.5, -0.44],
    [-157., 257., 5.3, -0.17],
    [-125., 273., 2.9, 0.22],
    [-168., 289., 5.8, -0.56],
    [-154., 322., 4.2, -0.48],
];

fn line(knots: &[[f32; 3]], radius: f32, core: f32) -> BrushPath {
    path(
        &knots.iter().map(|&[x, z, _]| [x, z]).collect::<Vec<_>>(),
        radius,
        core,
    )
}

fn stroke(layer: &mut TerrainLayer, area: BrushPath, effect: TerrainEffect) {
    layer.strokes.push(TerrainStroke {
        id: layer.strokes.len() as u64 + 1,
        area,
        effect,
    });
}

pub(super) struct Valley {
    lanes: Vec<GrassStroke>,
    trail: GrassStroke,
    stream: GrassStroke,
    forks: Vec<GrassStroke>,
}

impl Valley {
    pub(super) fn shape(doc: &mut TerrainDocument) -> Result<Self> {
        relief::basin(doc)?;
        climb::slopes(doc);
        let forks = drainage::carve(doc)?;
        doc.layers[2].name = "草原の踏み跡".into();
        let trail = climb::grade(doc);
        // Follow the actual cut, including the spacing of the resolved
        // spline. The worn margins extend beyond the shallow central tread.
        let meadow = doc.layers[2]
            .strokes
            .iter()
            .find(|s| matches!(s.effect, TerrainEffect::Footpath { .. }))
            .ok_or("missing meadow footpath")?;
        for (id, path, radius) in [
            ("saddle", trail.path.clone(), climb::TREAD_RADIUS),
            ("meadow", meadow.area.polyline().collect(), 0.46),
        ] {
            doc.scene.tracks.insert(
                id.into(),
                GroundTrack {
                    path,
                    radius,
                    cart: false,
                },
            );
        }
        let mut lanes = Vec::new();
        let mut roads = TerrainLayer::new(4, "両岸の道と橋詰");
        for (id, &(knots, width)) in ["west", "east", "forest", "hamlet"].into_iter().zip(TRACKS) {
            let road = line(knots, width, 0.44);
            let path: Vec<_> = road.polyline().collect();
            // Keep the cut wide enough to support the slope. Feet and
            // hooves press a narrower strip, especially beyond the fork.
            let shoulder = width * if id == "forest" { 0.64 } else { 0.76 };
            doc.scene.tracks.insert(
                id.into(),
                GroundTrack {
                    path: path.clone(),
                    radius: shoulder,
                    cart: false,
                },
            );
            lanes.push(GrassStroke {
                path,
                radius: shoulder * 0.76,
                paint: GrassPaint::Exclude(true),
            });
            stroke(
                &mut roads,
                road.clone(),
                TerrainEffect::Road {
                    elevations: knots.iter().map(|p| p[2]).collect(),
                    grading: Some(sashiko_world_cook::terrain::RoadGrading {
                        cut_tangent: 0.46,
                        fill_tangent: 0.38,
                        reach_m: 21.,
                        wheel_ruts: false,
                        ..Default::default()
                    }),
                },
            );
            stroke(
                &mut roads,
                BrushPath {
                    radius: shoulder * 0.72,
                    ..road
                },
                TerrainEffect::Footpath { depth_m: 0.029 },
            );
        }
        climb::turn_into_trail(&mut roads);
        // Carry the tread almost flush across the full walking width.
        // Stop the dirt at the first board. Do this before
        // cutting the river so the landings cannot dam the channel.
        for (a, b, height) in [
            ([56.85, -1.9], [56.85, 1.9], DECK),
            ([75.15, -1.9], [75.15, 1.9], DECK),
            ([178., -49.2], [180., -49.2], climb::CROSSING[1]),
            ([178., -68.8], [180., -68.8], climb::CROSSING[1]),
        ] {
            stroke(
                &mut roads,
                path(&[a, b], 2.85, 0.78),
                TerrainEffect::Flatten {
                    elevation: height - 0.012,
                },
            );
        }
        doc.layers.push(roads);
        climb::verges(doc);
        slips::carve(doc);
        let (river, profile) = stream::river();
        // Resolve the exact same underwater triangles for placement and shipping.
        doc.scene.stream = Some(stream::WINDOW);
        let stream = GrassStroke {
            // Keep the original floodplain outline for woodland and geology.
            path: line(CHANNEL, 8.4, 0.225).polyline().collect(),
            radius: 5.35,
            paint: GrassPaint::Exclude(true),
        };
        let mut channel = TerrainLayer::new(5, "渓流から集落へ");
        stroke(&mut channel, river, profile);
        doc.layers.push(channel);
        Ok(Self {
            lanes,
            stream,
            forks,
            trail,
        })
    }

    pub(super) fn finish(&self, doc: &mut TerrainDocument, land: &TerrainCook) -> Result<()> {
        // At the steeper bends the free surface can extend beyond the
        // nominal channel width. Resolve actual contacts on the final bed.
        let bed = &land.prepared()?.detail;
        let river = bed.river();
        doc.scene.plants.retain(|p| {
            bed.hit(p.xz)
                .is_none_or(|hit| river.visible_height(hit, 0.).is_none())
        });
        doc.scene.surround = Some(surround::hills(land.surface())?);
        let m = doc.scene.meadow.as_mut().ok_or("missing valley grass")?;
        climb::tufts(m);
        slips::tufts(m);
        // Keep stroke bounds close to the site. A single box around the
        // whole river tests hundreds of segments at every grass sample.
        for line in self
            .lanes
            .iter()
            .chain([&self.stream, &self.trail])
            .chain(&self.forks)
        {
            for i in (0..line.path.len() - 1).step_by(8) {
                m.strokes.push(GrassStroke {
                    path: line.path[i..(i + 9).min(line.path.len())].to_vec(),
                    radius: line.radius,
                    paint: line.paint,
                });
            }
        }
        for &[x, z, _, _] in FARMS {
            m.strokes.push(GrassStroke {
                path: vec![[x, z]],
                radius: 10.,
                paint: GrassPaint::Exclude(true),
            });
        }
        relief::boulders(doc, land.surface(), &self.stream)?;
        stream::dress(doc, bed, &river)?;
        // The bank tufts above deliberately reopen the shoreline. Clear
        // the final swept width of each deck, including leaning blades.
        if let Some(meadow) = &mut doc.scene.meadow {
            for (path, radius) in [
                ([[56.8, 0.], [75.2, 0.]], 2.12),
                ([[179., -49.2], [179., -68.8]], 1.21),
            ] {
                meadow.strokes.push(GrassStroke {
                    path: path.to_vec(),
                    radius,
                    paint: GrassPaint::Exclude(true),
                });
            }
        }
        outcrops::dress(self, doc, bed)?;
        structures::build(&mut doc.scene);
        doc.scene.cameras.extend(stations(land.surface())?);
        Ok(())
    }
}
