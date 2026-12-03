use sashiko_ui::{
    virtual_view::VirtualGrid,
    widgets::{Axis, Element, Input, Screen},
};
use std::num::NonZeroUsize;

#[test]
fn reflow_keeps_item_and_intra_row_offset_then_falls_back_after_deletion() {
    let view = [120., 45.];
    let mut six = VirtualGrid::new(10_000, NonZeroUsize::new(6).unwrap(), 20., view).unwrap();
    six.scroll_to(207.);
    let anchor = six.anchor(|i| i as u64 + 1).unwrap();
    assert_eq!(six.visible(0), 60..78);
    let mut four = VirtualGrid::new(10_000, NonZeroUsize::new(4).unwrap(), 20., view).unwrap();
    four.restore(anchor, |key| Some(key as usize - 1 + 4));
    assert_eq!(four.offset(), 327.);
    four.restore(anchor, |_| None);
    assert_eq!(four.offset(), 307.);
    four.reveal(9_999);
    assert_eq!(four.visible(1).end, 10_000);
    assert_eq!(four.offset(), four.max_offset());
}

#[test]
fn clipped_rows_and_recycled_cells_use_the_current_item_key() {
    let view = [60., 20.];
    let mut grid = VirtualGrid::new(10_000, NonZeroUsize::MIN, 10., view).unwrap();
    let mut screen = Screen::with_capacity(6, 6);
    let mut elements = Vec::with_capacity(6);
    for offset in [5., 5005.] {
        grid.scroll_to(offset);
        elements.clear();
        elements.push(Element::panel(0, None, view, Axis::Column, [0.; 4]));
        for i in grid.visible(1) {
            elements.push(
                Element::button(i as u64, 0, [0.; 2], i, true).placed(grid.bounds(i).unwrap()),
            );
        }
        screen.update(&elements, view).unwrap();
        assert_eq!(screen.paint().draws().len(), 4);
        screen.input(Input::Press([1., 6.]));
        assert_eq!(
            screen.input(Input::Release([1., 6.])).action,
            Some((offset as usize / 10) + 1)
        );
        assert!(!screen.input(Input::Press([1., 20.])).consumed);
    }
}
