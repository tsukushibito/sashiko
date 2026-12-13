use sashiko_audio::*;
use sashiko_math::Vec3;
#[test]
fn beat_and_layer_crossfade_are_buffer_independent() {
    let t = MusicTransport::new(15, 120000, 4).unwrap();
    assert_eq!(t.boundary(16, false), 24015);
    assert_eq!(t.boundary(24016, true), 96015);
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
    let a = c
        .register(AudioClip::mono(&[0.5; 16], RATE).unwrap())
        .unwrap();
    let b = c
        .register(AudioClip::mono(&[-0.5; 16], RATE).unwrap())
        .unwrap();
    let p = Play {
        looping: true,
        ..Default::default()
    };
    let old = c.play(a, p).unwrap();
    let new = c
        .crossfade(
            old,
            b,
            Play {
                at: t.marker(1, 0),
                ..p
            },
            4,
        )
        .unwrap();
    let mut out = vec![[0.; 2]; 24080];
    for chunk in out.chunks_mut(173) {
        r.render(chunk)
    }
    assert_eq!(out[24014], [0.5; 2]);
    assert_eq!(out[24017], [0.; 2]);
    assert_eq!(out[24019], [-0.5; 2]);
    c.poll_start().unwrap();
    let start = c.poll_start().unwrap();
    assert_eq!((start.id, start.frame), (new, 24015));
    assert_eq!(c.poll().unwrap().frame, 24019);
}
#[test]
fn hrtf_mirrors_the_impulse_and_preserves_interaural_delay() {
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
    let mut source = [0.; 256];
    source[0] = 1.;
    let id = c.register(AudioClip::mono(&source, RATE).unwrap()).unwrap();
    let mut impulse = |x| {
        let mut emitter = AudioEmitter {
            space: Space::World,
            binaural: true,
            ..Default::default()
        };
        emitter.pose.translation = Vec3::new(x, 0., 0.);
        c.play(
            id,
            Play {
                emitter,
                ..Default::default()
            },
        )
        .unwrap();
        let mut buf = [[0.; 2]; 256];
        r.render(&mut buf);
        buf
    };
    let left = impulse(-1.);
    let right = impulse(1.);
    for (l, r) in left.iter().zip(&right) {
        assert_eq!(l[0], r[1]);
        assert_eq!(l[1], r[0]);
    }
    let peak = |ch: usize| {
        right
            .iter()
            .enumerate()
            .max_by(|a, b| a.1[ch].abs().total_cmp(&b.1[ch].abs()))
            .unwrap()
            .0
    };
    assert!(peak(1) < peak(0));
}
#[test]
fn reload_keeps_the_old_generation_until_completion() {
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
    let mut lib = AudioLibrary::default();
    let clip = || AudioClip::mono(&[0.25; 64], RATE).unwrap();
    let old = lib
        .publish(&mut c, "voice".into(), 1, "a".into(), clip())
        .unwrap();
    c.play(old, Play::default()).unwrap();
    let new = lib
        .publish(&mut c, "voice".into(), 2, "b".into(), clip())
        .unwrap();
    lib.collect(&mut c);
    assert_eq!(c.unload(old), Err(AudioError::InUse));
    assert_eq!(lib.get("voice"), Some(new));
    r.render(&mut [[0.; 2]; 128]);
    c.poll().unwrap();
    lib.collect(&mut c);
    assert_eq!(c.unload(old), Err(AudioError::StaleClip));
}
