#![cfg(feature = "automation")]
use sashiko_input::{
    Button, DeviceInput, PadState,
    automation::{Event::*, InputError, VirtualInput},
    key, pad,
};
use sashiko_math::Vec2;

fn controller(capacity: usize) -> VirtualInput<u8> {
    VirtualInput::new(
        DeviceInput::new(&[
            (key::W, 1),
            (key::W, 2),
            (pad::SOUTH, 1),
            (Button::Mouse(0), 3),
        ]),
        60.try_into().unwrap(),
        capacity,
    )
}

#[test]
fn record_and_replay_preserve_order_idle_ticks_and_independent_sources() {
    let mut v = controller(12);
    v.advance(|_| ());
    v.record().unwrap();
    let stick = Vec2::new(1., 0.);
    let pad = PadState {
        buttons: 1,
        left: stick,
        ..Default::default()
    };
    for (tick, event) in [
        (5, Gamepad { state: None }),
        (
            2,
            Action {
                action: 1,
                down: true,
            },
        ),
        (
            2,
            Key {
                key: 26,
                down: true,
            },
        ),
        (
            2,
            Mouse {
                button: 0,
                down: true,
            },
        ),
        (
            2,
            Mouse {
                button: 0,
                down: false,
            },
        ),
        (
            3,
            Key {
                key: 26,
                down: false,
            },
        ),
        (3, Gamepad { state: Some(pad) }),
        (
            4,
            Action {
                action: 1,
                down: false,
            },
        ),
        (4, Cursor { position: stick }),
        (4, Motion { delta: stick }),
        (
            4,
            Wheel {
                lines: stick,
                pixels: Vec2::ZERO,
            },
        ),
    ] {
        v.schedule(tick, event).unwrap();
    }
    let sample = |d: &DeviceInput<u8>| {
        let m = d.actions();
        (
            m.presses().to_vec(),
            m.held(1),
            m.released(1),
            m.released(3),
            d.cursor(),
            d.motion(),
            d.wheel().lines,
            d.left_stick(),
        )
    };
    let frames = std::array::from_fn::<_, 5, _>(|_| v.advance(sample));
    assert_eq!(frames[0].0, [1, 2, 3]);
    assert!(frames[0].3);
    assert!(frames[1].0.is_empty() && frames[1].1 && !frames[1].2);
    assert_eq!(
        frames[2],
        (vec![], true, false, false, Some(stick), stick, stick, stick)
    );
    assert!(frames[3].2 && !frames[3].1);
    assert_eq!(frames[4].5, Vec2::ZERO);
    let tape = v.stop().unwrap();
    assert_eq!(tape.ticks, 5);
    v.replay(&tape).unwrap();
    assert_eq!(v.schedule(7, Reset), Err(InputError::Busy));
    assert_eq!(std::array::from_fn(|_| v.advance(sample)), frames);
    assert_eq!(v.playing_until(), None);
    assert_eq!(v.advance(DeviceInput::cursor), None);
}

#[test]
fn rejected_events_and_tapes_leave_valid_input_intact() {
    let mut v = controller(2);
    assert_eq!(v.schedule(0, Reset), Err(InputError::PastTick));
    assert_eq!(
        v.schedule(
            1,
            Action {
                action: 42,
                down: true
            }
        ),
        Err(InputError::UnknownAction)
    );
    assert_eq!(
        v.schedule(
            1,
            Motion {
                delta: Vec2::new(f32::NAN, 0.)
            }
        ),
        Err(InputError::InvalidValue)
    );
    assert_eq!(
        v.schedule(
            1,
            Gamepad {
                state: Some(PadState {
                    triggers: [-1., 0.],
                    ..Default::default()
                })
            }
        ),
        Err(InputError::InvalidValue)
    );
    v.record().unwrap();
    v.schedule(
        1,
        Action {
            action: 1,
            down: true,
        },
    )
    .unwrap();
    v.advance(|d| assert!(d.actions().pressed(1) && !d.actions().pressed(2)));
    v.schedule(
        2,
        Action {
            action: 2,
            down: true,
        },
    )
    .unwrap();
    assert_eq!(v.schedule(3, Reset), Err(InputError::Capacity));
    v.advance(|_| ());
    let mut tape = v.stop().unwrap();
    tape.events.swap(0, 1);
    assert_eq!(v.replay(&tape), Err(InputError::InvalidTape));
    assert!(v.advance(|d| d.actions().held(1) && d.actions().held(2)));
    tape.events.swap(0, 1);
    tape.ticks = u64::MAX;
    assert_eq!(v.replay(&tape), Err(InputError::InvalidTape));
    tape.ticks = 2;
    tape.hz = 30.try_into().unwrap();
    assert_eq!(v.replay(&tape), Err(InputError::InvalidTape));
}

#[test]
fn reset_cancels_future_events_and_is_itself_replayable() {
    let mut v = controller(2);
    v.record().unwrap();
    v.schedule(
        1,
        Key {
            key: 26,
            down: true,
        },
    )
    .unwrap();
    v.schedule(
        2,
        Key {
            key: 26,
            down: true,
        },
    )
    .unwrap();
    let held = |d: &DeviceInput<u8>| d.actions().held(1);
    assert!(v.advance(held));
    v.reset().unwrap();
    assert!(!v.advance(held));
    let tape = v.stop().unwrap();
    v.replay(&tape).unwrap();
    assert!(v.advance(held));
    assert!(!v.advance(held));
}

#[test]
fn chunked_import_never_applies_a_prefix_or_overruns_capacity() {
    let mut v = controller(2);
    v.record().unwrap();
    v.schedule(
        1,
        Action {
            action: 1,
            down: true,
        },
    )
    .unwrap();
    v.schedule(
        2,
        Action {
            action: 1,
            down: false,
        },
    )
    .unwrap();
    v.advance(|_| ());
    v.advance(|_| ());
    let mut first = v.stop().unwrap();
    let whole = first.clone();
    let mut last = whole.clone();
    last.events = first.events.split_off(1);
    let held = |d: &DeviceInput<u8>| d.actions().held(1);
    v.replay_chunk(0, first.clone(), true).unwrap();
    assert_eq!(v.replay_chunk(1, whole, false), Err(InputError::Capacity));
    assert_eq!(
        v.replay_chunk(2, last.clone(), false),
        Err(InputError::InvalidTape)
    );
    assert!(!v.advance(held));
    v.reset().unwrap();
    assert_eq!(
        v.replay_chunk(1, last.clone(), false),
        Err(InputError::InvalidTape)
    );
    v.replay_chunk(0, first, true).unwrap();
    v.replay_chunk(1, last, false).unwrap();
    assert!(v.advance(held));
    assert!(!v.advance(held));
}

#[test]
fn observing_input_sees_only_consumed_events_in_order_and_reset_boundaries() {
    let mut devices = controller(4);
    let key = Key {
        key: 26,
        down: true,
    };
    let up = Key {
        key: 26,
        down: false,
    };
    let mut seen = Vec::new();
    devices.schedule(1, key).unwrap();
    devices.schedule(1, up).unwrap();
    devices.schedule(3, key).unwrap();
    devices.advance_observed(|e| seen.push(e), |_| ());
    assert_eq!(&seen, &[key, up]);
    devices.reset().unwrap();
    devices.advance_observed(|e| seen.push(e), |_| ());
    devices.advance_observed(|e| seen.push(e), |_| ());
    assert_eq!(&seen, &[key, up, Reset]);
}
