//! A source dragged onto what it is to move.

use crate::common::*;
use frame::document::proto::NodeKind;
use frame::surface::proto::*;
use frame::surface::runtime::{Input, Key};
use uuid::Uuid;

const SLOTS: Uuid = id(100);
const LAMPS: Uuid = id(101);
const LAMP: Uuid = id(102);
const LINE: Uuid = id(103);
const KNOB: Uuid = id(104);
const LIT: Uuid = id(105);
const OVER: Uuid = id(106);

fn catalog() -> Catalog {
    let p = |addr: String, max: f64| {
        ParamInfo::new(addr, "p", Range::linear(0.0, max, Unit::None)).with_default_real(0.0)
    };
    let mut params = vec![p("fx/drive".into(), 1.0), p("fx/open".into(), 1.0)];
    for n in 1..=3 {
        params.push(p(format!("mod/s{n}_source"), 8.0));
        params.push(p(format!("mod/s{n}_target"), 50.0));
        params.push(p(format!("mod/s{n}_depth"), 1.0));
    }
    Catalog {
        id: "test.mod".into(),
        version: 1,
        params,
        ..Catalog::default()
    }
}

fn give(addr: &str, value: Option<f64>) -> Give {
    Give {
        addr: ParamAddr::new(addr),
        value,
    }
}

fn takes() -> TakeRule {
    TakeRule {
        kind: "source".into(),
        repeat: Some(SLOTS),
        set: vec![
            give("mod/s{item}_source", None),
            give("mod/s{item}_target", Some(7.0)),
        ],
        then: vec![give("mod/s{item}_depth", Some(0.5))],
        when: None,
    }
}

/// Two lamps at x 0 and 60, a knob at 200, slots there by their source.
fn markup(rule: TakeRule) -> String {
    let mut slots = Control::new(ControlKind::Repeat {
        first: 1,
        count: 3,
        used: None,
    });
    slots.uses = Some(Uses {
        when: vec![Condition {
            addr: ParamAddr::new("mod/s{n}_source"),
            at_least: 0.5,
            any_of: Vec::new(),
            not: false,
            place: false,
        }],
        make: vec![Assign::new("mod/s{n}_source", 1.0)],
        clear: vec![Assign::new("mod/s{n}_source", 0.0)],
        none: false,
    });
    let lamps = Control::new(ControlKind::Repeat {
        first: 1,
        count: 2,
        used: None,
    });
    // A click on it opens its editor.
    let lamp = Control::new(ControlKind::Button {
        mode: ButtonMode::Trigger,
    })
    .slot(SlotRole::CarryLine, LINE)
    .interacting(Interact {
        carries: Some(Carry {
            kind: "source".into(),
            value: "{n}".into(),
        }),
        press: vec![Command::Set {
            addr: ParamAddr::new("fx/open"),
            value: 1.0,
        }],
        ..Interact::default()
    });
    let knob = Control::new(ControlKind::knob())
        .bound(Binding::param("fx/drive"))
        .slot(SlotRole::Needle, LIT)
        .slot(SlotRole::Takes, LIT)
        .slot(SlotRole::TakesOver, OVER)
        .interacting(Interact {
            takes: vec![rule],
            ..Interact::default()
        });
    let frame = |i: Uuid, at: &str| el("Frame", i, at, None, "");
    let lamp = el(
        "Frame",
        LAMP,
        "name=\"lamp {n}\" w=40 h=40 motion={{\"target\":\"x\",\"input\":\"{n} * 60 - 60\"}}",
        Some(&lamp),
        &frame(LINE, "name=\"line {n}\" w=40 h=40 stroke=\"#ffffff\""),
    );
    let lights = format!(
        "{}{}",
        frame(LIT, "name=\"lit\" w=40 h=40"),
        frame(OVER, "name=\"over\" w=40 h=40")
    );
    page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=300 h=200",
        None,
        &[
            el(
                "Frame",
                SLOTS,
                "name=\"slot {n}\" y=100 w=20 h=20",
                Some(&slots),
                "",
            ),
            el(
                "Frame",
                LAMPS,
                "name=\"lamps {n}\" w=100 h=40",
                Some(&lamps),
                &lamp,
            ),
            el(
                "Frame",
                KNOB,
                "name=\"knob\" x=200 w=40 h=40",
                Some(&knob),
                &lights,
            ),
        ]
        .concat(),
    ))
}

