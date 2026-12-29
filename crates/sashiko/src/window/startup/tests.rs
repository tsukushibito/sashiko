use super::*;

#[test]
fn intro_expires_before_ready_and_can_be_omitted() {
    let s = Shared::new(true);
    assert!(!s.intro_done(Duration::from_millis(2799)));
    assert!(s.intro_done(crate::intro::DURATION));
    assert!(!s.playing.load(Relaxed));
    s.skip.store(true, Relaxed);
    assert!(s.intro_done(Duration::ZERO));
    assert!(Shared::new(false).intro_done(Duration::ZERO));
}

#[test]
fn sound_matches_the_animation() {
    let clip = sound::clip().unwrap();
    assert_eq!(
        Duration::from_secs_f64(clip.frames() as f64 / f64::from(sashiko_audio::RATE)),
        crate::intro::DURATION
    );
    assert!(
        clip.resident_pcm()
            .unwrap()
            .iter()
            .flatten()
            .any(|x| x.abs() > 0.1)
    );
}

#[test]
fn skip_cannot_leak_into_gameplay() {
    for key in [KeyCode::Escape, KeyCode::Enter, KeyCode::Space] {
        let mut ui = Ui {
            shared: Arc::new(Shared::new(true)),
            skippable: true,
            held: [false; 3],
        };
        let key = PhysicalKey::Code(key);
        assert!(ui.consume_skip(key, ElementState::Pressed));
        assert!(ui.shared.skip.load(Relaxed));
        ui.shared.playing.store(true, Relaxed);
        assert!(ui.consume_skip(key, ElementState::Pressed));
        assert!(ui.consume_skip(key, ElementState::Released));
        assert!(!ui.consume_skip(key, ElementState::Pressed));
    }
}

#[test]
fn loading_forwards_only_resize_and_close() {
    let shared = Arc::new(Shared::new(true));
    let mut ui = Ui {
        shared: shared.clone(),
        skippable: true,
        held: [false; 3],
    };
    ui.mouse_motion([1., 2.]);
    ui.window_input(&WindowEvent::Focused(true));
    for x in [0, 640] {
        ui.window_input(&WindowEvent::Resized(PhysicalSize::new(x, 360)));
    }
    let mut q = shared.pending.lock().unwrap();
    assert_eq!(q.len(), 1);
    assert!(
        matches!(q.pop_front(), Some(Input::Event(WindowEvent::Resized(size))) if size.width==640)
    );
    drop(q);
    shared.playing.store(true, Relaxed);
    ui.mouse_motion([1., 2.]);
    ui.mouse_motion([3., 4.]);
    assert!(matches!(
        shared.pending.lock().unwrap().pop_front(),
        Some(Input::Motion([4., 6.]))
    ));
    for _ in 0..=CAPACITY {
        ui.window_input(&WindowEvent::Focused(true));
    }
    ui.window_input(&WindowEvent::CloseRequested);
    assert!(shared.closed.load(Relaxed));
    let q = shared.pending.lock().unwrap();
    assert_eq!(q.len(), 3);
    assert!(matches!(
        q.front(),
        Some(Input::Event(WindowEvent::Focused(false)))
    ));
}
