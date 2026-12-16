use sashiko_ui::{ImageId, widgets::*};
use std::sync::Arc;

#[test]
fn a_captured_slider_uses_local_width_and_stops_after_cancel() {
    let mut items = [
        Element::panel(0, None, [100., 20.], Axis::Row, [0.; 4]),
        Element::leaf(
            1,
            0,
            [100., 20.],
            Widget::Control(ValueControl {
                kind: ControlKind::Slider,
                actions: Arc::new([0, 1, 2, 3, 4]),
                selected: 1,
                enabled: true,
            }),
        ),
    ];
    let mut screen = Screen::with_capacity(2, 3);
    screen.update(&items, [100., 20.]).unwrap();
    assert_eq!(screen.input(Input::Press([50., 4.])).action, Some(2));
    assert_eq!(screen.input(Input::Move([120., 4.])).action, Some(4));
    screen.input(Input::Cancel);
    assert_eq!(screen.input(Input::Move([0., 4.])).action, None);
    assert_eq!(screen.input(Input::Adjust(-1)).action, Some(0));

    screen.input(Input::Press([50., 4.]));
    let Widget::Control(control) = &mut items[1].widget else {
        unreachable!()
    };
    control.kind = ControlKind::Select;
    screen.update(&items, [100., 20.]).unwrap();
    assert_eq!(screen.focused(), None);
    assert_eq!(screen.input(Input::Release([50., 4.])).action, None);
}

#[test]
fn nine_slice_collapses_its_center_on_a_small_target() {
    let slice = NineSlice {
        regions: std::array::from_fn(|i| ImageId::Asset(i as u64)),
        borders: [4.; 4],
    };
    let items = [
        Element::<()>::panel(0, None, [6.; 2], Axis::Row, [0.; 4]),
        Element::leaf(1, 0, [6.; 2], Widget::NineSlice(Arc::new(slice))),
    ];
    let mut small = Screen::with_capacity(2, 9);
    small.update(&items[..1], [6.; 2]).unwrap();
    assert_eq!(
        small.update(&items, [6.; 2]),
        Err(ViewError::Draws { required: 10 })
    );
    assert_eq!(small.paint().draws().len(), 1);
    let mut screen = Screen::with_capacity(2, 10);
    screen.update(&items, [6.; 2]).unwrap();
    let draws = screen.paint().draws();
    assert_eq!(draws.len(), 5);
    assert_eq!(draws[1].bounds.max, [3.; 2]);
    assert_eq!(draws[4].bounds.min, [3.; 2]);
}
