//! Selected handles that keep their proportion, and params that go along with
//! the one in the hand.

use crate::common::*;
use frame::surface::proto::*;
use frame::surface::runtime::{Input, Modifiers};

fn face(change: impl FnOnce(&mut Interact)) -> Ui {
    let mut h = handle();
    change(h.interact.as_mut().unwrap());
    let markup = eq_face(&canvas(), &h, &panel(), "");
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 200.0, 3.0);
    ui.band(2, 1000.0, -6.0);
    ui.band(3, 5000.0, 0.0);
    ui.wait(16.0);
    ui
}

fn select_all(ui: &mut Ui) {
    let ids: Vec<_> = (1..=3)
        .map(|n| ui.instance(&format!("handle {n}")))
        .collect();
    ui.rt.select(&ids);
}

fn link(target: &str, by: f64) -> Link {
    Link {
        target: ParamAddr::new(target),
        by,
        chord: None,
        when: None,
    }
}

const DB: f64 = H / 24.0;

#[test]
fn a_selection_goes_by_the_same_distance_unless_told() {
    let mut ui = face(|_| ());
    select_all(&mut ui);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, y - 3.0 * DB, 6);
    ui.release();
    near(ui.real("eq/b1_gain"), 6.0, 1e-6);
    near(ui.real("eq/b2_gain"), -3.0, 1e-6);
    near(ui.real("eq/b3_gain"), 3.0, 1e-6);
}