fn face() -> Ui {
    let markup = markup(takes());
    assert_eq!(errors(&markup, &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, catalog());
    ui.wait(32.0);
    let _ = ui.frame();
    ui
}

fn slot(ui: &Ui, n: u32) -> [f64; 3] {
    ["source", "target", "depth"].map(|p| ui.real(&format!("mod/s{n}_{p}")))
}

fn seen(ui: &Ui, name: &str) -> bool {
    find(&ui.frame(), name).is_some_and(|n| n.visible)
}

fn close(a: [f64; 3], b: [f64; 3]) {
    for (a, b) in a.into_iter().zip(b) {
        near(a, b, 1e-9);
    }
}

#[test]
fn a_source_let_go_on_a_knob_takes_the_next_free_slot() {
    let mut ui = face();
    ui.press(80.0, 20.0);
    assert!(!seen(&ui, "lit"));
    ui.drag_to(150.0, 60.0, 5);
    assert!(seen(&ui, "lit") && !seen(&ui, "over"));
    let s = ui.frame();
    let line = find(&s, "line 2").unwrap();
    assert!(line.visible && line.kind == NodeKind::Vector);
    assert_eq!(line.fill_geometry, vec!["M20.00 20.00L90.00 60.00"]);
    ui.drag_to(220.0, 20.0, 5);
    assert!(seen(&ui, "over"));
    ui.release();
    close(slot(&ui, 1), [2.0, 7.0, 0.5]);
    close(slot(&ui, 2), [0.0, 0.0, 0.0]);
    assert!(!seen(&ui, "lit") && !seen(&ui, "over") && !seen(&ui, "line 2"));
    // The knob was not turned, nor the lamp clicked.
    near(ui.real("fx/drive"), 0.0, 1e-9);
    near(ui.real("fx/open"), 0.0, 1e-9);
    // Another beside it; the same again is there already.
    ui.set("mod/s1_depth", 0.2);
    for from in [20.0, 80.0] {
        ui.press(from, 20.0);
        ui.drag_to(220.0, 20.0, 8);
        ui.release();
    }
    close(slot(&ui, 1), [2.0, 7.0, 0.2]);
    close(slot(&ui, 2), [1.0, 7.0, 0.5]);
    close(slot(&ui, 3), [0.0, 0.0, 0.0]);
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn a_click_on_the_source_is_still_one() {
    let mut ui = face();
    ui.click(20.0, 20.0);
    near(ui.real("fx/open"), 1.0, 1e-9);
    close(slot(&ui, 1), [0.0, 0.0, 0.0]);
}

#[test]
fn let_go_elsewhere_or_dropped_it_connects_nothing() {
    let mut ui = face();
    ui.press(20.0, 20.0);
    ui.drag_to(150.0, 150.0, 5);
    ui.release();
    ui.press(20.0, 20.0);
    ui.drag_to(220.0, 20.0, 5);
    assert!(ui.key(Key::Escape));
    ui.release();
    ui.press(20.0, 20.0);
    ui.drag_to(220.0, 20.0, 5);
    let t = ui.t;
    ui.input(Input::Cancel { t });
    close(slot(&ui, 1), [0.0, 0.0, 0.0]);
    near(ui.real("fx/open"), 0.0, 1e-9);
    assert!(!seen(&ui, "lit"));
}

#[test]
fn only_what_is_of_its_kind_and_while_it_may() {
    let mut rule = takes();
    rule.when = Some(Condition::any_of("fx/open", &[1.0]));
    let mut ui = Ui::new(&markup(rule), catalog());
    ui.wait(32.0);
    let _ = ui.frame();
    let go = |ui: &mut Ui| {
        ui.press(20.0, 20.0);
        ui.drag_to(220.0, 20.0, 5);
        ui.release();
        slot(ui, 1)[0]
    };
    near(go(&mut ui), 0.0, 1e-9);
    ui.set("fx/open", 1.0);
    near(go(&mut ui), 1.0, 1e-9);
    let mut other = takes();
    other.kind = "colour".into();
    let mut ui = Ui::new(&markup(other), catalog());
    ui.wait(32.0);
    let _ = ui.frame();
    near(go(&mut ui), 0.0, 1e-9);
}

#[test]
fn a_connection_to_nowhere_is_said() {
    let mut rule = takes();
    rule.then = vec![give("mod/x{item}", Some(1.0))];
    let said = errors(&markup(rule), &catalog());
    assert!(said.iter().any(|s| s.contains("mod/x1")), "{said:?}");
    let mut rule = takes();
    rule.repeat = None;
    let said = errors(&markup(rule), &catalog());
    assert!(
        said.iter().any(|s| s.contains("name the `repeat`")),
        "{said:?}"
    );
}

/// A control that is a source, turned or pressed, and double-clicked.
fn worked(kind: ControlKind) -> Ui {
    let c = Control::new(kind)
        .bound(Binding::param("fx/drive"))
        .slot(SlotRole::Needle, LIT)
        .interacting(Interact {
            carries: Some(Carry {
                kind: "source".into(),
                value: "1".into(),
            }),
            double_click: vec![Command::Set {
                addr: ParamAddr::new("fx/open"),
                value: 1.0,
            }],
            ..Interact::default()
        });
    let needle = el("Frame", LIT, "name=\"needle\" w=2 h=6", None, "");
    let body = el("Frame", KNOB, "name=\"own\" w=40 h=40", Some(&c), &needle);
    let face = "name=\"face\" w=300 h=200";
    let markup = page(&el("Frame", id(10), face, None, &body));
    Ui::new(&markup, catalog())
}

#[test]
fn a_double_click_on_a_source_leaves_nothing_pressed() {
    let momentary = ControlKind::Button {
        mode: ButtonMode::Momentary,
    };
    for kind in [ControlKind::knob(), momentary] {
        let mut ui = worked(kind.clone());
        ui.click(20.0, 20.0);
        ui.press(20.0, 20.0);
        ui.input(Input::DoubleClick);
        ui.release();
        ui.wait(200.0);
        near(ui.real("fx/open"), 1.0, 1e-9);
        near(ui.real("fx/drive"), 0.0, 1e-9);
        let open = open_gestures(&ui.calls);
        assert!(open.is_empty(), "{kind:?}: {open:?}");
    }
}

/// Items numbered up to the last number there is.
#[test]
fn the_last_numbers_there_are_do_not_overflow() {
    let slots = "\"first\":1,\"count\":3";
    let markup = markup(takes());
    assert!(markup.contains(slots), "{markup}");
    let last = format!("\"first\":{},\"count\":3", u32::MAX - 1);
    let mut ui = Ui::new(&markup.replace(slots, &last), catalog());
    ui.wait(32.0);
    ui.press(20.0, 20.0);
    ui.drag_to(220.0, 20.0, 8);
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
}
