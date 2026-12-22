//! A card that shrinks into its chip and back.

use frame::surface::proto::*;

use crate::common::*;

const CARD: uuid::Uuid = id(40);
const CHIP: uuid::Uuid = id(41);
const KNOB: uuid::Uuid = id(42);
const BUTTON: uuid::Uuid = id(43);
const SIDE: uuid::Uuid = id(44);
const TIP: uuid::Uuid = id(45);

fn transition() -> Transition {
    Transition {
        when: Condition::on("ui/mini"),
        into: Some(CHIP),
        delay_ms: 0.0,
        ms: 200.0,
        easing: Easing::Linear,
        stretch: false,
        fade: vec![
            Fade {
                node: CHIP,
                from: 0.0,
                to: 1.0,
                delay_ms: 200.0,
                ms: 100.0,
            },
            Fade {
                node: CARD,
                from: 1.0,
                to: 0.0,
                delay_ms: 200.0,
                ms: 100.0,
            },
            Fade {
                node: SIDE,
                from: 1.0,
                to: 0.25,
                delay_ms: 0.0,
                ms: 100.0,
            },
        ],
    }
}

fn face(tr: Transition) -> String {
    let knob = Control::new(ControlKind::knob())
        .bound(Binding::param("ui/amount"))
        .slot(SlotRole::Needle, id(46));
    let button = Control::new(ControlKind::Button {
        mode: ButtonMode::Toggle,
    })
    .bound(Binding::param("ui/mini"));
    let tip = Control::new(ControlKind::Popover {
        anchor: Some(KNOB),
        placement: Placement::Below,
        gap: 4.0,
        show: Show::Always,
        context: None,
    });
    let needle = el("Frame", id(46), "name=\"needle\" w=40 h=40", None, "");
    let knob = el(
        "Frame",
        KNOB,
        "name=\"knob\" x=100 y=50 w=40 h=40",
        Some(&knob),
        &needle,
    );
    page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=800 h=400",
        None,
        &format!(
            "{}{}{}{}",
            el(
                "Frame",
                CARD,
                "name=\"card\" x=100 y=20 w=400 h=200",
                Some(&Control::new(ControlKind::Transition(tr))),
                &knob
            ),
            el(
                "Frame",
                CHIP,
                "name=\"chip\" x=600 y=300 w=100 h=80 fill=\"#404040\"",
                Some(&button),
                ""
            ),
            el(
                "Frame",
                SIDE,
                "name=\"side\" x=10 y=300 w=50 h=50 fill=\"#404040\"",
                None,
                ""
            ),
            el(
                "Frame",
                TIP,
                "name=\"tip\" w=50 h=20 fill=\"#404040\"",
                Some(&tip),
                ""
            ),
        ),
    ))
}

fn toggle(addr: &str, name: &str) -> ParamInfo {
    ParamInfo {
        kind: ParamKind::Toggle,
        ..ParamInfo::new(addr, name, Range::default())
    }
}

fn catalog() -> Catalog {
    Catalog {
        id: "test.ui".into(),
        version: 1,
        params: vec![toggle("ui/mini", "Mini"), toggle("ui/amount", "Amount")],
        ..Catalog::default()
    }
}

/// Where a node's box is drawn: its corner and its width.
fn drawn(ui: &Ui, node: uuid::Uuid) -> (f64, f64, f64) {
    let s = ui.frame();
    let n = s.node(frame::document::proto::NodeId(node)).unwrap();
    (n.transform.tx, n.transform.ty, n.size.width * n.transform.a)
}

fn opacity(ui: &Ui, node: uuid::Uuid) -> f64 {
    ui.shown(node).map_or(0.0, |s| s.2)
}

