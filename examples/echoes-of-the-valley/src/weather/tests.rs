use super::*;
use sashiko::math::Vec3;

fn plan(args: &str) -> Playback {
    Playback::parse(
        &args
            .split_whitespace()
            .map(OsString::from)
            .collect::<Vec<_>>(),
    )
    .unwrap()
    .unwrap()
}

#[test]
fn cycle_can_start_at_night_and_resume_across_midnight() {
    let p = plan("--weather cycle --weather-at 23:59");
    let w = ValleyWeather::new(p);
    assert_eq!(w.at(0).time.solar % DAY / (60 * SECOND), 1439);
    assert_eq!(direct_lux(&w.at(0)), 0.);
    assert!(sky().at(&w.at(0)).direct_lux > 0.);
    assert_eq!(w.at(10).time.solar % DAY, 0);
    let saved = ValleyWeather::new(p.resume(4));
    assert_eq!(saved.at(7), w.at(11));
    assert_eq!(w.at(14400).time.solar, w.at(0).time.solar + DAY);
}

#[test]
fn valley_day_keys_direct_access_and_save_restore() {
    let day = ValleyWeather::new(plan("--weather day"));
    assert_eq!(day.playback(), Playback::day());
    for minute in HOURS[0]..=*HOURS.last().unwrap() {
        let arg = format!("--weather-at {:02}:{:02}", minute / 60, minute % 60);
        assert_eq!(plan(&arg).time(0).solar % DAY / (60 * SECOND), minute);
    }
    for (i, m) in HOURS.iter().enumerate() {
        let tick = i as u64 * HZ * 20;
        let s = day.at(tick);
        assert_eq!(s.time.solar % DAY, *m * 60 * SECOND);
        let arg = format!("--weather-at {:02}:{:02}", m / 60, m % 60);
        assert_eq!(s, ValleyWeather::new(plan(&arg)).at(0));
        assert_eq!(
            s,
            ValleyWeather::new(plan(&format!("--weather-tick {tick}"))).at(0)
        );
    }
    let p = Vec3::new(0., 2., 194.);
    let west = Vec3::new(-240., 2., 0.);
    let east = Vec3::new(240., 2., 0.);
    assert_eq!(day.at(70 * HZ).sample(east).weather.rain_mm_h, 0.);
    assert!(day.at(70 * HZ).sample(west).weather.rain_mm_h > 0.);
    assert_eq!(day.at(80 * HZ).sample(p).weather.rain_mm_h, 15.);
    assert!(day.at(90 * HZ).sample(east).weather.rain_mm_h > 0.);
    assert_eq!(day.at(90 * HZ).sample(west).weather.rain_mm_h, 0.);
    assert_eq!(day.at(100 * HZ).sample(p).weather.rain_mm_h, 0.);
    assert!(day.at(100 * HZ).sample(p).weather.moisture > 0.5);
    for day in [
        day,
        ValleyWeather::default(),
        ValleyWeather::new(plan("--weather-speed 2.5 --weather-seed 123")),
    ] {
        let stored = serde_json::to_vec(&day.plan.resume(601)).unwrap();
        let restored = ValleyWeather::new(serde_json::from_slice(&stored).unwrap());
        for tick in [0, 1, 1131, 1800, 5511, 7088, 80_000] {
            assert_eq!(restored.at(tick), day.at(601 + tick));
        }
    }
}

#[test]
fn cloud_cover_softens_daylight_without_an_abrupt_light_switch() {
    let day = ValleyWeather::new(Playback::day());
    assert_eq!(direct_lux(&day.at(20 * HZ)), CLEAR_SUN_LUX);
    let rainy = direct_lux(&day.at(80 * HZ));
    assert!(rainy < 0.1 * CLEAR_SUN_LUX && rainy > 0.);
    let mut prior = direct_lux(&day.at(0));
    for tick in 1..=7200 {
        let lux = direct_lux(&day.at(tick));
        assert!((lux - prior).abs() < 0.005 * CLEAR_SUN_LUX);
        prior = lux;
    }
}

#[test]
fn isolated_presets_and_invalid_input() {
    let frozen = ValleyWeather::new(plan("--weather rain --weather-speed 0"));
    assert_eq!(frozen.at(0), frozen.at(500_000));
    for (key, expected) in [("calm", 0.), ("steady", 5.)] {
        let w = ValleyWeather::new(plan(&format!("--weather {key}")));
        for t in [0, 57, 12000] {
            assert_eq!(w.at(t).wind.sample(Vec3::Y * 5.), Vec3::X * expected);
        }
    }
    for args in [
        "--weather",
        "--weather-at 18:10",
        "--weather-at 10:83",
        "--weather-speed NaN",
        "--weather-speed -1",
        "--weather-tick 7201",
        "--weather unknown",
        "--weather rain --weather calm",
        "--weather-tick 0 --weather-at 12:00",
    ] {
        assert!(
            Playback::parse(
                &args
                    .split_whitespace()
                    .map(OsString::from)
                    .collect::<Vec<_>>()
            )
            .is_err(),
            "{args}"
        );
    }
}

#[test]
fn advancing_game_clock_is_the_only_way_to_change_the_snapshot() {
    let mut game = crate::Game::new(Default::default());
    let mut last = game.environment();
    for _ in 0..32 {
        while !game.tick(Default::default()) {
            assert_eq!(last, game.environment());
            std::thread::yield_now();
        }
        last = game.environment();
        assert_eq!(last, game.weather.at(game.clock));
    }
    let view = game.view;
    game.view.eye += Vec3::X * 200.;
    assert_eq!(last, game.environment());
    game.view = view;
}

#[test]
#[ignore = "release measurement on an idle host"]
fn update_and_query_cost() {
    use std::{hint::black_box, time::Instant};
    let day = ValleyWeather::new(plan("--weather day"));
    let points = std::array::from_fn::<_, 1000, _>(|i| {
        Vec3::new(
            (i % 40) as f32 * 12. - 240.,
            (i % 20) as f32,
            (i / 40) as f32 * 20. - 240.,
        )
    });
    let mut updates = Vec::with_capacity(7200);
    let mut queries = Vec::with_capacity(7200);
    let mut constants = Vec::with_capacity(7200);
    let mut previous = day.at(0).wind;
    for (i, tick) in (0..120).chain(0..7200).enumerate() {
        let t = Instant::now();
        let s = black_box(day.at(black_box(tick)));
        let update = t.elapsed();
        // Time only the extra host-side rows, not a GPU pass or a transfer.
        let t = Instant::now();
        black_box((s.wind.uniforms(), previous.uniforms(), s.front.plane()));
        let pack = t.elapsed();
        previous = s.wind;
        let t = Instant::now();
        for &p in &points {
            black_box(s.sample(p));
        }
        let query = t.elapsed();
        if i >= 120 {
            updates.push(update);
            queries.push(query);
            constants.push(pack);
        }
    }
    for (name, mut values) in [
        ("update", updates),
        ("1000 points", queries),
        ("host constant rows", constants),
    ] {
        values.sort_unstable();
        println!(
            "{name} n={} median={:?} p95={:?} max={:?}",
            values.len(),
            values[3599],
            values[6839],
            values.last().unwrap()
        );
    }
}
