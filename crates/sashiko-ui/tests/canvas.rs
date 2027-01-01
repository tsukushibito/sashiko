use sashiko_ui::{
    Rect,
    canvas::{CanvasScaler, DpiAxis, DpiCurve},
    widgets::{Axis, Element, Input, Screen},
};

#[test]
fn expand_keeps_the_reference_visible_and_uses_every_pixel() {
    for (extent, size, scale) in [
        ([1920, 1080], [1920., 1080.], 1.),
        ([1280, 720], [1920., 1080.], 2. / 3.),
        ([3840, 2160], [1920., 1080.], 2.),
        ([2560, 1080], [2560., 1080.], 1.),
        ([1600, 1200], [1920., 1440.], 5. / 6.),
        ([960, 1708], [1920., 3416.], 0.5),
    ] {
        let canvas = CanvasScaler::default().resolve(extent).unwrap();
        assert_eq!(canvas.logical_size(), size);
        assert_eq!(canvas.scale(), scale);
        assert_eq!(canvas.to_physical([0.; 2]), [0.; 2]);
        assert_eq!(canvas.to_physical(size), extent.map(|v| v as f32));
        assert_eq!(canvas.to_logical(extent.map(|v| v as f32)), size);
    }
}

#[test]
fn studio_can_place_and_hit_a_control_in_the_extra_canvas_space() {
    use sashiko_ui::{
        studio::{Button, Studio},
        style::{Role, Theme},
        text::TextEngine,
    };
    let font = include_bytes!("../fonts/NotoSansJP-Regular.otf");
    let text = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
    let mut ui = Studio::new(text, "Noto Sans JP", 4, 16);
    for (extent, pointer) in [
        ([2560, 1080], [2470., 1048.]),
        ([960, 1440], [915., 1424.]),
        ([3840, 2160], [3660., 2096.]),
    ] {
        let canvas = CanvasScaler::default().resolve(extent).unwrap();
        let size @ [w, h] = canvas.logical_size();
        ui.begin(size, Theme::default());
        ui.button(
            Rect::xywh(w - 160., h - 52., 140., 40.),
            Button::new(7, Role::Primary),
            "地形",
        );
        ui.finish().unwrap();
        assert!(ui.input(canvas.input(Input::Press(pointer))).consumed);
        assert_eq!(
            ui.input(canvas.input(Input::Release(pointer))).action,
            Some(7)
        );
    }
}

#[test]
fn curve_interpolates_physical_pixels_and_holds_the_end_values() {
    let keys = [(100, 1.), (300, 1.5), (400, 0.5)];
    for (axis, landscape, portrait) in [
        (DpiAxis::ShortestSide, 1.25, 1.25),
        (DpiAxis::LongestSide, 1., 1.),
        (DpiAxis::Horizontal, 1., 1.25),
        (DpiAxis::Vertical, 1.25, 1.),
    ] {
        let curve = DpiCurve::new(axis, &keys).unwrap();
        assert_eq!(curve.sample([350, 200]), landscape);
        assert_eq!(curve.sample([200, 350]), portrait);
        for (px, expected) in [(1, 1.), (100, 1.), (300, 1.5), (400, 0.5), (9999, 0.5)] {
            assert_eq!(curve.sample([px; 2]), expected);
        }
    }
    let constant = DpiCurve::new(DpiAxis::Vertical, &[(200, 1.5)]).unwrap();
    assert_eq!(constant.sample([1, 1]), 1.5);
    assert_eq!(constant.sample([1, 400]), 1.5);
}

#[test]
fn zoom_and_curve_multiply_expand_once_per_viewport() {
    let scaler = CanvasScaler {
        reference_size: [320., 180.],
        dpi_curve: Some(DpiCurve::new(DpiAxis::ShortestSide, &[(180, 1.), (540, 1.5)]).unwrap()),
        ui_scale: 1.5,
    };
    let canvas = scaler.resolve_in([800, 10], [720, 360]).unwrap();
    assert_eq!(canvas.scale(), 3.75);
    assert_eq!(canvas.logical_size(), [192., 96.]);
    assert_eq!(canvas.to_physical([20., 12.]), [875., 55.]);
    assert_eq!(canvas.to_logical([875., 55.]), [20., 12.]);
    assert_eq!(canvas.local_at([800., 10.]), Some([0., 0.]));
    assert_eq!(canvas.local_at([1520., 10.]), None);
    assert_eq!(canvas.local_at([800., 370.]), None);
}

#[test]
fn snapped_neighbors_share_one_edge_and_capture_can_leave_the_panel() {
    let root = CanvasScaler::new([100., 80.])
        .resolve_in([10, 5], [150, 120])
        .unwrap();
    let panel = root.region(Rect::xywh(1., 2., 21., 12.)).unwrap();
    let next = root.region(Rect::xywh(22., 2., 21., 12.)).unwrap();
    assert_eq!(panel.origin(), [12, 8]);
    assert_eq!(panel.extent(), [31, 18]);
    assert_eq!(panel.to_physical([21., 12.]), [43., 26.]);
    assert_eq!(panel.local_at([43., 8.]), None);
    assert_eq!(next.local_at([43., 8.]), Some([0., 0.]));
    let size = panel.logical_size();
    let mut screen = Screen::with_capacity(2, 2);
    screen
        .update(
            &[
                Element::panel(0, None, size, Axis::Column, [0.; 4]),
                Element::button(1, 0, size, 42, true),
            ],
            size,
        )
        .unwrap();
    let mut input = |event| screen.input(panel.input(event));
    assert!(input(Input::Press([42.5, 24.])).consumed);
    assert!(input(Input::Move([1., 7.])).consumed);
    assert_eq!(input(Input::Release([1., 7.])).action, None);
    assert!(input(Input::Press([12., 8.])).consumed);
    assert_eq!(input(Input::Release([42.5, 24.])).action, Some(42));
    assert_eq!(input(Input::Activate).action, Some(42));
    assert!(matches!(
        panel.input(Input::Move([27.5, 17.])),
        Input::Move([10.5, 6.])
    ));
}

#[test]
fn invalid_settings_and_empty_viewports_have_no_transform() {
    let axis = DpiAxis::Horizontal;
    assert!(DpiCurve::new(axis, &[]).is_none());
    assert!(DpiCurve::new(axis, &[(5, 1.), (5, 2.)]).is_none());
    assert!(DpiCurve::new(axis, &[(5, 1.), (4, 2.)]).is_none());
    let scaler = CanvasScaler::default();
    for bad in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(DpiCurve::new(axis, &[(5, bad)]).is_none());
        assert!(CanvasScaler::new([bad, 1.]).resolve([1; 2]).is_none());
        assert!(
            CanvasScaler {
                ui_scale: bad,
                ..scaler
            }
            .resolve([1; 2])
            .is_none()
        );
    }
    assert!(scaler.resolve([100, 0]).is_none());
    assert!(scaler.resolve_in([u32::MAX, 0], [1, 1]).is_none());
    assert!(
        CanvasScaler::new([f32::MIN_POSITIVE; 2])
            .resolve([100; 2])
            .is_none()
    );
    let root = scaler.resolve([1920, 1080]).unwrap();
    for rect in [
        Rect::xywh(-1., 0., 2., 1.),
        Rect::xywh(0., 1079., 2., 2.),
        Rect::xywh(0., 0., 0.1, 10.),
        Rect::xywh(0., 0., 10., -1.),
        Rect::xywh(f32::NAN, 0., 10., 10.),
    ] {
        assert_eq!(root.region(rect), None);
    }
}
