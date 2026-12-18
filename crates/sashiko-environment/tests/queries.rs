//! Reproducible host-only measurement. Keep the workload independent of a game executable.
use sashiko_environment::*;
use sashiko_math::{Vec2, Vec3};
use std::{hint::black_box, time::Instant};

fn forecast() -> Environment {
    let settings = Settings {
        seed: 42,
        site: Site {
            latitude_deg: -35.5,
            ..Default::default()
        },
        wind: WindSettings {
            gust: Gust {
                direction: Vec2::new(1., 0.42),
                wavelength_m: 108.,
                period_s: 12,
            },
            channel: Some(Channel {
                center: Vec2::new(0., 35.),
                radius_m: 155.,
                axis: Vec2::new(0.2, 1.),
                along: 1.2,
                across: 0.56,
            }),
            shear: 0.35,
            aloft: Vec2::new(2.6, 0.84),
            ..Default::default()
        },
        rain_band: Some(RainBand {
            origin: Vec2::new(-1920., 0.),
            velocity: Vec2::new(24., 0.),
            half_width_m: 325.,
            extra_cover: 0.28,
        }),
        region: Some(Region {
            center: Vec2::new(55., 90.),
            radius_m: 126.,
            temperature_delta_c: -1.4,
            humidity_delta: 0.06,
            extra_extinction_per_m: 0.0006,
        }),
        ..Default::default()
    };
    let keys = [
        (0.5, 0.1, 0.3, 0.07),
        (1.6, 0.5, 1.2, 0.18),
        (3.4, 1.1, 2.3, 0.38),
        (4.7, 2.1, 4.7, 0.77),
        (6.1, 2.9, 5.3, 0.96),
        (2.1, 1.6, 1.8, 0.32),
        (0.8, -0.3, 0.6, 0.12),
    ];
    Environment::new(
        settings,
        std::array::from_fn::<_, 7, _>(|i| {
            let (x, z, gust_mps, turbulence_mps) = keys[i];
            Keyframe {
                at: i as u64 * 20 * SECOND,
                weather: Weather {
                    wind: Vec2::new(x, z),
                    gust_mps,
                    turbulence_mps,
                    rain_mm_h: if i == 4 { 15. } else { 0. },
                    cloud_cover: [0.36, 0.30, 0.55, 0.74, 0.70, 0.55, 0.38][i],
                    ..Default::default()
                },
            }
        }),
    )
    .unwrap()
}

fn points() -> [Vec3; 1000] {
    std::array::from_fn(|i| {
        Vec3::new(
            (i % 40) as f32 * 12. - 240.,
            (i % 20) as f32,
            (i / 40) as f32 * 20. - 240.,
        )
    })
}

#[test]
fn batch_order_lengths_and_changed_gust() {
    let s = forecast().snapshot(Time::default());
    let p = [Vec3::X, Vec3::Y, Vec3::ZERO, -Vec3::X, Vec3::Y];
    let fixed = PreparedPoints::new(&s, &p);
    let mut out = [Sample::default(); 5];
    assert!(s.sample_many(&p[1..], &mut out).is_err());
    assert!(fixed.sample_into(&s, &mut out[..4]).is_err());
    assert_eq!(out, [Sample::default(); 5]);
    s.sample_many(&[], &mut []).unwrap();
    PreparedPoints::new(&s, &[])
        .sample_into(&s, &mut [])
        .unwrap();
    s.sample_many(&p, &mut out).unwrap();
    assert_eq!(out, p.map(|point| s.sample(point)));
    let changed = Environment::new(
        Settings::default(),
        [Keyframe {
            at: 0,
            weather: s.background,
        }],
    )
    .unwrap()
    .snapshot(Time::default());
    fixed.sample_into(&changed, &mut out).unwrap();
    assert_eq!(out, p.map(|point| changed.sample(point)));
}

#[test]
fn prepared_wind_tracks_rounded_scalar_angles_across_quadrants_and_ranges() {
    let e = forecast();
    let mut points = points().to_vec();
    for i in -64..=64 {
        let angle = i as f32 * std::f32::consts::FRAC_PI_2;
        for adjust in [-1e-5, 0., 1e-5] {
            points.push(Vec3::new((angle + adjust) / 0.31, 0., 0.));
        }
    }
    for x in [1e-6, -800., 2400., 2500., 1e5, -1e7] {
        points.push(Vec3::new(x, 3., 0.));
    }
    let fixed = PreparedPoints::new(&e.snapshot(Time::default()), &points);
    let mut out = vec![Sample::default(); points.len()];
    let mut max_error = 0_f32;
    for tick in (0..=7200).step_by(29) {
        let s = e.snapshot(Time::default().after(tick, Pace::REALTIME_60HZ));
        fixed.sample_into(&s, &mut out).unwrap();
        for (p, sample) in points.iter().zip(&out) {
            let direct = s.sample(*p);
            assert_eq!(direct.weather, sample.weather);
            let delta = sample.velocity.distance_squared(direct.velocity).sqrt();
            assert!(delta <= 0.00002, "tick {tick} at {p:?} error {delta}");
            max_error = max_error.max(delta);
            if p.x().abs() >= 2500. {
                assert_eq!(*sample, direct);
            }
        }
        let saved = out.clone();
        fixed.sample_into(&s, &mut out).unwrap();
        assert_eq!(out, saved);
    }
    println!("maximum velocity error {max_error} m/s");
}

#[test]
#[ignore = "release measurement on an idle host"]
fn query_cost() {
    let environment = forecast();
    let points = points();
    let prepared = PreparedPoints::new(&environment.snapshot(Time::default()), &points);
    let mode = std::env::var("SASHIKO_QUERY_BENCH").unwrap_or_default();
    let mut output = [environment.snapshot(Time::default()).sample(Vec3::ZERO); 1000];
    let mut timings = [
        ("snapshot", Vec::with_capacity(7200)),
        ("queries", Vec::with_capacity(7200)),
        ("uniforms", Vec::with_capacity(7200)),
    ];
    let mut previous = WindField::default();
    for (i, tick) in (0..120).chain(0..7200).enumerate() {
        let time = Time::default().after(tick, Pace::REALTIME_60HZ);
        let start = Instant::now();
        let s = black_box(environment.snapshot(black_box(time)));
        let update = start.elapsed();
        let start = Instant::now();
        match mode.as_str() {
            "scalar" => {
                for (p, dst) in black_box(&points).iter().zip(&mut output) {
                    *dst = s.sample(*p);
                }
            }
            "moving" => s.sample_many(black_box(&points), &mut output).unwrap(),
            "weather" => {
                for (p, dst) in black_box(&points).iter().zip(&mut output) {
                    dst.weather = s.weather_at(*p);
                }
            }
            "wind" => {
                for (p, dst) in black_box(&points).iter().zip(&mut output) {
                    dst.velocity = s.wind.sample(*p);
                }
            }
            "" | "fixed" => prepared.sample_into(&s, &mut output).unwrap(),
            _ => panic!("unknown measurement"),
        }
        black_box(&output);
        let query = start.elapsed();
        let start = Instant::now();
        black_box((s.wind.uniforms(), previous.uniforms(), s.front.plane()));
        let pack = start.elapsed();
        previous = s.wind;
        if i >= 120 {
            for ((_, times), t) in timings.iter_mut().zip([update, query, pack]) {
                times.push(t.as_nanos());
            }
        }
    }
    for (name, mut times) in timings {
        times.sort_unstable();
        println!(
            "{name} ns p50={} p95={} p99={}",
            times[3599], times[6839], times[7127]
        );
    }
}
