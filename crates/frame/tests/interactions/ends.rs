//! Every gesture that begins ends, however it is cut short.

use frame::surface::proto::*;
use frame::surface::runtime::{Input, Key, Modifiers, Surface};

use crate::common::*;

/// Bands 1 and 2, both selected.
fn two(h: &Control) -> Ui {
    let markup = eq_face(&canvas(), h, &panel(), "");
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 300.0, 3.0);
    ui.band(2, 3000.0, -3.0);
    ui.wait(16.0);
    let both = [ui.instance("handle 1"), ui.instance("handle 2")];
    ui.rt.select(&both);
    ui.calls.clear();
    ui
}

const NONE: Vec<String> = Vec::new();

#[test]
fn delete_during_a_drag_ends_it_first() {
    let mut ui = two(&handle());
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x + 40.0, y, 4);
    assert_eq!(open_gestures(&ui.calls).len(), 4, "both bands, both axes");
    assert!(ui.key(Key::Delete));
    assert_eq!(open_gestures(&ui.calls), NONE);
    near(ui.real("eq/b1_used"), 0.0, 1e-9);
    near(ui.real("eq/b2_used"), 0.0, 1e-9);
    // The button is still down: nothing more comes of it.
    let sent = ui.calls.len();
    ui.drag_to(x + 80.0, y, 4);
    ui.release();
    assert_eq!(ui.calls.len(), sent);
}

#[test]
fn a_double_click_with_several_selected_resets_one_and_ends_all() {
    let mut ui = two(&handle());
    let (x, y) = ui.middle("handle 1");
    ui.click(x, y);
    ui.press(x, y);
    ui.input(Input::DoubleClick);
    ui.release();
    assert_eq!(open_gestures(&ui.calls), NONE);
    near(ui.real("eq/b1_gain"), 0.0, 1e-6);
    near(ui.real("eq/b2_gain"), -3.0, 1e-6);
}

fn surface(h: &Control) -> Surface {
    let markup = eq_face(&canvas(), h, &panel(), "");
    Surface::from_scene(frame::document::text::parse(&markup, Default::default()).unwrap())
}

fn boxes(ui: &mut Ui) {
    let scene = &ui.rt.surface().scene;
    let boxes = frame::render::build_scene_layout_boxes(scene, scene.pages()[0]);
    ui.rt.set_boxes(boxes.iter().map(|(id, b)| {
        let b = frame::surface::runtime::Bounds {
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
        };
        (*id, b)
    }));
}

#[test]
fn a_new_design_during_a_group_drag_keeps_the_group_in_the_hand() {
    let mut ui = two(&handle());
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x + 20.0, y, 4);
    ui.rt.swap_surface(surface(&handle()));
    boxes(&mut ui);
    let f2 = ui.real("eq/b2_freq");
    ui.drag_to(x + 60.0, y, 4);
    ui.wait(50.0);
    assert!(ui.real("eq/b2_freq") > f2 * 1.1, "both go on");
    ui.release();
    assert_eq!(open_gestures(&ui.calls), NONE);
}

#[test]
fn a_new_design_without_the_dragged_control_ends_the_drag() {
    let mut ui = two(&handle());
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x + 20.0, y, 4);
    // The same handles, now for frequency alone.
    let mut h = handle();
    if let ControlKind::Handle { y, .. } = &mut h.kind {
        *y = None;
    }
    ui.rt.swap_surface(surface(&h));
    boxes(&mut ui);
    assert!(ui.rt.animating(), "the host is asked to come for the rest");
    ui.wait(8.0);
    assert_eq!(open_gestures(&ui.calls), NONE);
    let sent = ui.calls.len();
    ui.drag_to(x + 60.0, y, 4);
    ui.release();
    assert_eq!(ui.calls.len(), sent);
}

#[test]
fn a_changed_feel_is_live() {
    let mut ui = two(&handle());
    ui.rt.clear_selection();
    let mut h = handle();
    h.interact.as_mut().unwrap().fine = Some(Fine {
        chord: Chord::SHIFT,
        scale: 0.5,
    });
    ui.rt.swap_surface(surface(&h));
    boxes(&mut ui);
    let (x, y) = ui.middle("handle 1");
    ui.mods = Modifiers {
        fine: true,
        ..Modifiers::default()
    };
    ui.press(x, y);
    ui.drag_to(x + 100.0, y, 5);
    ui.release();
    near(ui.middle("handle 1").0 - x, 50.0, 0.5);
}

