use sashiko_audio::*;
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
