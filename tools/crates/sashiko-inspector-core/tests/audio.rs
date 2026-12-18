#![cfg(feature = "audio")]
use sashiko_audio::{AudioClip, AudioController, Play, RATE};
use sashiko_inspector_core::audio::report;

#[test]
fn mixer_report_preserves_device_counters_and_voice_controls() {
    let (mut control, mut renderer) = AudioController::new(Default::default()).unwrap();
    let clip = control
        .register(AudioClip::mono(&[0.25; 512], RATE).unwrap())
        .unwrap();
    let voice = control
        .play(
            clip,
            Play {
                owner: 19,
                pan: 0.5,
                ..Default::default()
            },
        )
        .unwrap();
    renderer.render(&mut [[0.; 2]; 128]);
    let metrics = control.metrics();
    let value = report(&control);
    assert_eq!(value["voices"][0]["owner"], 19);
    assert_eq!(value["voices"][0]["pan"], 0.5);
    assert_eq!(
        value["voices"][0]["frame"],
        control.position(voice).unwrap()
    );
    assert_eq!(value["peaks"].as_array().unwrap().len(), metrics.buses);
    assert_eq!(value["commands_free"], metrics.commands_free);
    assert_eq!(value["callbacks"], 0);
    assert_eq!(value["stats"]["clock"], control.clock());
}
