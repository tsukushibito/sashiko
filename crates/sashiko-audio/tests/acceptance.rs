#![cfg(all(feature = "output", feature = "metrics", not(target_arch = "wasm32")))]
use sashiko_audio::*;
use sashiko_math::Vec3;
use std::{
    fs::File,
    path::PathBuf,
    time::{Duration, Instant},
};
#[test]
#[ignore = "needs a working default output and the exported demo package"]
fn soak() {
    let root = PathBuf::from(
        std::env::var_os("AUDIO_TEST").expect("set AUDIO_TEST to the demo directory"),
    );
    let (mut c, r) = AudioController::new(Default::default()).unwrap();
    let mut output = AudioOutput::new(r);
    let bed = c
        .register(AudioClip::mono(&[0.; 480], RATE).unwrap())
        .unwrap();
    for i in 0..512 {
        let id = if i < 4 {
            let file = ["tone.json", "pulse.json", "pad.json", "bass.json"][i];
            let asset: Asset =
                serde_json::from_reader(File::open(root.join(file)).unwrap()).unwrap();
            let source = File::open(root.join(&asset.file)).unwrap();
            c.register(asset.load(source).unwrap()).unwrap()
        } else {
            bed
        };
        let mut emitter = AudioEmitter {
            space: Space::World,
            binaural: i < 16,
            ..Default::default()
        };
        emitter.pose.translation = Vec3::new(i as f32 % 10. - 5., 0., 1.);
        c.play(
            id,
            Play {
                owner: i as u64,
                gain: 0.00001,
                emitter,
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    }
    output.connect(None).unwrap();
    let start = Instant::now();
    let seconds = std::env::var("AUDIO_SECONDS").map_or(600, |s| s.parse::<u64>().unwrap());
    while start.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(100));
        assert!(!output.disconnected());
        if start.elapsed().as_millis() % 60000 < 100 {
            eprintln!("{:?}", c.stats())
        }
    }
    let stats = c.stats();
    let report = c.report();
    eprintln!(
        "{:?} peak_ns={} callbacks={} total_ns={} late={} latency_frames={}",
        stats,
        report["max_callback_ns"],
        report["callbacks"],
        report["total_callback_ns"],
        report["late"],
        output.latency_frames()
    );
    assert_eq!(
        (stats.active, stats.physical, stats.underruns),
        (512, 64, 0)
    );
    assert!(stats.clock > seconds * RATE as u64 * 95 / 100);
    output.close().unwrap();
    output.connect(None).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    assert!(c.clock() > stats.clock);
    output.close().unwrap();
}
