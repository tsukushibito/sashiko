use sashiko_audio::*;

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
