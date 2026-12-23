//! A press finds a control where it is drawn: on a panel that slides, on a
//! handle, and a handle in a floating panel.

use crate::common::*;
use frame::document::proto::NodeId;
use frame::surface::proto::*;
use uuid::Uuid;

const KNOB: Uuid = id(110);
const DRAWER: Uuid = id(111);

fn catalog() -> Catalog {
    let mut c = eq_catalog();
    let p = |a: &str| ParamInfo::new(a, a, Range::linear(0.0, 1.0, Unit::None));
    c.params.extend([p("ui/out"), p("fx/a"), p("fx/b")]);
    c
}

fn knob(i: Uuid, addr: &str, at: &str) -> String {
    let c = Control::new(ControlKind::knob())
        .bound(Binding::param(addr))
        .slot(SlotRole::Needle, id(112));
    let needle = el("Frame", id(112), "name=\"needle\" x=9 w=2 h=6", None, "");
    el("Frame", i, at, Some(&c), &needle)
}

/// A drawer with a knob in it, moved by `motion` as `ui/out` goes up.
fn drawer(motion: &str) -> Ui {
    let body = el(
        "Frame",
        DRAWER,
        &format!("name=\"drawer\" x=0 y=0 w=100 h=100 motion={{{motion}}}"),
        None,
        &knob(KNOB, "fx/a", "name=\"knob\" x=20 y=20 w=20 h=20"),
    );
    let markup = page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=600 h=400",
        None,
        &body,
    ));
    assert_eq!(errors(&markup, &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, catalog());
    ui.set("ui/out", 0.0);
    ui.set("fx/a", 0.5);
    settle(&mut ui);
    ui
}

fn settle(ui: &mut Ui) {
    for _ in 0..4 {
        ui.wait(16.0);
        let _ = ui.frame();
    }
}

#[test]
fn on_a_panel_that_slid_in() {
    let mut ui = drawer("{\"target\":\"x\",\"input\":\"norm(ui/out)\",\"to\":300}");
    assert_eq!(ui.rt.hit(30.0, 30.0), Some(NodeId(KNOB)));
    ui.set("ui/out", 1.0);
    settle(&mut ui);
    assert_eq!(ui.rt.hit(30.0, 30.0), None);
    assert_eq!(ui.rt.hit(330.0, 30.0), Some(NodeId(KNOB)));
    ui.press(330.0, 30.0);
    ui.drag_to(330.0, 10.0, 5);
    let up = ui.real("fx/a");
    assert!(up > 0.55, "{up}");
    ui.release();
}

#[test]
fn on_a_panel_that_grew_or_turned() {
    let mut ui = drawer("{\"target\":\"scale\",\"input\":\"1 + norm(ui/out)\",\"to\":1}");
    ui.set("ui/out", 1.0);
    settle(&mut ui);
    // Twice the size about its middle: 20..40 is at -10..30.
    let spots: Vec<bool> = [(5.0, 5.0), (28.0, 28.0), (35.0, 35.0)]
        .into_iter()
        .map(|(x, y)| ui.rt.hit(x, y).is_some())
        .collect();
    let s = ui.frame();
    let t = s.node(NodeId(DRAWER)).unwrap().transform;
    let seen = |x: f64, y: f64| {
        let (x, y) = ((x - t.tx) / t.a, (y - t.ty) / t.d);
        (20.0..=40.0).contains(&x) && (20.0..=40.0).contains(&y)
    };
    assert_eq!(spots, [seen(5.0, 5.0), seen(28.0, 28.0), seen(35.0, 35.0)]);
    assert!(t.a > 1.5, "{t:?}");
}

/// What a drag moves does not run from the hand.
#[test]
fn a_drag_that_moves_its_own_panel_does_not_chase_itself() {
    let mut ui = drawer("{\"target\":\"y\",\"input\":\"norm(fx/a)\",\"to\":200}");
    // Half open: the knob is at 120.
    ui.press(30.0, 130.0);
    let mut last = 0.5;
    for i in 1..=10 {
        ui.wait(16.0);
        let _ = ui.frame();
        ui.hover(30.0, 130.0 - 2.0 * f64::from(i));
        let now = ui.real("fx/a");
        assert!(now > last, "{now} after {last}");
        last = now;
    }
    ui.release();
}

#[test]
fn a_control_on_a_handle_goes_with_it() {
    let plus = id(112);
    let on = Control::new(ControlKind::Button {
        mode: ButtonMode::Toggle,
    })
    .bound(Binding::param("eq/b{n}_on"));
    let mut markup = eq_face(&canvas(), &handle(), &panel(), "");
    let button = el(
        "Frame",
        plus,
        "name=\"on {n}\" x=30 y=5 w=20 h=20",
        Some(&on),
        "",
    );
    // Inside the handle of the template.
    let at = markup.find("name=\"handle {n}\"").unwrap();
    let end = at + markup[at..].find("></Frame>").unwrap() + 1;
    markup.insert_str(end, &button);
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 2000.0, 6.0);
    ui.set("eq/b1_on", 1.0);
    settle(&mut ui);
    let (x, y) = ui.middle("on 1");
    ui.click(x, y);
    near(ui.real("eq/b1_on"), 0.0, 1e-9);
    near(ui.real("eq/b1_gain"), 6.0, 1e-9);
    // The handle itself is still there to drag.
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, y + 20.0, 4);
    ui.release();
    assert!(ui.real("eq/b1_gain") < 5.0);
}

#[test]
fn a_handle_in_a_floating_panel_is_caught_where_it_stands() {
    let pad = id(120);
    let dot = id(121);
    let unit = || HandleAxis::new(Axis::Linear { min: 0.0, max: 1.0 });
    let handle = Control::new(ControlKind::Handle {
        x: Some(Binding::param("fx/a")),
        y: Some(Binding::param("fx/b")),
        wheel: None,
        x_map: unit(),
        y_map: unit(),
    });
    let pop = Control::new(ControlKind::Popover {
        anchor: Some(KNOB),
        placement: Placement::Below,
        gap: 10.0,
        show: Show::Always,
        context: None,
    });
    let body = [
        knob(KNOB, "ui/out", "name=\"anchor\" x=300 y=50 w=20 h=20"),
        el(
            "Frame",
            pad,
            "name=\"pad\" x=0 y=0 w=200 h=100",
            Some(&pop),
            &el("Frame", dot, "name=\"dot\" w=10 h=10", Some(&handle), ""),
        ),
    ]
    .concat();
    let markup = page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=600 h=400",
        None,
        &body,
    ));
    let mut ui = Ui::new(&markup, catalog());
    ui.set("fx/a", 0.75);
    ui.set("fx/b", 0.25);
    settle(&mut ui);
    let (x, y) = ui.middle("dot");
    assert!(x > 300.0 && y > 100.0, "{x} {y}");
    assert_eq!(ui.rt.hit(x, y), Some(NodeId(dot)));
    ui.press(x, y);
    ui.drag_to(x - 100.0, y - 50.0, 5);
    ui.release();
    near(ui.real("fx/a"), 0.25, 0.01);
    near(ui.real("fx/b"), 0.75, 0.01);
}
