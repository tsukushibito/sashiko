use sashiko_audio::*;
use sashiko_math::Vec3;
#[test]
fn motion_and_subtitles_follow_the_committed_tick() {
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
    let clip = c
        .register(AudioClip::mono(&[0.5; 1024], RATE).unwrap())
        .unwrap();
    let mut tick = TickClock::new(0, 60.try_into().unwrap());
    assert_eq!(tick.commit(1), Some(800));
    assert_eq!(tick.commit(1), None);
    let mut e = AudioEmitter {
        space: Space::World,
        ..Default::default()
    };
    e.pose.translation = Vec3::X;
    let mut cue = SoundCue::new(
        vec![
            Take {
                clip,
                locale: "ja".into(),
                subtitle: 42,
            },
            Take {
                clip,
                locale: "".into(),
                subtitle: 3,
            },
        ],
        25,
    )
    .unwrap();
    let id = cue
        .trigger(
            &mut c,
            "ja",
            Play {
                emitter: e,
                at: 800,
                ..Default::default()
            },
        )
        .unwrap();
    let mut samples = [[0.; 2]; 801];
    r.render(&mut samples);
    let start = c.poll_start().unwrap();
    assert_eq!(start.subtitle, 42);
    assert_eq!(start.frame, 800);
    assert_eq!(samples[800], [0., 0.4]);
    e.pose.translation = Vec3::new(-4., 0., 0.);
    c.emitter(id, e).unwrap();
    r.render(&mut samples[..1]);
    assert_eq!(samples[0], [0.25, 0.]);
    c.pause_game(true).unwrap();
    r.render(&mut samples[..1]);
    assert_eq!(samples[0], [0., 0.]);
    assert_eq!(c.position(id).unwrap(), 2);
}
