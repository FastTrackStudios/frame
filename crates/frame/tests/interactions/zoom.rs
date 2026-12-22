//! A vertical range that eases, and widens under a dragged handle.

use crate::common::*;
use frame::surface::proto::*;

fn growing() -> Zoom {
    let mut z = zoom();
    z.ease_ms = 200.0;
    z.easing = Easing::Cosine;
    z.grow = Some(Grow { margin: 0.05 });
    z
}

fn face(z: Zoom) -> Ui {
    let (mut c, mut h) = (canvas(), handle());
    c.zoom = Some(z.clone());
    h.zoom = Some(z);
    let markup = eq_face(&c, &h, &panel(), "");
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 632.0, 6.0);
    ui.band(2, 5000.0, -3.0);
    ui.wait(16.0);
    ui
}

/// The handle's middle, px down the plot.
fn hy(ui: &Ui) -> f64 {
    ui.middle("handle 1").1
}

#[test]
fn past_the_edge_the_range_widens_and_the_handle_stays_in_the_hand() {
    let mut ui = face(growing());
    near(ui.real("eq/range"), 2.0, 1e-9);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    // At the very top: +12, no wider yet.
    ui.drag_to(x, 1.0, 10);
    near(ui.real("eq/b1_gain"), 12.0, 0.2);
    near(ui.real("eq/range"), 2.0, 1e-9);
    // Well past it: the next span, eased.
    ui.drag_to(x, -20.0, 4);
    near(ui.real("eq/range"), 3.0, 1e-9);
    assert!(ui.rt.transitioning());
    ui.wait(80.0);
    let g = ui.real("eq/b1_gain");
    assert!(g > 12.5 && g < 17.5, "on its way with the range: {g}");
    ui.wait(200.0);
    near(ui.real("eq/b1_gain"), 18.0, 0.05);
    // It does not run away while the pointer rests out there.
    ui.wait(2000.0);
    ui.hover(x, -20.0);
    ui.wait(100.0);
    near(ui.real("eq/range"), 3.0, 1e-9);
    // Back inside, the handle is where the pointer is.
    ui.drag_to(x, 60.0, 8);
    near(hy(&ui), 60.0, 0.5);
    near(ui.real("eq/b1_gain"), 18.0 - 36.0 * 60.0 / H, 0.1);
    ui.release();
    near(hy(&ui), 60.0, 0.5);
    near(ui.real("eq/b1_used"), 1.0, 1e-9);
}

#[test]
fn moving_back_while_it_widens_keeps_the_handle_under_the_pointer() {
    let mut ui = face(growing());
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, -20.0, 10);
    // Still easing, on the way down.
    for y in [10.0, 30.0, 50.0, 55.0, 57.0] {
        ui.wait(16.0);
        ui.hover(x, y);
        near(hy(&ui), y, 0.5);
        ui.wait(16.0);
        near(hy(&ui), y, 0.5);
    }
    ui.wait(400.0);
    near(hy(&ui), 57.0, 0.5);
}

#[test]
fn further_out_it_widens_again_and_at_the_widest_out_is_out() {
    let mut ui = face(growing());
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, -20.0, 10);
    ui.wait(300.0);
    ui.drag_to(x, -45.0, 6);
    ui.wait(300.0);
    near(ui.real("eq/range"), 4.0, 1e-9);
    ui.drag_to(x, -70.0, 6);
    ui.wait(300.0);
    near(ui.real("eq/range"), 5.0, 1e-9);
    near(ui.real("eq/b1_gain"), 30.0, 0.1);
    // Resting where the last step left it is not out.
    ui.hover(x, -72.0);
    assert!(ui.frame().node(ui.instance("handle 1")).unwrap().opacity > 0.9);
    // No wider: let go out here and the band goes.
    ui.drag_to(x, -90.0, 6);
    ui.release();
    near(ui.real("eq/b1_used"), 0.0, 1e-9);
}

#[test]
fn a_group_keeps_its_distances_in_db() {
    let mut ui = face(growing());
    let (x, y) = ui.middle("handle 1");
    let both = [ui.instance("handle 1"), ui.instance("handle 2")];
    ui.rt.select(&both);
    ui.press(x, y);
    ui.drag_to(x, -20.0, 10);
    ui.wait(400.0);
    near(ui.real("eq/b1_gain"), 18.0, 0.1);
    near(ui.real("eq/b2_gain"), 9.0, 0.1);
}

#[test]
fn picking_a_range_eases_too() {
    let mut ui = face(growing());
    let y0 = hy(&ui);
    ui.set("eq/range", 5.0);
    near(hy(&ui), y0, 0.5);
    ui.wait(104.0);
    let mid = hy(&ui);
    let end = H / 2.0 - 6.0 / 30.0 * H / 2.0;
    assert!(mid > y0 + 5.0 && mid < end - 5.0, "{y0} {mid} {end}");
    ui.wait(200.0);
    near(hy(&ui), end, 0.5);
    assert!(!ui.rt.transitioning());
}

#[test]
fn without_it_the_edge_is_the_edge() {
    let mut ui = face(zoom());
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, -20.0, 10);
    ui.wait(300.0);
    near(ui.real("eq/range"), 2.0, 1e-9);
    near(ui.real("eq/b1_gain"), 12.0, 0.05);
    ui.release();
    near(ui.real("eq/b1_used"), 0.0, 1e-9);
}
