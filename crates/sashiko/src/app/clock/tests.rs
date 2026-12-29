use super::*;
use crate::App;

fn clock(rate: u32, refresh: Option<u32>, limit: u32) -> FrameClock {
    let app = App::new((), NonZeroU32::new(rate).unwrap());
    let mut clock = app.frame_clock(NonZeroU32::new(limit).unwrap());
    clock.set_refresh(refresh);
    clock
}

#[test]
fn alternating_returns_follow_one_refresh_with_bounded_phase_error() {
    for hz in [30, 60, 120] {
        for first_short in [true, false] {
            let mut c = clock(hz, Some(hz * 1000), 8);
            for i in 0..3600 {
                let short = (i % 2 == 0) == first_short;
                let period = if short { 0.4 } else { 1.6 };
                assert_eq!(
                    c.advance(Duration::from_secs_f64(period / f64::from(hz))),
                    1
                );
                assert_eq!(c.previous_weight(), 0.);
            }
        }
        // A sustained timing mismatch must not become a change in speed.
        let mut c = clock(hz, Some(hz * 1000), 8);
        let mut steps = 0;
        for i in 1..=3600 {
            let period = if i % 2 == 0 { 0.4 } else { 1.58 };
            steps += c.advance(Duration::from_secs_f64(period / f64::from(hz)));
            let sample = steps as f64 - c.previous_weight();
            let wall = f64::from(i) * 0.99 + if i % 2 == 0 { 0. } else { 0.59 };
            assert!((-1.0001..=1.2501).contains(&(sample - wall)));
        }
    }
}

#[test]
fn continuous_samples_at_fractional_fast_and_slow_display_rates() {
    for (refresh, fps) in [
        (Some(59_940), 59.94),
        (Some(75_000), 75.),
        (Some(120_000), 120.),
        (Some(144_000), 144.),
        (Some(60_000), 45.),
        (None, 45.),
    ] {
        let mut c = clock(60, refresh, 8);
        let mut start = Duration::ZERO;
        let mut ticks = 0;
        let mut last = 0.;
        for i in 1..=60_000 {
            let end = Duration::from_secs_f64(f64::from(i) / fps);
            ticks += c.advance(end - start);
            start = end;
            let sample = ticks as f64 - c.previous_weight();
            assert!((sample - end.as_secs_f64() * 60.).abs() <= 1.0001);
            if i > 4 {
                assert!((sample - last - 60. / fps).abs() < 1e-6);
            }
            last = sample;
        }
    }
}

#[test]
fn repeated_refresh_notifications_preserve_the_rational_period() {
    let mut c = clock(60, Some(59_940), 8);
    let mut total = 0;
    for _ in 0..99_900 {
        c.set_refresh(Some(59_940));
        total += c.advance(Duration::from_nanos(16_683_350));
    }
    assert_eq!((total, c.previous_weight()), (100_000, 0.));
}

#[test]
fn switching_rates_preserves_phase_and_uses_relative_tolerance() {
    for hz in [30, 60, 120] {
        let center = hz * 1000;
        let margin = center / 120;
        let mut c = clock(hz, None, 4);
        for rate in [
            None,
            Some(0),
            Some(center - margin - 1),
            Some(center + margin + 1),
        ] {
            c.set_refresh(rate);
            assert_eq!(c.presentation_budget(), None);
        }
        for rate in [center - margin, center + margin] {
            c.set_refresh(Some(rate));
            assert!(c.presentation_budget().is_some());
        }
    }
    let mut c = clock(60, Some(120_000), 4);
    assert_eq!(c.advance(Duration::from_millis(5)), 1);
    assert_eq!(c.previous_weight(), 0.7);
    c.set_refresh(Some(60_000));
    assert_eq!(c.presentation_budget(), Some(Duration::from_millis(17)));
    assert_eq!(c.advance(Duration::from_millis(10)), 1);
    assert_eq!(c.previous_weight(), 0.7);
    c.set_refresh(None);
    assert_eq!(c.advance(Duration::from_millis(1)), 0);
    assert_eq!(c.previous_weight(), 0.7);
    assert_eq!(c.advance(Duration::from_millis(9)), 0);
    assert_eq!(c.previous_weight(), 0.5);
}

#[test]
fn hitch_and_long_stop_are_repaid_once_in_bounded_batches() {
    let mut c = clock(60, Some(60_000), 6);
    assert_eq!(c.advance(Duration::from_millis(75)), 5);
    assert_eq!(c.previous_weight(), 0.5);
    assert_eq!(c.advance(Duration::from_secs(2)), 6);
    assert_eq!(c.advance(Duration::ZERO), 0);
    c.set_refresh(Some(144_000));
    let mut ticks = 6;
    for _ in 0..25 {
        let n = c.advance(Duration::from_millis(10));
        assert!(n <= 6);
        ticks += n;
    }
    assert_eq!(ticks, 135);
    assert_eq!(c.previous_weight(), 0.5);
    assert_eq!(c.advance(Duration::from_millis(5)), 0);
    assert_eq!(c.previous_weight(), 0.2);
}
