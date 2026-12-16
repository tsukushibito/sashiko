use sashiko_ui::{
    Rect,
    widgets::{Axis, Element, Grid, GridTrack, Input, LayoutStyle, Length, Screen, ViewError},
};
use std::sync::Arc;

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
fn equal_keys_under_different_parents_follow_their_own_subtrees() {
    let view = [80., 40.];
    let groups = |left, right| {
        [
            Element::panel(0, None, view, Axis::Row, [0.; 4]),
            Element::panel(left, Some(0), [40.; 2], Axis::Column, [0.; 4]),
            Element::button(1, 1, [40.; 2], left, true),
            Element::panel(right, Some(0), [40.; 2], Axis::Column, [0.; 4]),
            Element::button(1, 3, [40.; 2], right, true),
        ]
    };
    let mut screen = Screen::with_capacity(5, 5);
    screen.update(&groups(8, 9), view).unwrap();
    screen.input(Input::Press([4.; 2]));
    let path = screen.focus_path().unwrap();
    screen.update(&groups(9, 8), view).unwrap();
    assert_eq!(screen.focused(), Some(4));
    assert_eq!(screen.input(Input::Release([45., 4.])).action, Some(8));
    screen.input(Input::FocusNext);
    assert!(screen.restore_focus(&path));
    screen.set_modal(Some(1)).unwrap();
    screen.update(&groups(8, 9), view).unwrap();
    assert_eq!(screen.action_at([4.; 2]), None);
    assert_eq!(screen.input(Input::Activate).action, Some(9));
    screen.set_modal(None).unwrap();
    assert_eq!(screen.focused_action(), Some(8));

    screen.input(Input::Press([4.; 2]));
    screen.update(&groups(10, 9), view).unwrap();
    assert_eq!(screen.focused(), None);
    assert!(!screen.restore_focus(&path));
    assert_eq!(screen.input(Input::Release([4.; 2])).action, None);
}

#[test]
fn shared_layout_styles_position_controls_and_reject_bad_replacements() {
    let view = [120., 80.];
    let mut elements = items(8, 9);
    elements[0].size = view;
    let grid = |gap| {
        Arc::new(LayoutStyle {
            grid: Some(Grid {
                columns: vec![GridTrack::Pixels(35.), GridTrack::Fraction(1.)],
                rows: vec![GridTrack::Fraction(1.)],
            }),
            padding: [10., 5., 10., 5.],
            gap: [gap, 0.],
            ..Default::default()
        })
    };
    elements[0].style = Some(grid(5.));
    let fill = Arc::new(LayoutStyle {
        size: Some([Length::Percent(1.); 2]),
        ..Default::default()
    });
    elements[1].style = Some(fill.clone());
    elements[2].style = Some(fill);
    let mut screen = Screen::with_capacity(3, 3);
    screen.update(&elements, view).unwrap();
    assert_eq!(screen.bounds(1), Some(Rect::xywh(10., 5., 35., 70.)));
    assert_eq!(screen.bounds(2), Some(Rect::xywh(50., 5., 60., 70.)));
    let old_bounds = screen.paint().draws()[2].bounds;
    screen.input(Input::Press([52., 6.]));
    elements[0].style = Some(grid(f32::NAN));
    assert_eq!(screen.update(&elements, view), Err(ViewError::InvalidSize));
    assert_eq!(screen.paint().draws()[2].bounds, old_bounds);
    assert_eq!(screen.input(Input::Release([52., 6.])).action, Some(9));

    elements[0].style = None;
    elements[2].style = Some(Arc::new(LayoutStyle {
        size: Some([Length::Auto, Length::Pixels(10.)]),
        aspect_ratio: Some(2.),
        inset: Some([
            Length::Auto,
            Length::Auto,
            Length::Pixels(5.),
            Length::Pixels(4.),
        ]),
        ..Default::default()
    }));
    screen.update(&elements, view).unwrap();
    assert_eq!(screen.bounds(2), Some(Rect::xywh(95., 66., 20., 10.)));
    assert_eq!(
        screen.paint().draws()[2].bounds,
        Rect::xywh(95., 66., 20., 10.)
    );
    assert_eq!(screen.action_at([100., 70.]), Some(9));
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
