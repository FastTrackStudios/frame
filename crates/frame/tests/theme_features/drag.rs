//! Drag and reorder by event script: threshold, targets, the gap a row
//! lands in, where it moves to, autoscroll.

use frame::theme::runtime::{Drag, ListLayout, Release, autoscroll, insertion, marker_y, reorder};
use kurbo::Point;

#[test]
fn a_press_that_barely_moves_is_a_click() {
    let mut d: Drag<u32, &str> = Drag::press(7, Point::new(10.0, 10.0));
    assert!(!d.move_to(Point::new(12.0, 11.0)));
    assert!(!d.view().active);
    assert_eq!(d.release(), Release::Click(7));
}

#[test]
fn a_drag_drops_only_on_a_target_that_takes_it() {
    let mut d: Drag<&str, &str> = Drag::press("kick.wav", Point::new(0.0, 0.0));
    assert!(d.move_to(Point::new(0.0, 6.0)), "the move it starts");
    assert!(!d.move_to(Point::new(0.0, 9.0)));
    d.over(Some("folder"), false);
    assert!(d.view().invalid && !d.view().valid);
    d.over(Some("lane 3"), true);
    let v = d.view();
    assert!(v.valid);
    assert_eq!(v.offset, kurbo::Vec2::new(0.0, 9.0));
    assert_eq!(
        d.clone().release(),
        Release::Dropped {
            source: "kick.wav",
            target: "lane 3"
        }
    );
    d.over(None, false);
    assert_eq!(d.clone().release(), Release::Cancelled("kick.wav"));
    assert_eq!(d.cancel(), Release::Cancelled("kick.wav"));
}

#[test]
fn reordering_a_list_by_midpoints() {
    // Rows 20 tall; the third is 40.
    let l = ListLayout::new([20.0, 20.0, 40.0, 20.0]);
    assert_eq!(insertion(&l, 0.0, -5.0), 0);
    assert_eq!(insertion(&l, 0.0, 9.0), 0);
    assert_eq!(insertion(&l, 0.0, 11.0), 1);
    assert_eq!(insertion(&l, 0.0, 59.0), 2, "the tall row's upper half");
    assert_eq!(insertion(&l, 0.0, 61.0), 3);
    assert_eq!(insertion(&l, 0.0, 500.0), 4);
    assert_eq!(insertion(&l, 40.0, 21.0), 3, "scrolled");
    assert_eq!(marker_y(&l, 40.0, 3), 40.0);
    // Row 1 dropped in gap 3 (between rows 2 and 3) moves to index 2.
    assert_eq!(reorder(1, 3), Some(2));
    assert_eq!(reorder(3, 0), Some(0));
    assert_eq!(reorder(1, 1), None, "the gap above itself");
    assert_eq!(reorder(1, 2), None, "the gap below itself");
}

#[test]
fn near_an_edge_the_list_scrolls_faster_the_closer() {
    assert_eq!(autoscroll(200.0, 400.0, 24.0, 12.0), 0.0);
    assert_eq!(autoscroll(0.0, 400.0, 24.0, 12.0), -12.0);
    assert_eq!(autoscroll(12.0, 400.0, 24.0, 12.0), -6.0);
    assert_eq!(autoscroll(388.0, 400.0, 24.0, 12.0), 6.0);
    assert_eq!(
        autoscroll(450.0, 400.0, 24.0, 12.0),
        12.0,
        "past the edge: full speed"
    );
}
