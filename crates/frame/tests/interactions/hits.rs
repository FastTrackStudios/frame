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

const OWN: Uuid = id(130);

/// A control 40 square at (100, 100) that `motion` turns or grows itself.
fn alone(control: &Control, motion: &str) -> Ui {
    let needle = el("Frame", id(112), "name=\"needle\" x=19 w=2 h=6", None, "");
    let body = el(
        "Frame",
        OWN,
        &format!("name=\"own\" x=100 y=100 w=40 h=40 motion={{{motion}}}"),
        Some(control),
        &needle,
    );
    let face = "name=\"face\" w=600 h=400";
    let markup = page(&el("Frame", id(10), face, None, &body));
    assert_eq!(errors(&markup, &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, catalog());
    ui.set("ui/out", 0.0);
    ui.set("fx/a", 0.5);
    settle(&mut ui);
    ui
}

#[test]
fn a_control_that_turns_or_grows_itself() {
    let toggle = Control::new(ControlKind::Button {
        mode: ButtonMode::Toggle,
    })
    .bound(Binding::param("fx/b"));
    // Half round about its middle it covers what it did; an eighth, its
    // corners reach out and its old corners are bare; twice the size, all of
    // it is more.
    for (motion, corner, beside) in [
        ("\"rotate\",\"input\":\"norm(ui/out) * 180\"", true, false),
        ("\"rotate\",\"input\":\"norm(ui/out) * 45\"", false, true),
        ("\"scale\",\"input\":\"1 + norm(ui/out)\"", true, true),
    ] {
        let mut ui = alone(&toggle, &format!("{{\"target\":{motion},\"to\":1}}"));
        ui.set("ui/out", 1.0);
        settle(&mut ui);
        let on = |x, y| ui.rt.hit(x, y) == Some(NodeId(OWN));
        assert!(on(120.0, 120.0), "{motion}");
        assert_eq!(on(103.0, 103.0), corner, "{motion}");
        assert_eq!(on(120.0, 95.0), beside, "{motion}");
        assert!(!on(165.0, 165.0), "{motion}");
    }
}

/// Its value turns the knob; the drag still goes up and down the page.
#[test]
fn a_drag_does_not_turn_with_its_knob() {
    let knob = Control::new(ControlKind::knob())
        .bound(Binding::param("fx/a"))
        .slot(SlotRole::Needle, id(112));
    let by = |motion: &str| {
        let mut ui = alone(&knob, motion);
        ui.press(120.0, 120.0);
        ui.drag_to(120.0, 90.0, 5);
        ui.release();
        ui.real("fx/a")
    };
    let still = by("{\"target\":\"x\",\"input\":\"0\",\"to\":1}");
    assert!(still > 0.55, "{still}");
    let turned = by("{\"target\":\"rotate\",\"input\":\"norm(fx/a) * 360\",\"to\":1}");
    near(turned, still, 1e-9);
}

/// A click is let go on the control as it is seen, too.
#[test]
fn a_click_on_what_has_moved_runs() {
    let set = Control::new(ControlKind::Button {
        mode: ButtonMode::Trigger,
    })
    .interacting(Interact {
        press: vec![Command::Set {
            addr: ParamAddr::new("fx/b"),
            value: 1.0,
        }],
        ..Interact::default()
    });
    let mut ui = alone(
        &set,
        "{\"target\":\"x\",\"input\":\"norm(ui/out)\",\"to\":300}",
    );
    ui.set("fx/b", 0.0);
    ui.set("ui/out", 1.0);
    settle(&mut ui);
    ui.press(420.0, 120.0);
    ui.drag_to(480.0, 120.0, 4);
    ui.release();
    near(ui.real("fx/b"), 0.0, 1e-9);
    ui.click(420.0, 120.0);
    near(ui.real("fx/b"), 1.0, 1e-9);
}

/// All of it is the button, also what is outside the box it was laid out in.
#[test]
fn a_toggle_that_turned_or_grew_switches() {
    let toggle = Control::new(ControlKind::Button {
        mode: ButtonMode::Toggle,
    })
    .bound(Binding::param("fx/b"));
    for (motion, y) in [
        ("\"rotate\",\"input\":\"norm(ui/out) * 45\"", 95.0),
        ("\"scale\",\"input\":\"1 + norm(ui/out)\"", 85.0),
    ] {
        let mut ui = alone(&toggle, &format!("{{\"target\":{motion},\"to\":1}}"));
        ui.set("ui/out", 1.0);
        ui.set("fx/b", 0.0);
        settle(&mut ui);
        ui.click(120.0, y);
        near(ui.real("fx/b"), 1.0, 1e-9);
        // Let go beside it, it stays as it is.
        ui.press(120.0, y);
        ui.drag_to(120.0, 40.0, 4);
        ui.release();
        near(ui.real("fx/b"), 1.0, 1e-9);
    }
}

/// Turned a quarter, its first axis goes down the page.
#[test]
fn a_pad_that_turned_reads_its_axes_as_it_is_seen() {
    let mut pad = Control::new(ControlKind::XyPad).bound(Binding::param("fx/a"));
    pad.y_binding = Some(Binding::param("fx/b"));
    let turn = "{\"target\":\"rotate\",\"input\":\"norm(ui/out) * 90\",\"to\":1}";
    let mut ui = alone(&pad, turn);
    ui.set("ui/out", 1.0);
    settle(&mut ui);
    ui.press(110.0, 130.0);
    near(ui.real("fx/a"), 0.75, 1e-6);
    near(ui.real("fx/b"), 0.25, 1e-6);
    ui.drag_to(110.0, 110.0, 4);
    near(ui.real("fx/a"), 0.25, 1e-6);
    near(ui.real("fx/b"), 0.25, 1e-6);
    ui.drag_to(120.0, 110.0, 4);
    ui.release();
    near(ui.real("fx/a"), 0.25, 1e-6);
    near(ui.real("fx/b"), 0.5, 1e-6);
}

#[test]
fn not_a_handle_under_what_covers_it() {
    let handle = Control::new(ControlKind::Handle {
        x: Some(Binding::param("fx/a")),
        y: None,
        wheel: None,
        x_map: HandleAxis::new(Axis::Linear { min: 0.0, max: 1.0 }),
        y_map: HandleAxis::new(Axis::Linear { min: 0.0, max: 1.0 }),
    });
    let handle = el(
        "Frame",
        KNOB,
        "name=\"handle\" w=20 h=20",
        Some(&handle),
        "",
    );
    let mut shut = Control::new(ControlKind::Button {
        mode: ButtonMode::Trigger,
    });
    shut.show_if = Some(Condition::on("ui/out"));
    let cover = el(
        "Frame",
        DRAWER,
        "name=\"cover\" w=200 h=200",
        Some(&shut),
        "",
    );
    let markup = page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=200 h=200",
        None,
        &format!("{handle}{cover}"),
    ));
    let mut ui = Ui::new(&markup, catalog());
    ui.set("fx/a", 0.5);
    for (open, found) in [(0.0, KNOB), (1.0, DRAWER)] {
        ui.set("ui/out", open);
        let _ = ui.frame();
        assert_eq!(ui.rt.hit(100.0, 10.0), Some(NodeId(found)));
    }
}

