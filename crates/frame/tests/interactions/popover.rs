//! A popover over time: holding still while used, fading, lingering.

use crate::common::*;
use frame::surface::proto::*;
use frame::surface::runtime::{Input, Modifiers};

fn presence() -> Presence {
    Presence {
        hold_ms: 1000.0,
        ease_ms: 200.0,
        fade_in_ms: 100.0,
        leave_delay_ms: 300.0,
        fade_out_ms: 100.0,
        ..Presence::default()
    }
}

fn face(p: Option<Presence>) -> Ui {
    let mut panel = panel();
    panel.presence = p;
    let markup = eq_face(&canvas(), &handle(), &panel, "");
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 632.0, 0.0);
    ui.band(2, 5000.0, 0.0);
    ui.wait(16.0);
    ui
}

/// Where the panel sits for a band at `x`: centred on it.
fn over(x: f64) -> f64 {
    x - 100.0
}

#[test]
fn holds_its_x_while_its_own_knob_is_dragged_then_eases() {
    let mut ui = face(Some(presence()));
    let (hx, hy) = ui.middle("handle 1");
    ui.click(hx, hy);
    ui.wait(200.0);
    let (x0, y0, o) = ui.panel().expect("up for the selected band");
    near(x0, over(hx), 1.0);
    near(o, 1.0, 1e-9);

    // Turn the panel's own frequency knob: the band moves, the panel not.
    ui.press(x0 + 80.0, y0 + 30.0);
    ui.drag_to(x0 + 80.0, y0 - 10.0, 10);
    let (hx2, _) = ui.middle("handle 1");
    assert!(hx2 > hx + 60.0, "the band moved: {hx} -> {hx2}");
    near(ui.panel().unwrap().0, x0, 1e-6);
    // It stays as long as the drag lasts, however long.
    ui.wait(3000.0);
    near(ui.panel().unwrap().0, x0, 1e-6);

    ui.release();
    ui.wait(900.0);
    near(ui.panel().unwrap().0, x0, 1e-6);
    ui.wait(200.0);
    let mid = ui.panel().unwrap().0;
    assert!(mid > x0 + 5.0 && mid < over(hx2) - 5.0, "easing: {mid}");
    assert!(ui.rt.transitioning());
    ui.wait(200.0);
    near(ui.panel().unwrap().0, over(hx2), 1.0);
    assert!(!ui.rt.transitioning(), "and is at rest");
}

#[test]
fn the_wheel_holds_it_too_and_another_band_lets_go() {
    let mut ui = face(Some(presence()));
    let (hx, hy) = ui.middle("handle 1");
    ui.click(hx, hy);
    ui.wait(200.0);
    let (x0, y0, _) = ui.panel().unwrap();
    ui.hover(x0 + 80.0, y0 + 30.0);
    let knob = ui.rt.hit(x0 + 80.0, y0 + 30.0).unwrap();
    for _ in 0..8 {
        let wheel = Input::Wheel {
            notches: 1.0,
            mods: Modifiers::default(),
        };
        let calls = ui.rt.feed(knob, wheel, ui.t);
        ui.echo(calls);
    }
    ui.wait(500.0);
    assert!(ui.middle("handle 1").0 > hx + 10.0);
    near(ui.panel().unwrap().0, x0, 1e-6);
    // Another band: the panel goes to it, at once.
    let (bx, by) = ui.middle("handle 2");
    ui.click(bx, by);
    near(ui.panel().unwrap().0, over(bx).min(W - 200.0), 1.0);
}

#[test]
fn fades_in_lingers_and_fades_out() {
    let mut ui = face(Some(presence()));
    assert!(ui.panel().is_none());
    let (hx, hy) = ui.middle("handle 1");
    ui.hover(hx, hy);
    ui.wait(48.0);
    let o = ui.panel().unwrap().2;
    assert!(o > 0.2 && o < 0.8, "coming: {o}");
    ui.wait(100.0);
    near(ui.panel().unwrap().2, 1.0, 1e-9);

    ui.hover(5.0, 5.0);
    ui.wait(290.0);
    near(ui.panel().unwrap().2, 1.0, 1e-9);
    ui.wait(60.0);
    let o = ui.panel().unwrap().2;
    assert!(o > 0.2 && o < 0.8, "going: {o}");
    ui.wait(100.0);
    assert!(ui.panel().is_none());
    assert!(!ui.rt.transitioning());
    assert!(ui.rt.hit(hx, H - 30.0).is_some_and(|i| i.0 == PLOT));
}

#[test]
fn gone_onto_while_leaving_it_comes_back_for_the_same_band() {
    let mut ui = face(Some(presence()));
    let (hx, hy) = ui.middle("handle 1");
    ui.hover(hx, hy);
    ui.wait(200.0);
    let (x, y, _) = ui.panel().unwrap();
    // Off the handle, over bare plot, onto the panel a moment later.
    ui.hover(hx, hy + 40.0);
    ui.wait(200.0);
    ui.hover(x + 30.0, y + 30.0);
    ui.wait(1000.0);
    near(ui.panel().unwrap().2, 1.0, 1e-9);
    // Its knob turns that band's gain.
    ui.press(x + 30.0, y + 30.0);
    ui.drag_to(x + 30.0, y, 6);
    ui.release();
    assert!(ui.real("eq/b1_gain") > 1.0);
}

#[test]
fn waits_before_it_comes() {
    let mut ui = face(Some(Presence {
        enter_delay_ms: 200.0,
        ..Presence::default()
    }));
    let (hx, hy) = ui.middle("handle 1");
    ui.hover(hx, hy);
    ui.wait(150.0);
    assert!(ui.panel().is_none());
    ui.wait(100.0);
    near(ui.panel().unwrap().2, 1.0, 1e-9);
    ui.hover(5.0, 5.0);
    assert!(ui.panel().is_none(), "no leave times: gone at once");
}

#[test]
fn without_a_presence_it_is_up_or_down_at_once() {
    let mut ui = face(None);
    let (hx, hy) = ui.middle("handle 1");
    ui.hover(hx, hy);
    near(ui.panel().unwrap().2, 1.0, 1e-9);
    assert!(!ui.rt.transitioning());
    ui.hover(5.0, 5.0);
    assert!(ui.panel().is_none());
}

#[test]
fn lint_names_a_presence_that_cannot_be() {
    let mut p = panel();
    p.presence = Some(Presence {
        hold_ms: -1.0,
        ..Presence::default()
    });
    let mut h = handle();
    h.presence = Some(Presence::default());
    let found = errors(&eq_face(&canvas(), &h, &p, ""), &eq_catalog()).join("\n");
    assert!(found.contains("hold_ms"), "{found}");
    assert!(found.contains("only a popover"), "{found}");
}
