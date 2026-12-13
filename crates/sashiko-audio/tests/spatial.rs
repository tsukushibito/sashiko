use sashiko_audio::*;
use sashiko_math::Vec3;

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
