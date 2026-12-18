use super::*;

fn constant(settings: Settings, weather: Weather) -> Environment {
    Environment::new(settings, [Keyframe { at: 0, weather }]).unwrap()
}

#[test]
fn from_calm_to_moving_crest_and_seeded_turbulence() {
    let s = Settings::default();
    let at = |tick| Time::default().after(tick, Pace::REALTIME_60HZ);
    let field = |w| constant(s, w).snapshot(at(0)).wind;
    let calm = field(Weather::default());
    let p = Vec3::new(30., 4., 7.);
    assert_eq!(calm.sample(p), Vec3::ZERO);
    assert_eq!(calm.bend(p), Vec2::ZERO);
    let steady = Weather {
        wind: Vec2::new(3., 4.),
        ..Default::default()
    };
    assert_eq!(field(steady).sample(p), Vec3::new(3., 0., 4.));
    let w = Weather {
        gust_mps: 8.,
        ..steady
    };
    let e = constant(s, w);
    let peak = |x| {
        (0..720)
            .max_by(|&a, &b| {
                let v = |i| e.snapshot(at(i)).wind.sample(x).x();
                v(a).total_cmp(&v(b))
            })
            .unwrap()
    };
    assert_eq!(peak(Vec3::ZERO), 0);
    assert_eq!(peak(p), 360);
    let a = e.snapshot(at(0));
    let b = e.snapshot(at(360));
    assert!(a.wind.sample(Vec3::ZERO).distance_squared(b.wind.sample(p)) < 1e-9);
    assert!(b.wind.bend(p).length() <= 1.);
    let w = Weather {
        turbulence_mps: 1.,
        ..w
    };
    let sample = |seed| {
        constant(Settings { seed, ..s }, w)
            .snapshot(at(u32::MAX as u64))
            .sample(p)
    };
    assert_ne!(sample(4), sample(5));
    assert_eq!(sample(4), sample(4));
}

#[test]
fn terrain_shear_and_local_sources_have_bounded_support() {
    let settings = Settings {
        wind: WindSettings {
            channel: Some(Channel {
                center: Vec2::ZERO,
                radius_m: 5.,
                axis: Vec2::new(0., 2.),
                along: 2.,
                across: 0.,
            }),
            source: Some(WindSource {
                center: Vec3::ZERO,
                radius_m: 4.,
                velocity: Vec3::Y,
            }),
            shear: 0.5,
            ..Default::default()
        },
        ..Default::default()
    };
    let s = constant(
        settings,
        Weather {
            wind: Vec2::new(2., 3.),
            ..Default::default()
        },
    )
    .snapshot(Time::default());
    assert_eq!(s.sample(Vec3::ZERO).velocity, Vec3::new(0., 1., 6.));
    assert_eq!(
        s.sample(Vec3::new(10., 100., 0.)).velocity,
        Vec3::new(3., 0., 4.5)
    );
}

#[test]
fn no_streaming_state_or_query_order_dependence() {
    let e = constant(
        Settings {
            rain_band: Some(RainBand {
                origin: Vec2::ZERO,
                velocity: Vec2::new(5., 0.),
                half_width_m: 20.,
                extra_cover: 0.3,
            }),
            region: Some(Region {
                center: Vec2::ZERO,
                radius_m: 40.,
                temperature_delta_c: -2.,
                humidity_delta: 0.05,
                extra_extinction_per_m: 0.01,
            }),
            ..Default::default()
        },
        Weather {
            cloud_cover: 0.6,
            rain_mm_h: 13.,
            ..Default::default()
        },
    );
    let at = |n| {
        e.snapshot(Time {
            weather: n * SECOND,
            ..Time::default()
        })
    };
    let p = Vec3::X * 100.;
    let start = at(0).sample(Vec3::ZERO);
    assert_eq!(start.weather.temperature_c, 18.);
    assert_eq!(start.weather.humidity, 0.55);
    assert!(start.weather.visibility_m().unwrap() < 400.);
    assert_eq!(at(0).sample(p).weather.rain_mm_h, 0.);
    assert_eq!(at(20).sample(p).weather.rain_mm_h, 13.);
    assert!((at(20).sample(p).weather.cloud_cover - 0.9).abs() < 1e-5);
    assert_eq!(at(24).sample(p).weather.rain_mm_h, 0.);
    for p in [p, Vec3::X * -100.] {
        let s = at(18);
        let left = s.sample(p - Vec3::X * 0.001);
        let right = s.sample(p + Vec3::X * 0.001);
        assert!((left.weather.rain_mm_h - right.weather.rain_mm_h).abs() < 0.003);
    }
    assert_eq!(start, at(0).sample(Vec3::ZERO));
}

#[test]
fn override_returns_to_the_underlying_track() {
    let event = WeatherEvent {
        start: 10,
        end: 90,
        fade: 20,
        target: Weather {
            rain_mm_h: 15.,
            ..Default::default()
        },
    };
    let keys = [
        Keyframe {
            at: 1,
            weather: Weather::default(),
        },
        Keyframe {
            at: 100,
            weather: Weather {
                temperature_c: 0.,
                ..Default::default()
            },
        },
    ];
    let e = Environment::new(
        Settings {
            event: Some(event),
            ..Default::default()
        },
        keys,
    )
    .unwrap();
    let base = Environment::new(Settings::default(), keys).unwrap();
    assert_eq!(e.weather_at(0), keys[0].weather);
    assert_eq!(e.weather_at(20).rain_mm_h, 7.5);
    assert_eq!(e.weather_at(30), event.target);
    assert_eq!(e.weather_at(80).rain_mm_h, 7.5);
    assert_eq!(e.weather_at(90), base.weather_at(90));
    assert_eq!(e.weather_at(100), keys[1].weather);
}

#[test]
fn ambience_tracks_local_speed_rain_and_shelter() {
    let mut s = Sample::default();
    assert_eq!(s.ambience(1.), Ambience::default());
    s.velocity = Vec3::new(3., 0., 4.);
    s.weather.rain_mm_h = 6.;
    let open = s.ambience(1.);
    assert_eq!(
        open,
        Ambience {
            rain: 0.5,
            wind: 5. / 12.
        }
    );
    assert!(s.ambience(0.).rain < open.rain && s.ambience(0.).wind < open.wind);
    s.weather.rain_mm_h = 180.;
    s.velocity = -Vec3::X * 20.;
    assert_eq!(s.ambience(1.), Ambience { rain: 1., wind: 1. });
}

#[test]
fn visibility_has_no_infinite_recorded_distance() {
    let mut w = Weather {
        extinction_per_m: 0.,
        ..Default::default()
    };
    assert_eq!(w.visibility_m(), None);
    w.extinction_per_m = f32::from_bits(1);
    assert!(w.visibility_m().unwrap().is_finite());
    w.extinction_per_m = 0.002;
    let distance = w.visibility_m().unwrap();
    assert!(((-distance * f64::from(w.extinction_per_m)).exp() - 0.02).abs() < 1e-12);
}

#[test]
fn reject_invalid_authored_values_at_preparation() {
    let k = Keyframe {
        at: 0,
        weather: Weather::default(),
    };
    assert!(Environment::new(Settings::default(), []).is_err());
    assert!(Environment::new(Settings::default(), [k, k]).is_err());
    let mut settings = Settings::default();
    settings.wind.gust.period_s = 0;
    assert!(Environment::new(settings, [k]).is_err());
    for bad in [f32::NAN, f32::INFINITY, -1., 1.1] {
        let mut input = k;
        input.weather.humidity = bad;
        assert!(Environment::new(Settings::default(), [input]).is_err());
    }
}