#[test]
fn a_card_shrinks_into_its_chip_and_the_rest_fades() {
    let mut ui = Ui::new(&face(transition()), catalog());
    ui.wait(16.0);
    assert_eq!(drawn(&ui, CARD), (100.0, 20.0, 400.0));
    assert_eq!(ui.shown(CHIP), None);
    assert_eq!(opacity(&ui, SIDE), 1.0);
    assert!(ui.shown(TIP).is_some());
    assert!(!ui.rt.transitioning());

    ui.set("ui/mini", 1.0);
    assert!(ui.rt.transitioning());
    ui.wait(104.0);
    // 400 × 200 goes into 100 × 80 as 100 × 50, in its middle.
    let (x, y, w) = drawn(&ui, CARD);
    let k = 104.0 / 200.0;
    near(x, 100.0 + 500.0 * k, 0.01);
    near(y, 20.0 + 295.0 * k, 0.01);
    near(w, 400.0 - 300.0 * k, 0.01);
    near(opacity(&ui, SIDE), 0.25, 1e-9);
    // Nothing in it is pressed, or anchors anything, on the way.
    assert_eq!(ui.rt.hit(220.0, 90.0), None);
    assert_eq!(ui.shown(TIP), None);

    ui.wait(96.0 + 48.0);
    near(opacity(&ui, CHIP), 0.48, 0.01);
    near(opacity(&ui, CARD), 0.52, 0.01);
    ui.wait(60.0);
    assert!(!ui.rt.transitioning());
    assert_eq!(ui.shown(CARD), None);
    assert_eq!(opacity(&ui, CHIP), 1.0);
}

#[test]
fn the_chip_opens_it_again_and_it_turns_half_way() {
    let mut ui = Ui::new(&face(transition()), catalog());
    // Not to be pressed while it is not there.
    ui.click(650.0, 340.0);
    assert_eq!(ui.real("ui/mini"), 0.0);
    ui.set("ui/mini", 1.0);
    ui.wait(320.0);
    ui.click(650.0, 340.0);
    assert_eq!(ui.real("ui/mini"), 0.0);
    // Back: the fades first, then the card; caught at half its way it goes
    // back to the chip from there.
    ui.wait(200.0);
    let half = drawn(&ui, CARD);
    near(half.0, 350.0, 0.01);
    ui.set("ui/mini", 1.0);
    near(drawn(&ui, CARD).0, half.0, 0.01);
    ui.wait(40.0);
    near(drawn(&ui, CARD).0, 450.0, 0.01);
    ui.set("ui/mini", 0.0);
    ui.wait(400.0);
    assert_eq!(drawn(&ui, CARD), (100.0, 20.0, 400.0));
    // Home, its knob works again.
    ui.press(220.0, 90.0);
    ui.drag_to(220.0, -60.0, 4);
    ui.release();
    assert_eq!(ui.real("ui/amount"), 1.0);
}

#[test]
fn a_face_opened_on_the_other_side_is_there_at_once() {
    let mut cat = catalog();
    cat.params[0].default = 1.0;
    let ui = Ui::new(&face(transition()), cat);
    assert_eq!(ui.shown(CARD), None);
    assert_eq!(opacity(&ui, CHIP), 1.0);
    assert!(!ui.rt.transitioning());
}

#[test]
fn without_times_it_switches_and_can_stretch() {
    let mut ui = Ui::new(
        &face(Transition {
            ms: 0.0,
            stretch: true,
            fade: Vec::new(),
            ..transition()
        }),
        catalog(),
    );
    ui.set("ui/mini", 1.0);
    assert_eq!(drawn(&ui, CARD), (600.0, 300.0, 100.0));
    assert!(!ui.rt.transitioning());
    ui.set("ui/mini", 0.0);
    assert_eq!(drawn(&ui, CARD), (100.0, 20.0, 400.0));
}

#[test]
fn lint_finds_a_transition_to_nowhere() {
    assert_eq!(
        errors(&face(transition()), &catalog()),
        Vec::<String>::new()
    );
    let lost = Transition {
        into: Some(id(99)),
        ..transition()
    };
    assert_eq!(errors(&face(lost), &catalog()).len(), 1);
    let inside = Transition {
        into: Some(KNOB),
        ..transition()
    };
    assert_eq!(errors(&face(inside), &catalog()).len(), 1);
}
