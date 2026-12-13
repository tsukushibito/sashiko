use sashiko_audio::*;
fn render(effects: Vec<Effect>, input: &[f32]) -> Vec<Frame> {
    let mut graph = MixGraph::default();
    graph.0[2].effects = effects;
    let (mut c, mut r) = AudioController::with_mix(Default::default(), &graph).unwrap();
    let id = c.register(AudioClip::mono(input, RATE).unwrap()).unwrap();
    c.play(
        id,
        Play {
            bus: BusId::GAMEPLAY,
            ..Play::default()
        },
    )
    .unwrap();
    let mut out = vec![[0.; 2]; input.len()];
    r.render(&mut out);
    out
}
#[test]
fn rejects_cycles_before_rendering() {
    let mut graph = MixGraph::default();
    graph.0[2].sends.push((BusId::GAMEPLAY, 1.));
    assert!(matches!(
        AudioController::with_mix(Default::default(), &graph),
        Err(AudioError::Invalid)
    ));
}
#[test]
fn signal_and_tails() {
    let mut impulse = [0.; 4096];
    impulse[0] = 1.;
    let echo = render(
        vec![Effect::Delay {
            seconds: 0.01,
            feedback: 0.5,
            wet: 1.,
        }],
        &impulse,
    );
    assert_eq!(echo[480], [1.; 2]);
    assert_eq!(echo[960], [0.5; 2]);
    let room = render(vec![Effect::Reverb(0.8)], &impulse);
    assert!(room[1000..].iter().any(|x| x[0] != 0.));
    let dc = render(vec![Effect::HighPass(2000.)], &[1.; 128]);
    assert!(dc[127][0].abs() < 0.001);
    let hf = render(vec![Effect::LowPass(500.)], &[1., -1.].repeat(256));
    assert!(hf[511][0].abs() < 0.1);
    let limited = render(
        vec![
            Effect::Eq { hz: 500., db: 4. },
            Effect::Compressor {
                threshold: 0.4,
                ratio: 2.,
            },
            Effect::Limiter(0.5),
        ],
        &[1.; 200],
    );
    assert_eq!(limited[1][0], 0.5);
}
#[test]
fn side_chain_and_solo() {
    let mut graph = MixGraph::default();
    graph.0[1].effects.push(Effect::Duck {
        source: BusId::VOICE,
        amount: 1.,
    });
    let (mut c, mut r) = AudioController::with_mix(Default::default(), &graph).unwrap();
    let clip = c
        .register(AudioClip::mono(&[0.5; 8192], RATE).unwrap())
        .unwrap();
    for (bus, pan) in [(BusId::VOICE, -1.), (BusId::MUSIC, 1.)] {
        c.play(
            clip,
            Play {
                bus,
                pan,
                ..Play::default()
            },
        )
        .unwrap();
    }
    let mut out = [[0.; 2]; 2048];
    r.render(&mut out);
    assert!(out[2047][1] < 0.01);
    let mut levels = vec![Level::default(); 8];
    levels[1].solo = true;
    c.snapshot(&MixSnapshot(levels), 16).unwrap();
    r.render(&mut out);
    assert_eq!(out[2047][0], 0.);
}
