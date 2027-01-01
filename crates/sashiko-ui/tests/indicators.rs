use sashiko_ui::{
    Paint, Rect,
    widgets::{Axis, Element, Gauge, Input, ProgressBar, Screen, Spinner, ViewError},
};
use std::time::Duration;

const SIZE: [f32; 2] = [100., 60.];

fn panel() -> Element<u8> {
    Element::panel(0, None, SIZE, Axis::Column, [0.; 4])
}

#[test]
fn readings_change_without_moving_or_stealing_input() {
    let mut gauge = Gauge::new(-10., 20.);
    gauge.min = -20.;
    let mut progress = ProgressBar::new(0.75);
    progress.style.axis = Axis::Column;
    let mut view = [
        panel(),
        Element::gauge(1, 0, [100., 10.], gauge),
        Element::progress_bar(2, 0, [6., 20.], progress),
        Element::button(3, 0, [100., 30.], 7, true),
        Element::spinner(4, 3, [24.; 2], Spinner::new(Duration::ZERO)),
    ];
    let mut screen = Screen::with_capacity(5, 6 + Spinner::DRAWS);
    screen.update(&view, SIZE).unwrap();
    let draws = screen.paint().draws();
    assert_eq!(draws[2].bounds, Rect::xywh(0., 0., 25., 10.));
    assert_eq!(draws[4].bounds, Rect::xywh(0., 15., 6., 15.));
    assert!(!screen.input(Input::Press([5., 5.])).consumed);
    assert_eq!(screen.action_at([2., 17.]), None);
    screen.input(Input::FocusNext);
    assert_eq!(screen.focused(), Some(3));
    screen.input(Input::Press([12., 42.]));
    screen.paint();

    gauge.value = 10.;
    view[1] = Element::gauge(1, 0, [100., 10.], gauge);
    screen.update(&view, SIZE).unwrap();
    assert_eq!(screen.paint().draws()[2].bounds.max[0], 75.);
    progress.fraction = 0.25;
    view[2] = Element::progress_bar(2, 0, [6., 20.], progress);
    screen.update(&view, SIZE).unwrap();
    assert_eq!(screen.paint().draws()[4].bounds.min[1], 25.);
    progress.style.fill = [0.5, 0., 0., 0.5];
    view[2] = Element::progress_bar(2, 0, [6., 20.], progress);
    screen.update(&view, SIZE).unwrap();
    assert_eq!(
        screen.paint().draws()[4].paint,
        Paint::Fill(progress.style.fill)
    );
    assert_eq!(screen.input(Input::Release([12., 42.])).action, Some(7));
}

#[test]
fn bars_clamp_and_clip_after_measuring_the_full_range() {
    let mut screen = Screen::with_capacity(3, 5);
    let mut gauge = Gauge::new(0., f32::MAX);
    gauge.min = -f32::MAX;
    let mut view = [
        panel(),
        Element::gauge(1, 0, SIZE, gauge).placed(Rect::xywh(-20., 0., 100., 6.)),
        Element::progress_bar(2, 0, [100., 6.], ProgressBar::new(1.5))
            .placed(Rect::xywh(20., 6., 100., 6.)),
    ];
    screen.update(&view, SIZE).unwrap();
    let draws = screen.paint().draws();
    assert_eq!(draws[2].clip, Some(Rect::xywh(0., 0., 30., 6.)));
    assert_eq!(
        draws[4],
        sashiko_ui::Draw {
            bounds: draws[3].bounds,
            clip: Some(Rect::xywh(20., 6., 80., 6.)),
            paint: Paint::Fill(ProgressBar::new(1.).style.fill),
        }
    );
    view[1] = Element::gauge(1, 0, [100., 6.], Gauge::new(-1., 10.));
    view[2] = Element::progress_bar(2, 0, [100., 6.], ProgressBar::new(0.));
    screen.update(&view, SIZE).unwrap();
    assert_eq!(screen.paint().draws().len(), 3);
}

#[test]
fn spinner_wraps_clockwise_with_a_premultiplied_trail() {
    let mut screen = Screen::with_capacity(2, 1 + Spinner::DRAWS);
    let mut frame = |millis| {
        let mut spinner = Spinner::new(Duration::from_millis(millis));
        spinner.color = [0.25, 0., 0.5, 0.5];
        screen
            .update(&[panel(), Element::spinner(1, 0, SIZE, spinner)], SIZE)
            .unwrap();
        screen.paint().draws()[1..].to_vec()
    };
    let initial = frame(0);
    assert_eq!(initial.len(), Spinner::DRAWS);
    assert_eq!(initial[0].bounds.center()[0], 50.);
    assert_eq!(initial[0].bounds.min[1], 0.);
    assert_eq!(initial[0].paint, Paint::Fill([0.25, 0., 0.5, 0.5]));
    assert_eq!(initial[6].paint, Paint::Fill([0.125, 0., 0.25, 0.25]));
    let quarter = frame(250);
    assert_eq!(quarter[3].bounds.max[0], 80.);
    assert_eq!(quarter[3].paint, initial[0].paint);
    assert_ne!(quarter[0].paint, initial[0].paint);
    assert_eq!(initial, frame(1000));
}

#[test]
fn invalid_values_and_draw_shortage_preserve_the_committed_screen() {
    let mut screen = Screen::with_capacity(2, 3);
    let mut view = [panel(), Element::button(1, 0, SIZE, 9, true)];
    screen.update(&view, SIZE).unwrap();
    screen.input(Input::Press([10., 10.]));
    let before = screen.paint().draws().to_vec();
    for invalid in [
        Element::gauge(1, 0, SIZE, Gauge::new(1., 0.)),
        Element::gauge(1, 0, SIZE, Gauge::new(f32::NAN, 1.)),
        Element::progress_bar(1, 0, SIZE, ProgressBar::new(f32::INFINITY)),
    ] {
        view[1] = invalid;
        assert_eq!(screen.update(&view, SIZE), Err(ViewError::InvalidIndicator));
    }
    view[1] = Element::spinner(1, 0, SIZE, Spinner::new(Duration::ZERO));
    assert_eq!(
        screen.update(&view, SIZE),
        Err(ViewError::Draws {
            required: 1 + Spinner::DRAWS
        })
    );
    assert_eq!(screen.paint().draws(), before);
    assert_eq!(screen.input(Input::Release([10., 10.])).action, Some(9));
}