#[test]
fn a_band_under_its_panel_is_seen_and_caught_unless_the_panel_stands_over_it() {
    for (over, placement) in [
        (false, Placement::DockBottom),
        (true, Placement::DockBottomOver),
    ] {
        let mut docked = panel();
        if let ControlKind::Popover { placement: p, .. } = &mut docked.kind {
            *p = placement;
        }
        let mut ui = Ui::new(&eq_face(&canvas(), &handle(), &docked, ""), eq_catalog());
        ui.band(1, 1000.0, 0.0);
        let (x, y) = ui.middle("handle 1");
        ui.click(x, y);
        settle(&mut ui);
        let place = ui.panel().expect("its panel is up");
        // Down to where the panel is: it stays on the edge it is docked to.
        ui.band(1, 1000.0, -11.0);
        settle(&mut ui);
        assert_eq!(ui.panel(), Some(place));
        let (x, y) = ui.middle("handle 1");
        assert!(y > place.1, "the handle isn't under the panel");
        let caught = ui.rt.hit(x, y);
        assert_eq!(caught == Some(ui.instance("handle 1")), !over);
        let scene = ui.frame();
        let drawn = scene.walk(scene.root);
        let at = |id: NodeId| drawn.iter().position(|d| *d == id).unwrap();
        assert_eq!(at(ui.instance("panel")) > at(ui.instance("handle 1")), over);
    }
}

#[test]
fn a_marquee_onto_the_panel_of_the_band_it_lets_go_of_closes_it() {
    let mut ui = Ui::new(&eq_face(&canvas(), &handle(), &panel(), ""), eq_catalog());
    ui.band(1, 1000.0, 6.0);
    let (x, y) = ui.middle("handle 1");
    ui.click(x, y);
    settle(&mut ui);
    let (px, py, _) = ui.panel().expect("its panel is up");
    ui.press(px + 100.0, py - 30.0);
    ui.drag_to(px + 100.0, py + 30.0, 4);
    ui.release();
    settle(&mut ui);
    assert!(ui.rt.selection().is_empty());
    assert_eq!(ui.panel(), None);
}
