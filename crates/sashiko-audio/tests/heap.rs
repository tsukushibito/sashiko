//! Keep this allocator measurement isolated from parallel test harness activity.
use sashiko_audio::*;
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_math::Vec3;
#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);
#[test]
fn varying_commands_hrtf_effects_events_and_slot_reuse() {
    let mut graph = MixGraph::default();
    graph.0[2].effects = vec![
        Effect::Reverb(0.2),
        Effect::Delay {
            seconds: 0.1,
            feedback: 0.2,
            wet: 0.3,
        },
    ];
    let (mut c, mut r) = AudioController::with_mix(Default::default(), &graph).unwrap();
    let clip = c
        .register(AudioClip::mono(&[0.1; 240], RATE).unwrap())
        .unwrap();
    let mut output = [[0.; 2]; 256];
    let mut run = |i| {
        let mut emitter = AudioEmitter {
            space: Space::World,
            binaural: true,
            ..Default::default()
        };
        emitter.pose.translation = Vec3::new((i as f32).sin(), 1., 2.);
        let v = c
            .play(
                clip,
                Play {
                    emitter,
                    ..Default::default()
                },
            )
            .unwrap();
        c.gain(v, 0.5, 32).unwrap();
        r.render(&mut output);
        assert_eq!(c.poll_start().unwrap().id, v);
        assert_eq!(c.poll().unwrap().id, v);
    };
    run(0);
    let before = HeapSnapshot::now();
    for i in 1..257 {
        run(i)
    }
    let diff = HeapSnapshot::now().since(before);
    assert!(diff.is_allocation_free(), "{diff:?}");
}
