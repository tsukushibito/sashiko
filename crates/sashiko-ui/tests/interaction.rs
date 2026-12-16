use sashiko_ui::widgets::{Axis, Element, Input, Screen, ViewError};

fn items(first: u64, second: u64) -> [Element<u64>; 3] {
    [
        Element::panel(0, None, [80., 40.], Axis::Column, [0.; 4]),
        Element::button(first, 0, [80., 20.], first, true),
        Element::button(second, 0, [80., 20.], second, true),
    ]
}

#[test]
fn keyed_focus_follows_the_stack_and_bad_updates_are_atomic() {
    let mut screen = Screen::with_capacity(3, 3);
    screen.update(&items(8, 9), [80., 40.]).unwrap();
    screen.input(Input::FocusNext);
    screen.update(&items(9, 8), [80., 40.]).unwrap();
    assert_eq!(screen.focused(), Some(2));
    screen.input(Input::Press([8., 30.]));
    let frame = screen.paint().draws().to_vec();
    let mut too_many = items(9, 8).to_vec();
    too_many.push(Element::button(10, 0, [80., 20.], 10, true));
    assert_eq!(
        screen.update(&too_many, [80., 60.]),
        Err(ViewError::Nodes { required: 4 })
    );
    assert_eq!(
        screen.update(&items(9, 9), [80., 40.]),
        Err(ViewError::DuplicateKey)
    );
    assert_eq!(screen.paint().draws(), frame);
    assert_eq!(screen.input(Input::Release([8., 30.])).action, Some(8));
    assert_eq!(screen.input(Input::Activate).action, Some(8));
}

#[test]
fn modal_transition_cancels_capture_and_blocks_the_next_event() {
    let mut screen = Screen::with_capacity(3, 3);
    screen.update(&items(8, 9), [80., 40.]).unwrap();
    screen.input(Input::Press([4., 8.]));
    screen.set_modal(Some(2)).unwrap();
    let release = screen.input(Input::Release([4., 8.]));
    assert!(release.consumed);
    assert_eq!(release.action, None);
    assert_eq!(screen.input(Input::Activate).action, Some(9));
    screen.set_modal(None).unwrap();
    assert_eq!(screen.input(Input::Activate).action, Some(8));
}

#[test]
fn disabled_and_clipped_controls_do_not_activate() {
    let mut elements = items(8, 9);
    elements[1] = Element::button(8, 0, [80., 20.], 8, false);
    let mut screen = Screen::with_capacity(3, 3);
    screen.update(&elements, [40., 40.]).unwrap();
    for point in [[8., 8.], [70., 30.]] {
        screen.input(Input::Press(point));
        assert_eq!(screen.input(Input::Release(point)).action, None);
    }
    screen.input(Input::Press([8., 30.]));
    assert_eq!(screen.input(Input::Release([8., 30.])).action, Some(9));
}
