use super::*;
use crate::{Environment, Keyframe, RainBand, Settings, Time, Weather};

fn rain(rate: f32) -> Sample {
    Sample {
        weather: Weather {
            rain_mm_h: rate,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn basin() -> Receiver {
    Receiver {
        basin_mm: 1.5,
        response: Response {
            film_mm: 0.25,
            drain_mm_h: 0.,
            drying: 0.,
        },
        ..Receiver::open(Response::SOIL)
    }
}

#[test]
fn conserved_rain_overflow_and_shelter() {
    let mut water = SurfaceWater::new(basin()).unwrap();
    water.advance(rain(6.), 1., SECOND * 60);
    assert!((water.water_mm() - 0.1).abs() < 1e-6);
    assert_eq!(water.wetness().pool_mm, 0.);
    water.advance(rain(6.), 1., SECOND * 240);
    assert_eq!(
        water.wetness(),
        Wetness {
            film: 1.,
            pool_mm: 0.25
        }
    );
    water.advance(rain(100.), 1., SECOND * 3600);
    assert_eq!(water.water_mm(), 1.75);
    for (r, expected) in [
        (
            Receiver {
                exposure: 0.,
                ..basin()
            },
            0.,
        ),
        (Receiver { up: 0.7, ..basin() }, 0.25),
        (
            Receiver {
                exposure: 0.5,
                ..basin()
            },
            0.5,
        ),
    ] {
        let mut water = SurfaceWater::new(r).unwrap();
        water.advance(rain(10.), 1., SECOND * 360);
        assert!((water.water_mm() - expected).abs() < 1e-6);
    }
}

#[test]
fn exposure_heat_humidity_and_wind_control_drying() {
    let mut base = SurfaceWater::new(Receiver {
        basin_mm: 2.,
        ..Receiver::open(Response::SOIL)
    })
    .unwrap();
    base.advance(rain(18.), 1., SECOND * 600);
    let dry = |humidity, temperature_c, speed, sun| {
        let mut w = base;
        let mut air = rain(0.);
        air.weather.humidity = humidity;
        air.weather.temperature_c = temperature_c;
        air.velocity = Vec3::X * speed;
        w.advance(air, sun, SECOND * 1200);
        w.water_mm()
    };
    let reference = dry(0.5, 20., 0., 1.);
    assert!(dry(0.5, 20., 0., 0.) > reference);
    assert!(dry(0.5, 30., 0., 1.) < reference);
    assert!(dry(0.5, 20., 8., 1.) < reference);
    assert!(dry(0.9, 20., 0., 1.) > reference);
    let mut fractions = vec![];
    for response in [
        Response::SOIL,
        Response::ROCK,
        Response::LEAF,
        Response::GRASS,
    ] {
        let mut w = SurfaceWater::new(Receiver::open(response)).unwrap();
        w.advance(rain(15.), 1., SECOND * 300);
        assert_eq!(w.wetness().film, 1.);
        w.advance(rain(0.), 1., SECOND * 200);
        fractions.push(w.wetness().film);
        w.advance(rain(0.), 1., SECOND * 7200);
        assert_eq!(w.wetness(), Wetness::default());
    }
    assert!(
        fractions[0] > fractions[1] && fractions[1] > fractions[3] && fractions[3] > fractions[2]
    );
}

#[test]
fn decimal_tile_boundaries_and_restored_levels_use_the_same_samples() {
    let start = Environment::new(
        Settings::default(),
        [Keyframe {
            at: 0,
            weather: rain(12.).weather,
        }],
    )
    .unwrap()
    .snapshot(Time::default());
    let origin = 100_f32;
    let edge = origin + 0.1 * 3.;
    let tile =
        |x| WaterGrid::new(&start, Vec2::new(x, 0.), 0.1, [4, 2], |_| (0., basin())).unwrap();
    let mut left = tile(origin);
    let mut right = tile(edge);
    left.restore(1, &[0., 0., 0.25, 0.01, 0., 0., 0., 0.8])
        .unwrap();
    right
        .restore(1, &[0.01, 0., 0., 0., 0.8, 0., 0., 0.])
        .unwrap();
    for z in [0., 0.025, 0.05, 0.1] {
        let p = Vec2::new(edge, z);
        let level = left.wetness(p).unwrap();
        assert_eq!(Some(level), right.wetness(p));
        assert!(level.film > 0.);
    }
    assert!(left.wetness(Vec2::new(edge.next_up(), 0.)).is_none());
    assert!(left.wetness(Vec2::new(f32::NAN, 0.)).is_none());
    assert!(WaterGrid::new(&start, Vec2::ZERO, 1., [usize::MAX, 2], |_| unreachable!()).is_err());
    assert!(WaterGrid::new(&start, Vec2::ZERO, 1., [1, 2], |_| unreachable!()).is_err());
    assert!(WaterGrid::new(&start, Vec2::ZERO, 0., [3, 3], |_| unreachable!()).is_err());
    assert!(
        WaterGrid::new(
            &start,
            Vec2::new(f32::NAN, 1.),
            1.,
            [3, 3],
            |_| unreachable!()
        )
        .is_err()
    );
}

#[test]
fn rows_interpolate_both_axes_and_preserve_the_closed_boundary() {
    let env = Environment::new(
        Settings::default(),
        [Keyframe {
            at: 0,
            weather: Weather::default(),
        }],
    )
    .unwrap();
    let mut grid = WaterGrid::new(
        &env.snapshot(Time::default()),
        Vec2::new(-1., 3.),
        2.,
        [2, 2],
        |_| (0., basin()),
    )
    .unwrap();
    grid.restore(0, &[0., 0.25, 0.125, 1.25]).unwrap();
    let row = grid.wetness_row(3.5);
    assert_eq!(row(-1.).unwrap().film, 0.125);
    assert_eq!(
        row(0.),
        Some(Wetness {
            film: 0.5625,
            pool_mm: 0.125
        })
    );
    assert_eq!(row(1.).unwrap().pool_mm, 0.25);
    assert_eq!(grid.wetness_row(5.)(1.).unwrap().pool_mm, 1.);
    assert!(row(1.1).is_none() && row(f32::NAN).is_none());
    assert!(grid.wetness_row(2.99)(0.).is_none());
}

#[test]
fn shared_edge_pause_and_checkpoint_are_independent_of_draws() {
    let e = Environment::new(
        Settings {
            rain_band: Some(RainBand {
                origin: Vec2::new(-2., 0.),
                velocity: Vec2::new(0.05, 0.),
                half_width_m: 4.,
                extra_cover: 0.2,
            }),
            ..Default::default()
        },
        [Keyframe {
            at: 0,
            weather: rain(12.).weather,
        }],
    )
    .unwrap();
    let at = |s| {
        e.snapshot(Time {
            weather: s * SECOND,
            ..Default::default()
        })
    };
    let tile =
        |x| WaterGrid::new(&at(0), Vec2::new(x, -1.), 0.5, [5, 5], |_| (0., basin())).unwrap();
    let mut a = tile(-2.);
    let mut b = tile(0.);
    let mut resumed = tile(0.);
    let mut saved = [0.; 25];
    for n in 1..=90 {
        let snap = at(n);
        b.advance(&snap).unwrap();
        b.advance(&snap).unwrap();
        a.advance(&snap).unwrap();
        let p = Vec2::new(0., -0.125);
        assert_eq!(a.wetness(p), b.wetness(p));
        if n == 34 {
            let time = b.save(&mut saved).unwrap();
            resumed.restore(time, &saved).unwrap();
        } else if n > 34 {
            resumed.advance(&snap).unwrap();
        }
    }
    assert!(a.wetness(Vec2::new(-1., 0.)).unwrap().film > 0.);
    assert!(a.wetness(Vec2::new(0.1, 0.)).is_none());
    let mut copy = [0.; 25];
    let time = b.save(&mut saved).unwrap();
    assert!(b.advance(&at(0)).is_err());
    copy[24] = f64::NAN;
    assert!(b.restore(0, &copy).is_err());
    assert_eq!(resumed.save(&mut copy).unwrap(), time);
    assert_eq!(copy, saved);
    assert_eq!(b.save(&mut copy).unwrap(), time);
    assert_eq!(copy, saved);
    assert!(b.restore(0, &[]).is_err());
    b.reset(0);
    assert_eq!(b.wetness(Vec2::ZERO), Some(Wetness::default()));
    assert!(
        SurfaceWater::new(Receiver {
            up: f32::NAN,
            ..basin()
        })
        .is_err()
    );
}
