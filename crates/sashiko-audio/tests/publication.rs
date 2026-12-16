use sashiko_audio::{AudioClip, AudioConfig, AudioController, AudioError, Play, RATE};

fn clip() -> AudioClip {
    AudioClip::mono(&[0.25; 64], RATE).unwrap()
}

#[test]
fn reload_keeps_the_old_generation_until_completion() {
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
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

#[test]
fn publications_follow_controller_and_slot_lifetime() {
    let (mut a, _renderer_a) = AudioController::new(Default::default()).unwrap();
    let (mut b, _renderer_b) = AudioController::new(Default::default()).unwrap();
    let publish =
        |c: &mut AudioController| c.publish("voice".into(), 1, "a".into(), clip()).unwrap();
    let first = publish(&mut a);
    let other = publish(&mut b);
    assert_eq!(a.unload(other), Err(AudioError::StaleClip));
    assert_eq!(b.published_clip("voice"), Some(other));
    a.unload(first).unwrap();
    assert_eq!(a.published_clip("voice"), None);
    let next = publish(&mut a);
    assert_ne!(first, next);
    a.unpublish("voice");
    a.unload(next).unwrap();
    let reused = a.register(clip()).unwrap();
    a.collect_retired().unwrap();
    a.unload(reused).unwrap();
    assert_eq!(a.stats().bytes, 0);
}

#[test]
fn rejected_replacements_keep_the_published_clip_and_budget() {
    let config = AudioConfig {
        memory_bytes: clip().bytes(),
        ..Default::default()
    };
    let (mut c, _renderer) = AudioController::new(config).unwrap();
    let mut publish =
        |generation, digest: &str| c.publish("voice".into(), generation, digest.into(), clip());
    let first = publish(2, "a").unwrap();
    assert_eq!(publish(2, "a"), Ok(first));
    assert_eq!(publish(1, "a"), Err(AudioError::StaleClip));
    assert_eq!(publish(2, "b"), Err(AudioError::StaleClip));
    assert_eq!(publish(3, "b"), Err(AudioError::MemoryLimit));
    c.collect_retired().unwrap();
    assert_eq!(c.published_clip("voice"), Some(first));
    assert_eq!(c.stats().bytes, config.memory_bytes);
}
