use sashiko_audio::{AudioClip, AudioController, AudioError, Play, RATE};

#[test]
fn reload_keeps_the_old_generation_until_completion() {
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
    let clip = || AudioClip::mono(&[0.25; 64], RATE).unwrap();
    let old = c.publish("voice".into(), 1, "a".into(), clip()).unwrap();
    c.play(old, Play::default()).unwrap();
    assert_eq!(c.unload(old), Err(AudioError::InUse));
    assert_eq!(c.published_clip("voice"), Some(old));
    let new = c.publish("voice".into(), 2, "b".into(), clip()).unwrap();
    c.collect_retired().unwrap();
    assert_eq!(c.unload(old), Err(AudioError::InUse));
    assert_eq!(c.published_clip("voice"), Some(new));
    r.render(&mut [[0.; 2]; 128]);
    c.collect_retired().unwrap();
    assert_eq!(c.unload(old), Err(AudioError::InUse));
    c.poll().unwrap();
    c.collect_retired().unwrap();
    assert_eq!(c.unload(old), Err(AudioError::StaleClip));
    c.unpublish("voice");
    assert_eq!(c.published_clip("voice"), None);
    c.collect_retired().unwrap();
    assert_eq!(c.stats().bytes, 0);
}
