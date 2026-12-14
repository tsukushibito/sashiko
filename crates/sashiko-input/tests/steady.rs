use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_input::{DeviceInput, PadState, PointerPhase, Wheel, key, pad};
use sashiko_math::Vec2;
use std::{alloc::System, hint::black_box};

#[global_allocator]
static ALLOCATOR: CountingAllocator<System> = CountingAllocator::new(System);

// A single test in its own process so other tests cannot pollute global counts.
#[test]
fn changing_inputs_within_prepared_capacity_do_not_touch_the_heap() {
    let mut dev = DeviceInput::new(&[(key::W, 1), (pad::SOUTH, 2)]);
    let start = HeapSnapshot::now();
    for i in 0..4096 {
        let p = Vec2::new(i as f32, 0.5);
        dev.gamepad(Some(PadState {
            buttons: i % 2,
            left: p,
            ..Default::default()
        }));
        dev.button(key::W, i % 3 == 0);
        dev.mouse(PointerPhase::Move(p));
        dev.mouse_motion(p);
        dev.scroll(Wheel {
            pixels: p,
            ..Wheel::default()
        });
        black_box((dev.left_stick(), dev.cursor(), dev.wheel(), dev.motion()));
        dev.sample(|d| {
            let m = d.actions();
            black_box((m.presses(), m.held(1), m.released(2)));
        });
    }
    let delta = HeapSnapshot::now().since(start);
    assert!(delta.is_allocation_free(), "{delta:?}");

    #[cfg(feature = "automation")]
    {
        use sashiko_input::automation::{Event, VirtualInput};
        let mut machine = VirtualInput::new(dev, 60.try_into().unwrap(), 4096);
        machine.record().unwrap();
        let start = HeapSnapshot::now();
        for tick in 1..=4096 {
            machine
                .schedule(
                    tick,
                    Event::Action {
                        action: 1,
                        down: tick % 2 == 0,
                    },
                )
                .unwrap();
            black_box(machine.advance(|d| d.actions().held(1)));
        }
        let tape = machine.stop().unwrap();
        machine.replay(&tape).unwrap();
        for _ in 0..4096 {
            black_box(machine.advance(|d| d.actions().held(1)));
        }
        let delta = HeapSnapshot::now().since(start);
        assert!(delta.is_allocation_free(), "{delta:?}");
    }
}
