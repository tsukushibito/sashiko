use super::*;
use std::time::Duration;

#[test]
fn aggregates_retries_and_excludes_holes() {
    let start = Instant::now();
    let session = Session::start(1, start).unwrap();
    assert!(Session::start(1, start).is_err());
    let at = |n| start + Duration::from_micros(n);
    interval("present", at(1), at(4));
    interval("present", at(9), at(10));
    count("retry", 1);
    count("retry", 2);
    presented(at(11), Duration::from_micros(11));
    let report = session.finish();
    let span = report.frames[0].spans[0];
    assert_eq!(
        (span.start, span.end, span.elapsed, span.calls),
        (1000, 10000, 4000, 2)
    );
    assert_eq!(report.frames[0].counters, [("retry", 3)]);
    assert_eq!(report.completed, 1);
    assert!(!report.overflow);
}
#[test]
fn cancellation_and_capacity() {
    let start = Instant::now();
    drop(Session::start(1, start).unwrap());
    assert!(Session::start(0, start).is_err());
    let s = Session::start(1, start).unwrap();
    presented(start, Duration::ZERO);
    presented(start, Duration::ZERO);
    assert!(s.finish().overflow);
}

#[cfg(all(windows, feature = "presentation", sashiko_gpu_backend))]
#[test]
fn retries_and_late_delivery_preserve_draw_identity() {
    let start = Instant::now();
    let s = Session::start(2, start).unwrap();
    submitted(FrameId::new(1, 5), 20);
    outcome("discarded");
    submitted(FrameId::new(1, 6), 21);
    let first = presenting(tag);
    assert_eq!(first, Some((1, 21)));
    assert_eq!(tag(), None);
    assert_eq!(presenting(tag), first);
    outcome("presented");
    presented(start, Duration::ZERO);
    submitted(FrameId::new(1, 7), 22);
    assert_eq!(presenting(tag), Some((2, 22)));
    let mut sample = PresentationMetrics {
        trace: Some((1, 19)),
        cpu_acquire: Duration::ZERO,
        cpu_prepare: Duration::ZERO,
        cpu_record: Duration::ZERO,
        cpu_submit: Duration::ZERO,
        cpu_present: Duration::ZERO,
        cpu_retire: Duration::ZERO,
        gpu: super::super::GpuTiming::NotReady,
    };
    assert!(!delivered(sample));
    sample.trace = first;
    assert!(delivered(sample));
    outcome("presented");
    presented(start, Duration::ZERO);
    let report = s.finish();
    assert!(!report.overflow);
    assert_eq!(report.draws[0].outcome, "discarded");
    assert_eq!(report.draws[1].frame, 1);
    assert!(report.draws[1].presentation.is_some());
    assert_eq!(report.draws[2].frame, 2);
    assert!(report.draws[2].presentation.is_none());
}
#[test]
fn delayed_counter_tracks_the_issuing_frame_and_session() {
    let now = std::time::Instant::now();
    let first = super::Session::start(2, now).unwrap();
    let row = super::FrameCounters::current().unwrap();
    super::presented(now, std::time::Duration::ZERO);
    row.count("transfer", 2);
    super::presented(now, std::time::Duration::ZERO);
    row.count("transfer", 3);
    let report = first.finish();
    assert_eq!(report.frames[0].counters, [("transfer", 5)]);
    assert!(report.frames[1].counters.is_empty());
    let next = super::Session::start(2, now).unwrap();
    row.count("transfer", 4);
    assert!(next.finish().frames[0].counters.is_empty());
}
