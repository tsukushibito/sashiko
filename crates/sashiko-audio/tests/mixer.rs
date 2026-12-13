use sashiko_audio::*;
fn init(voices: usize) -> (AudioController, AudioRenderer, ClipId) {
    let (mut c, r) = AudioController::new(AudioConfig {
        voices,
        logical: 4,
        ..Default::default()
    })
    .unwrap();
    let id = c
        .register(AudioClip::mono(&[0.5; 64], RATE).unwrap())
        .unwrap();
    (c, r, id)
}
#[test]
fn priority_virtual_time_and_ownership() {
    let (mut c, mut r, id) = init(1);
    let bg = c
        .play(
            id,
            Play {
                owner: 1,
                bus: BusId::MUSIC,
                priority: 255,
                looping: true,
                pan: -1.,
                ..Play::default()
            },
        )
        .unwrap();
    let warn = c
        .play(
            id,
            Play {
                owner: 2,
                bus: BusId::WARNING,
                pan: 1.,
                ..Play::default()
            },
        )
        .unwrap();
    let mut buf = [[0.; 2]; 64];
    r.render(&mut buf);
    assert_eq!(buf[0], [0., 0.5]);
    assert_eq!(c.poll().unwrap().id, warn);
    assert_eq!(c.stop(warn, 0), Err(AudioError::StaleVoice));
    c.stop_owner(1, 0).unwrap();
    r.render(&mut buf);
    assert_eq!(c.poll().unwrap().id, bg);
    c.unload(id).unwrap();
    assert_eq!(c.play(id, Play::default()), Err(AudioError::StaleClip));
}
#[test]
fn scheduled_stop_releases_even_a_paused_or_future_voice() {
    let (mut c, mut r, id) = init(2);
    let paused = c.play(id, Default::default()).unwrap();
    let future = c
        .play(
            id,
            Play {
                at: 36,
                ..Default::default()
            },
        )
        .unwrap();
    c.pause(paused, true).unwrap();
    c.stop_at(paused, 15, 128).unwrap();
    c.stop_at(future, 15, 128).unwrap();
    let mut buf = [[1.; 2]; 100];
    r.render(&mut buf);
    assert_eq!(buf, [[0.; 2]; 100]);
    assert!(c.poll_start().is_none());
    for _ in 0..2 {
        let e = c.poll().unwrap();
        assert_eq!((e.frame, e.reason), (15, End::Stopped));
    }
}
#[test]
fn queue_pressure_and_reused_slot() {
    let (mut c, mut r) = AudioController::new(AudioConfig {
        commands: 1,
        logical: 1,
        voices: 1,
        ..Default::default()
    })
    .unwrap();
    let id = c
        .register(AudioClip::mono(&[0.1; 10], RATE).unwrap())
        .unwrap();
    let v = c.play(id, Play::default()).unwrap();
    assert_eq!(c.pause(v, true), Err(AudioError::QueueFull));
    assert_eq!(c.gain(v, 0.5, 0), Err(AudioError::QueueFull));
    assert_eq!(c.voices().next().unwrap().2.gain, 1.);
    let mut first = [[0.; 2]; 1];
    r.render(&mut first);
    assert_eq!(c.gain(v, f32::NAN, 0), Err(AudioError::Invalid));
    c.gain(v, 0.5, 0).unwrap();
    assert_eq!(c.voices().next().unwrap().2.gain, 0.5);
    let mut rest = [[0.; 2]; 9];
    r.render(&mut rest);
    assert_eq!(rest[0][0], first[0][0] * 0.5);
    assert_eq!(c.poll().unwrap().reason, End::Finished);
    let w = c.play(id, Play::default()).unwrap();
    assert_ne!(v, w);
    assert_eq!(c.seek(v, 0), Err(AudioError::StaleVoice));
}
#[test]
fn pause_seek_and_schedule() {
    let (mut c, mut r, id) = init(2);
    let v = c
        .play(
            id,
            Play {
                at: 4,
                limit: 1,
                ..Play::default()
            },
        )
        .unwrap();
    assert_eq!(
        c.play(
            id,
            Play {
                limit: 1,
                ..Play::default()
            }
        ),
        Err(AudioError::Throttled)
    );
    let mut buf = [[0.; 2]; 8];
    r.render(&mut buf);
    assert_eq!(buf[3], [0.; 2]);
    assert_eq!(buf[4], [0.5; 2]);
    c.pause(v, true).unwrap();
    r.render(&mut buf);
    assert_eq!(c.position(v).unwrap(), 4);
    c.seek(v, 60).unwrap();
    c.pause(v, false).unwrap();
    r.render(&mut buf);
    assert_eq!(buf[4], [0.; 2]);
    assert_eq!(c.poll().unwrap().id, v);
}