#[test]
fn a_reset_press_while_the_range_eases_stays_reset() {
    let mut z = zoom();
    z.ease_ms = 200.0;
    z.grow = Some(Grow::default());
    let (mut c, mut h) = (canvas(), handle());
    c.zoom = Some(z.clone());
    h.zoom = Some(z);
    let mut ui = Ui::new(&eq_face(&c, &h, &panel(), ""), eq_catalog());
    ui.band(1, 632.0, 6.0);
    ui.wait(16.0);
    ui.calls.clear();
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, -20.0, 10);
    ui.release();
    assert!(ui.rt.transitioning());
    let (x, y) = ui.middle("handle 1");
    ui.mods = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    ui.press(x, y + 2.0);
    near(ui.real("eq/b1_gain"), 0.0, 1e-6);
    ui.wait(400.0);
    near(ui.real("eq/b1_gain"), 0.0, 1e-6);
    assert_eq!(open_gestures(&ui.calls), NONE);
    // Past the edge it holds nothing either, and is not thrown out.
    ui.drag_to(x, -60.0, 10);
    ui.wait(400.0);
    ui.release();
    near(ui.real("eq/b1_gain"), 0.0, 1e-6);
    near(ui.real("eq/b1_used"), 1.0, 1e-9);
    assert_eq!(open_gestures(&ui.calls), NONE);
}

#[test]
fn a_provider_replaced_draws_at_once() {
    use frame::surface::runtime::Series;
    let curve = Control::new(ControlKind::Curve {
        provider: "test.level".into(),
        inputs: vec![CurveInput::feed("a", "eq/spectrum")],
        series: None,
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-90.0, 0.0),
    })
    .slot(SlotRole::Trace, id(91));
    let body = el("Vector", id(91), "name=\"line\" w=800 h=300", None, "");
    let extra = el(
        "Frame",
        id(90),
        "name=\"curve\" w=800 h=300",
        Some(&curve),
        &body,
    );
    let mut ui = Ui::new(
        &eq_face(&canvas(), &handle(), &panel(), &extra),
        eq_catalog(),
    );
    let flat = |db: f64| move |_: &_| vec![Series::new("s", vec![(20.0, db), (20_000.0, db)])];
    ui.rt.curves_mut().register("test.level", flat(-10.0));
    let frame = StreamFrame {
        id: EntryId::new("eq/spectrum"),
        values: vec![-20.0; 64],
    };
    ui.rt.apply_frame(frame, 0.0);
    let path = |ui: &Ui| find(&ui.frame(), "line").unwrap().fill_geometry.clone();
    let before = path(&ui);
    ui.rt.curves_mut().register("test.level", flat(-50.0));
    assert_ne!(path(&ui), before);
}

/// The wheel over a knob of a param that a handle is dragging.
#[test]
fn a_notch_in_a_drag_does_not_end_it() {
    let gain = Control::new(ControlKind::knob())
        .bound(Binding::param("eq/b1_gain"))
        .slot(SlotRole::Needle, id(141));
    let needle = el("Frame", id(141), "name=\"needle\" w=2 h=6", None, "");
    let look = "name=\"gain\" x=10 y=10 w=40 h=40";
    let knob = el("Frame", id(140), look, Some(&gain), &needle);
    let markup = eq_face(&canvas(), &handle(), &panel(), &knob);
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 300.0, 3.0);
    ui.wait(16.0);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, y - 10.0, 4);
    let begun = open_gestures(&ui.calls);
    let (gain, notches) = (ui.real("eq/b1_gain"), 1.0);
    let mods = Modifiers::default();
    let knob = ui.instance("gain");
    let calls = ui.rt.feed(knob, Input::Wheel { notches, mods }, ui.t);
    ui.echo(calls);
    assert!(ui.real("eq/b1_gain") > gain);
    assert_eq!(open_gestures(&ui.calls), begun);
    ui.release();
    assert_eq!(open_gestures(&ui.calls), NONE);
}
