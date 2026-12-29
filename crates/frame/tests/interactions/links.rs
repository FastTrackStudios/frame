//! Selected handles that keep their proportion, and params that go along with
//! the one in the hand.

use crate::common::*;
use frame::document::proto::NodeId;
use frame::surface::proto::*;
use frame::surface::runtime::{EngineCall, Input, Key, Modifiers};
use uuid::Uuid;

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
            place: false,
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

const LEAD: Uuid = id(40);
const PEDAL: Uuid = id(42);

/// A knob that takes a param along, which may be a source, and a momentary
/// button beside it.
fn lead_and_pedal(carries: bool) -> Ui {
    let lead = Control::new(ControlKind::knob())
        .bound(Binding::param("eq/b1_gain"))
        .slot(SlotRole::Needle, id(41))
        .interacting(Interact {
            links: vec![link("eq/b1_dyn_range", 1.0)],
            carries: carries.then(|| Carry {
                kind: "source".into(),
                value: "1".into(),
            }),
            ..Interact::default()
        });
    let pedal = Control::new(ControlKind::Button {
        mode: ButtonMode::Momentary,
    })
    .bound(Binding::param("eq/b1_on"));
    let needle = el("Frame", id(41), "name=\"needle\" x=19 w=2 h=6", None, "");
    let at = "name=\"pedal\" x=100 w=40 h=40";
    let body = el(
        "Frame",
        LEAD,
        "name=\"lead\" w=40 h=40",
        Some(&lead),
        &needle,
    ) + &el("Frame", PEDAL, at, Some(&pedal), "");
    let face = "name=\"face\" w=200 h=100";
    let mut ui = Ui::new(&page(&el("Frame", id(10), face, None, &body)), eq_catalog());
    ui.set("eq/b1_gain", 0.0);
    ui.set("eq/b1_dyn_range", 0.0);
    ui.set("eq/b1_on", 0.0);
    ui
}

fn together(ui: &Ui) {
    let gain = ui.real("eq/b1_gain");
    assert!(gain > 0.5, "{gain}");
    near(ui.real("eq/b1_dyn_range"), gain, 1e-6);
}

#[test]
fn another_control_pressed_in_a_drag_leaves_its_links() {
    let mut ui = lead_and_pedal(false);
    ui.press(20.0, 20.0);
    ui.drag_to(20.0, 10.0, 4);
    let (x, y, mods) = (120.0, 20.0, Modifiers::default());
    for input in [
        Input::Down {
            x,
            y,
            t: ui.t,
            mods,
        },
        Input::Up { x, y, t: ui.t },
    ] {
        let calls = ui.rt.feed(NodeId(PEDAL), input, ui.t);
        ui.echo(calls);
        let y = if matches!(input, Input::Up { .. }) {
            0.0
        } else {
            5.0
        };
        ui.drag_to(20.0, y, 4);
        together(&ui);
    }
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn a_held_key_let_go_in_a_drag_leaves_its_links() {
    let mut ui = lead_and_pedal(false);
    ui.rt.set_key_ups(true);
    ui.click(120.0, 20.0);
    assert!(ui.key(Key::Space));
    near(ui.real("eq/b1_on"), 1.0, 1e-9);
    ui.press(20.0, 20.0);
    ui.drag_to(20.0, 10.0, 4);
    let calls = ui.rt.key_up(Key::Space, ui.t);
    ui.echo(calls);
    near(ui.real("eq/b1_on"), 0.0, 1e-9);
    ui.drag_to(20.0, 0.0, 4);
    together(&ui);
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn a_key_on_a_pressed_source_is_over_at_once() {
    for away in [false, true] {
        let mut ui = lead_and_pedal(true);
        ui.press(20.0, 20.0);
        for _ in 0..8 {
            assert!(ui.key(Key::Up));
        }
        together(&ui);
        assert!(open_gestures(&ui.calls).is_empty());
        if away {
            ui.drag_to(20.0, 80.0, 4);
        }
        ui.release();
        ui.wait(200.0);
        assert!(open_gestures(&ui.calls).is_empty());
    }
}

/// Whether each param's gesture begins once and changes only while open.
fn in_order(calls: &[EngineCall]) -> bool {
    let mut open = Vec::new();
    calls.iter().all(|c| {
        let EngineCall::SetParam { addr, phase, .. } = c else {
            return true;
        };
        let at = open.iter().position(|a| a == addr);
        match phase {
            EditPhase::Begin => open.push(addr.clone()),
            EditPhase::Change => return at.is_some(),
            EditPhase::End => {
                at.map(|i| open.remove(i));
            }
        }
        !(at.is_some() && *phase == EditPhase::Begin)
    })
}

/// A param that goes along with one knob, and the knob that is its own.
#[test]
fn a_param_goes_with_the_hand_that_is_on_it() {
    let knob = |i: u128, name: &str, addr: &str, links: Vec<Link>| {
        let c = Control::new(ControlKind::knob())
            .bound(Binding::param(addr))
            .slot(SlotRole::Needle, id(i + 1))
            .interacting(Interact {
                links,
                ..Interact::default()
            });
        let needle = el("Frame", id(i + 1), "name=\"needle\" w=2 h=6", None, "");
        el("Frame", id(i), name, Some(&c), &needle)
    };
    let along = vec![link("eq/b1_dyn_range", 1.0)];
    let body = knob(40, "name=\"lead\" w=40 h=40", "eq/b1_gain", along)
        + &knob(
            50,
            "name=\"own\" x=100 w=40 h=40",
            "eq/b1_dyn_range",
            Vec::new(),
        );
    let face = "name=\"face\" w=200 h=100";
    let markup = page(&el("Frame", id(10), face, None, &body));
    let own = |ui: &mut Ui, up: bool| {
        let (x, y, t) = (120.0, 20.0, ui.t);
        let mods = Modifiers::default();
        let input = if up {
            Input::Up { x, y, t }
        } else {
            Input::Down { x, y, t, mods }
        };
        let calls = ui.rt.feed(NodeId(id(50)), input, t);
        ui.echo(calls);
    };
    // Taken in the middle of the drag, or in the hand before it.
    for before in [false, true] {
        let mut ui = Ui::new(&markup, eq_catalog());
        ui.set("eq/b1_gain", 0.0);
        ui.set("eq/b1_dyn_range", 0.0);
        if before {
            own(&mut ui, false);
        }
        ui.press(20.0, 20.0);
        ui.drag_to(20.0, 10.0, 4);
        let range = ui.real("eq/b1_dyn_range");
        assert_eq!(range > 0.5, !before, "{range}");
        if !before {
            own(&mut ui, false);
        }
        ui.drag_to(20.0, 0.0, 4);
        own(&mut ui, true);
        ui.drag_to(20.0, -10.0, 4);
        ui.release();
        ui.wait(200.0);
        near(ui.real("eq/b1_dyn_range"), range, 1e-9);
        assert!(in_order(&ui.calls), "{before}: {:?}", ui.calls);
        assert!(open_gestures(&ui.calls).is_empty());
    }
}
