use super::*;
use crate::{Environment, Keyframe, Time, Weather};
use crate::{RainBand, Region, Settings};
use sashiko_terrain::{GridSpec, TerrainSample, TerrainSnapshot};

fn surface(tiles: u16, incision: f32) -> TerrainSnapshot {
    let g = GridSpec {
        tiles: [tiles; 2],
        origin: [-16; 2],
        tile_cells: 32 / tiles,
        spacing_mm: 500,
    }
    .try_into()
    .unwrap();
    TerrainSnapshot::from_fn(g, 0, |p| {
        let [x, z] = g.world(p);
        let r = x.hypot(z);
        // A low saddle on the east rim spills at 18 mm.
        let wall = if x > 0. && z.abs() <= 0.6 {
            0.
        } else {
            (r - 5.).max(0.) * 0.035
        };
        let bed = (r * 0.005).min(0.018) + wall;
        let mut s = TerrainSample::soil(
            bed - if z.abs() <= 0.6 && x > 0. {
                incision
            } else {
                0.
            },
        );
        if x < -5. && z.abs() <= 1.0 {
            s.river_depth = 0.1;
        }
        s
    })
    .unwrap()
}
fn unit(tiles: u16, cut: f32, version: u8) -> TerrainWater {
    let s = surface(tiles, cut);
    TerrainWater::new(
        Arc::new(HydrologyMap::build(&s, 2).unwrap()),
        [version; 32],
        0,
        10,
    )
    .unwrap()
}

fn ledger(w: &TerrainWater) {
    let residual = w.stored_m3() - w.balance().retained_m3();
    assert!(residual.abs() < 1e-8, "{residual} {:?}", w.balance());
}

const RAIN: RainFlux = RainFlux {
    rain_mm_h: 84.,
    evaporation_mm_h: 0.55,
};
const DRY: RainFlux = RainFlux {
    rain_mm_h: 0.,
    evaporation_mm_h: 12.,
};

#[test]
fn rain_crosses_tiles_fills_spills_and_drains() {
    let mut a = unit(1, 0., 1);
    let mut b = unit(4, 0., 1);
    for _ in 0..160 {
        a.step(RAIN).unwrap();
        b.step(RAIN).unwrap();
        ledger(&b);
    }
    assert_eq!(a.checkpoint(), b.checkpoint());
    let m = a.balance();
    assert!(
        m.spill_m3 > 0.
            && m.runoff_m3 > 0.
            && m.infiltration_m3 > 0.
            && m.stream_inflow_m3 > 0.
            && m.outflow_m3 > 0.,
        "{m:?}"
    );
    assert!((m.rain_m3 - 0.084 * 1600. / 3600. * 256.).abs() < 1e-9);
    assert!(a.pool_m3() > 0. && a.wetness(Vec2::ZERO).unwrap().pool_mm > 2.);
    assert!(a.wetness(Vec2::new(20., -1.)).is_none());
    for _ in 0..3000 {
        a.step(DRY).unwrap();
    }
    ledger(&a);
    assert!(a.stored_m3() < 1e-8, "{} {:?}", a.stored_m3(), a.balance());
}

#[test]
fn checkpoint_and_water_transfer_preserve_the_ledger() {
    let mut a = unit(4, 0., 1);
    let mut b = unit(4, 0., 1);
    for _ in 0..61 {
        a.step(RAIN).unwrap();
    }
    let json = serde_json::to_vec(a.checkpoint()).unwrap();
    let saved = serde_json::from_slice(&json).unwrap();
    b.restore(&saved).unwrap();
    for _ in 0..90 {
        a.step(RAIN).unwrap();
        b.step(RAIN).unwrap();
    }
    assert_eq!(a.checkpoint(), b.checkpoint());
    let mut wrong = saved.clone();
    wrong.pools[0] = f64::NAN;
    assert!(b.restore(&wrong).is_err());
    assert_eq!(a.checkpoint(), b.checkpoint());
    let mut cut = unit(4, 0.08, 2);
    assert!(cut.restore(&saved).is_err());
    cut.transfer_from(&a).unwrap();
    ledger(&cut);
    assert!((a.stored_m3() - cut.stored_m3()).abs() < 1e-10);
    for _ in 0..50 {
        cut.step(DRY).unwrap();
    }
    assert!(cut.pool_m3() < a.pool_m3());
    ledger(&cut);
}

#[test]
fn weather_time_is_fixed_and_presentation_cannot_advance_water() {
    let env = Environment::new(
        Default::default(),
        [Keyframe {
            at: 0,
            weather: Weather {
                rain_mm_h: 60.,
                ..Default::default()
            },
        }],
    )
    .unwrap();
    let mut water = unit(4, 0., 1);
    let at = |n| {
        env.snapshot(Time {
            weather: n * SECOND,
            ..Default::default()
        })
    };
    water.advance(&at(10)).unwrap();
    let state = water.checkpoint().clone();
    water.advance(&at(10)).unwrap();
    assert!(water.advance(&at(9)).is_err());
    assert!(water.advance(&at(40)).is_err());
    assert!(
        water
            .step(RainFlux {
                rain_mm_h: f32::NAN,
                ..DRY
            })
            .is_err()
    );
    assert_eq!(&state, water.checkpoint());
    water.reset(0);
    assert_eq!(water.stored_m3(), 0.);
}