#[test]
fn a_selection_that_scales_keeps_its_ratios() {
    let mut ui = face(|i| i.group = GroupMode::Scale);
    select_all(&mut ui);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    // Twice as much, across the other's edge at -12 and back, then under 0.
    ui.drag_to(x + 40.0, y - 6.0 * DB, 6);
    near(ui.real("eq/b1_gain"), 9.0, 1e-6);
    near(ui.real("eq/b2_gain"), -18.0, 1e-6);
    ui.drag_to(x + 40.0, y - 3.0 * DB, 6);
    near(ui.real("eq/b1_gain"), 6.0, 1e-6);
    near(ui.real("eq/b2_gain"), -12.0, 1e-6);
    // One at 0 has nothing to scale.
    near(ui.real("eq/b3_gain"), 0.0, 1e-6);
    ui.drag_to(x + 40.0, y + 4.5 * DB, 6);
    near(ui.real("eq/b1_gain"), -1.5, 1e-6);
    near(ui.real("eq/b2_gain"), 3.0, 1e-6);
    // Sideways all go the same way.
    let k = 1000f64.powf(40.0 / W);
    near(ui.real("eq/b1_freq"), 200.0 * k, 0.01);
    near(ui.real("eq/b2_freq"), 1000.0 * k, 0.05);
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn grabbed_at_zero_there_is_no_proportion() {
    let mut ui = face(|i| i.group = GroupMode::Scale);
    select_all(&mut ui);
    let (x, y) = ui.middle("handle 3");
    ui.press(x, y);
    ui.drag_to(x, y - 2.0 * DB, 6);
    ui.release();
    near(ui.real("eq/b3_gain"), 2.0, 1e-6);
    near(ui.real("eq/b1_gain"), 5.0, 1e-6);
    near(ui.real("eq/b2_gain"), -4.0, 1e-6);
}

#[test]
fn a_linked_param_goes_the_other_way() {
    let mut ui = face(|i| i.links = vec![link("eq/b{n}_dyn_range", -1.0)]);
    ui.set("eq/b1_dyn_range", 2.0);
    ui.set("eq/b2_dyn_range", 0.0);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, y - 4.0 * DB, 6);
    near(ui.real("eq/b1_gain"), 7.0, 1e-6);
    near(ui.real("eq/b1_dyn_range"), -2.0, 1e-6);
    near(ui.real("eq/b2_dyn_range"), 0.0, 1e-6);
    let open = open_gestures(&ui.calls);
    assert!(open.contains(&"eq/b1_dyn_range".to_string()), "{open:?}");
    // Back where it began, so is the other.
    ui.drag_to(x, y, 6);
    near(ui.real("eq/b1_dyn_range"), 2.0, 1e-6);
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn every_selected_handle_takes_its_own_link_along() {
    let mut ui = face(|i| i.links = vec![link("eq/b{n}_dyn_range", 1.0)]);
    for n in 1..=3 {
        ui.set(&format!("eq/b{n}_dyn_range"), f64::from(n));
    }
    select_all(&mut ui);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, y + 2.0 * DB, 4);
    ui.release();
    for n in 1..=3 {
        near(
            ui.real(&format!("eq/b{n}_dyn_range")),
            f64::from(n) - 2.0,
            1e-6,
        );
    }
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn a_link_may_wait_for_its_keys_or_a_condition() {
    let mut ui = face(|i| {
        let mut l = link("eq/b{n}_dyn_range", 1.0);
        l.chord = Some(Chord::OPTION);
        l.when = Some(Condition {
            addr: ParamAddr::new("eq/b{n}_gain"),
            at_least: 0.0,
            any_of: Vec::new(),
            not: false,
        });
        i.links = vec![l];
    });
    let go = |ui: &mut Ui, n: u32, option: bool| {
        let addr = format!("eq/b{n}_dyn_range");
        ui.set(&addr, 0.0);
        let (x, y) = ui.middle(&format!("handle {n}"));
        ui.mods = Modifiers {
            option,
            ..Modifiers::default()
        };
        ui.press(x, y);
        ui.drag_to(x, y - DB, 4);
        ui.release();
        ui.real(&addr)
    };
    near(go(&mut ui, 1, false), 0.0, 1e-9);
    near(go(&mut ui, 1, true), 1.0, 1e-6);
    near(go(&mut ui, 2, true), 0.0, 1e-9);
}

#[test]
fn a_knob_leads_too_by_hand_and_wheel_but_not_when_reset() {
    let knob = id(40);
    let c = Control::new(ControlKind::knob())
        .bound(Binding::param("eq/b1_gain"))
        .slot(SlotRole::Needle, id(41))
        .interacting(Interact {
            links: vec![link("eq/b1_dyn_range", -1.0)],
            ..Interact::default()
        });
    let needle = el("Frame", id(41), "name=\"needle\" x=19 w=2 h=6", None, "");
    let body = el("Frame", knob, "name=\"lead\" w=40 h=40", Some(&c), &needle);
    let markup = page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=200 h=100",
        None,
        &body,
    ));
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.set("eq/b1_gain", 0.0);
    ui.set("eq/b1_dyn_range", 0.0);
    let sum = |ui: &Ui| ui.real("eq/b1_gain") + ui.real("eq/b1_dyn_range");
    ui.press(20.0, 20.0);
    ui.drag_to(20.0, 5.0, 5);
    ui.release();
    let by_hand = ui.real("eq/b1_gain");
    assert!(by_hand > 0.5, "{by_hand}");
    near(sum(&ui), 0.0, 1e-6);
    let node = ui.instance("lead");
    let mods = Modifiers::default();
    let calls = ui.rt.feed(node, Input::Wheel { notches: 1.0, mods }, ui.t);
    ui.echo(calls);
    assert!(ui.real("eq/b1_gain") > by_hand);
    near(sum(&ui), 0.0, 1e-6);
    let range = ui.real("eq/b1_dyn_range");
    ui.press(20.0, 20.0);
    ui.input(Input::DoubleClick);
    ui.release();
    near(ui.real("eq/b1_gain"), 0.0, 1e-6);
    near(ui.real("eq/b1_dyn_range"), range, 1e-9);
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn links_that_lead_nowhere_are_said() {
    let mut h = handle();
    h.interact.as_mut().unwrap().links = vec![
        link("eq/b{n}_gain", 1.0),
        link("eq/b{n}_q", 0.0),
        link("eq/none", 1.0),
    ];
    let said = errors(&eq_face(&canvas(), &h, &panel(), ""), &eq_catalog());
    for part in ["linked to itself", "moves it by 0", "eq/none"] {
        assert!(said.iter().any(|s| s.contains(part)), "{part}: {said:?}");
    }
}