#[test]
fn prepared_flux_matches_spatial_weather_with_and_without_a_rain_front() {
    let band = RainBand {
        origin: Vec2::new(-3., 0.),
        velocity: Vec2::new(0.3, 0.),
        half_width_m: 5.,
        extra_cover: 0.1,
    };
    for settings in [
        Settings::default(),
        Settings {
            rain_band: Some(band),
            region: Some(Region {
                center: Vec2::ZERO,
                radius_m: 3.,
                temperature_delta_c: 8.,
                humidity_delta: 0.2,
                extra_extinction_per_m: 0.,
            }),
            ..Default::default()
        },
    ] {
        let env = Environment::new(
            settings,
            [Keyframe {
                at: 0,
                weather: Weather {
                    rain_mm_h: 90.,
                    wind: Vec2::new(4., 2.),
                    ..Default::default()
                },
            }],
        )
        .unwrap();
        let mut a = unit(4, 0., 1);
        let mut b = unit(4, 0., 1);
        for tick in 1..=24 {
            let t = Time {
                weather: tick * 10 * SECOND,
                ..Default::default()
            };
            let snapshot = env.snapshot(t);
            a.advance(&snapshot).unwrap();
            b.integrate(t.weather, |m, i, y| {
                let [x, z] = m.center(i);
                RainFlux::at(&snapshot, Vec3::new(x, y, z))
            });
        }
        assert_eq!(a.checkpoint(), b.checkpoint());
        ledger(&a);
    }
}

fn connected_ponds(drain: bool) -> TerrainWater {
    use sashiko_terrain::{DetailLevel, GroundRelief, TerrainDetail};
    let grid = GridSpec {
        tiles: [2; 2],
        origin: [-16; 2],
        tile_cells: 16,
        spacing_mm: 500,
    }
    .try_into()
    .unwrap();
    let bed = |[x, z]: [f32; 2]| {
        if drain {
            return x * 0.02;
        }
        let left = (x + 2.).hypot(z) * 0.015;
        let right = 0.013 + (x - 2.).hypot(z) * 0.012;
        let spill = if x < -2. && z.abs() < 0.3 { 0.008 } else { 1. };
        left.min(right).min(spill)
    };
    let s = TerrainSnapshot::from_fn(grid, 1, |p| TerrainSample::soil(bed(grid.world(p)))).unwrap();
    let map = Arc::new(HydrologyMap::build(&s, 2).unwrap());
    let detail = TerrainDetail::sample(
        &s,
        3000,
        |_| DetailLevel::Base,
        |s| GroundRelief {
            elevation: bed(s.world),
            compaction: 0.,
        },
    )
    .unwrap();
    TerrainWater::detailed(
        Arc::new(detail.drainage(map).unwrap()),
        [u8::from(drain); 32],
        0,
        10,
    )
    .unwrap()
}

#[test]
fn spills_keep_their_volume_while_in_transit_and_across_an_edit() {
    let mut a = connected_ponds(false);
    let mut restored = connected_ponds(false);
    let mut slope = connected_ponds(true);
    assert_eq!(a.ponds().len(), 2);
    assert!(slope.ponds().is_empty());
    let mut partial = false;
    for _ in 0..180 {
        a.step(RAIN).unwrap();
        ledger(&a);
        partial |= a.soil_water().any(|x| x.coverage > 0. && x.coverage < 1.);
    }
    assert!(partial && a.state.transit.iter().sum::<f64>() > 0.);
    assert!(a.balance().spill_m3 > 0. && a.balance().outflow_m3 > 0.);
    let saved = serde_json::from_slice(&serde_json::to_vec(a.checkpoint()).unwrap()).unwrap();
    restored.restore(&saved).unwrap();
    slope.transfer_from(&restored).unwrap();
    ledger(&slope);
    assert_eq!(slope.pool_m3(), 0.);
    assert!((a.stored_m3() - slope.stored_m3()).abs() < 1.0e-8);
    for _ in 0..80 {
        a.step(DRY).unwrap();
        restored.step(DRY).unwrap();
        slope.step(DRY).unwrap();
        ledger(&slope);
        ledger(&restored);
        assert_eq!(a.checkpoint(), restored.checkpoint());
    }
    let mut invalid = saved.clone();
    invalid.transit[0] += 0.000002;
    assert!(restored.restore(&invalid).is_err());
    let mut invalid = saved.clone();
    invalid.shores[0].level_m += 0.001;
    assert!(restored.restore(&invalid).is_err());
    let mut invalid = saved.clone();
    invalid.shores[0].stain = f32::NAN;
    assert!(restored.restore(&invalid).is_err());
    let mut invalid = saved;
    invalid.transit = Box::default();
    assert!(restored.restore(&invalid).is_err());
    assert_eq!(restored.checkpoint(), a.checkpoint());
    restored.reset(0);
    assert_eq!(restored.stored_m3(), 0.);
    assert!(
        restored
            .ponds()
            .iter()
            .all(|s| s.stain == 0. && s.turbidity == 0.)
    );
}
