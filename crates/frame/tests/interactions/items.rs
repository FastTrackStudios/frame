//! Items that come up while the rest of the face goes on, and panels that go
//! from one item to the next.

use crate::common::*;
use frame::document::proto::{NodeId, NodeKind};
use frame::surface::kit::viz::catalog::eq_streams;
use frame::surface::proto::*;
use frame::surface::runtime::Surface;
use uuid::Uuid;

const MOVER: Uuid = id(201);
const METER: Uuid = id(210);
const TEXT: Uuid = id(211);
const PLOT: Uuid = id(212);

fn catalog() -> Catalog {
    let mut c = eq_catalog();
    let unit =
        |a: &str| ParamInfo::new(a, a, Range::linear(0.0, 1.0, Unit::None)).with_default_real(0.0);
    c.params.extend(["t/a", "t/b", "t/on1", "t/on2"].map(unit));
    for n in 1..=4 {
        let gr = FeedInfo::new(format!("t/gr{n}"), "Reduction", FeedKind::GainReduction);
        c.streams.push(gr);
        let mut spectrum = eq_streams("eq", 16).remove(0);
        spectrum.id = EntryId::new(format!("t/s{n}"));
        c.streams.push(spectrum);
    }
    c
}

/// A frame that moves right by `input`, and a repeat of two with a motion of
/// their own.
fn face(input: &str) -> String {
    let slide = |by: &str, to: f64| {
        format!("motion={{{{\"target\":\"x\",\"input\":\"{by}\",\"to\":{to}}}}}")
    };
    let items = Control::new(ControlKind::Repeat {
        first: 1,
        count: 2,
        used: Some(ParamAddr::new("t/on{n}")),
    });
    let own = format!("name=\"in {{n}}\" w=5 h=5 {}", slide("norm(t/b)", 9.0));
    let own = el("Frame", id(203), &own, None, "");
    let mover = format!("name=\"out\" w=10 h=10 {}", slide(input, 100.0));
    let body = el("Frame", MOVER, &mover, None, "")
        + &el(
            "Frame",
            id(202),
            "name=\"item {n}\" w=50 h=50",
            Some(&items),
            &own,
        );
    page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=800 h=400",
        None,
        &body,
    ))
}

fn settle(ui: &mut Ui) {
    for _ in 0..4 {
        ui.wait(16.0);
        let _ = ui.frame();
    }
}

fn feed(ui: &mut Ui, id: &str, values: &[f64]) {
    let id = EntryId::new(id);
    let values = values.to_vec();
    ui.rt.apply_frame(StreamFrame { id, values }, ui.t);
}

fn moved(ui: &Ui) -> f64 {
    ui.frame().node(NodeId(MOVER)).unwrap().transform.tx
}

#[test]
fn a_value_set_just_before_an_item_comes_up_moves_what_reads_it() {
    let mut ui = Ui::new(&face("norm(t/a)"), catalog());
    settle(&mut ui);
    ui.set("t/a", 1.0);
    ui.set("t/on1", 1.0);
    settle(&mut ui);
    near(moved(&ui), 100.0, 0.01);
}

#[test]
fn so_does_a_feed() {
    let mut ui = Ui::new(&face("gr(t/gr1)"), catalog());
    feed(&mut ui, "t/gr1", &[0.0]);
    settle(&mut ui);
    feed(&mut ui, "t/gr1", &[-20.0]);
    ui.set("t/on1", 1.0);
    settle(&mut ui);
    near(moved(&ui), 100.0, 0.01);
}

#[test]
fn an_item_that_is_on_is_whole_in_the_first_frame_after_a_swap() {
    let mut ui = Ui::new(
        &page(&el("Frame", id(10), "w=800 h=400", None, "")),
        catalog(),
    );
    ui.set("t/on1", 1.0);
    settle(&mut ui);
    let next = frame::document::text::parse(&face("norm(t/a)"), Default::default()).unwrap();
    ui.rt.swap_surface(Surface::from_scene(next));
    let s = ui.frame();
    assert!(find(&s, "in 1").is_some());
    assert!(find(&s, "in 2").is_none());
}

/// An EQ face whose panel shows `inside` for the active band.
fn with_panel(inside: &str) -> Ui {
    let markup = eq_face(&canvas(), &handle(), &panel(), "");
    let at = markup.find("name=\"panel\"").unwrap();
    let body = at + markup[at..].find("><").unwrap() + 1;
    let markup = format!("{}{inside}{}", &markup[..body], &markup[body..]);
    let mut ui = Ui::new(&markup, catalog());
    ui.band(1, 200.0, 0.0);
    ui.band(2, 2000.0, 0.0);
    settle(&mut ui);
    ui
}

fn show(ui: &mut Ui, band: u32) {
    let handle = ui.instance(&format!("handle {band}"));
    ui.rt.select(&[handle]);
    settle(ui);
}

#[test]
fn a_meter_in_a_panel_reads_the_item_the_panel_is_on() {
    let meter = Control::new(ControlKind::Meter {
        orientation: Orientation::Vertical,
    })
    .bound(Binding::stream("t/gr{n}"))
    .slot(SlotRole::Value, TEXT);
    let text = format!("<Text id=\"{TEXT}\" name=\"v\" w=60 h=20>-</Text>");
    let mut ui = with_panel(&el(
        "Frame",
        METER,
        "name=\"meter\" x=120 w=60 h=20",
        Some(&meter),
        &text,
    ));
    let said = |ui: &mut Ui, band: u32, db: f64| {
        show(ui, band);
        for _ in 0..40 {
            ui.wait(16.0);
            feed(ui, &format!("t/gr{band}"), &[db]);
        }
        let s = ui.frame();
        let NodeKind::Text(t) = &s.node(NodeId(TEXT)).unwrap().kind else {
            panic!("no text");
        };
        t.characters.clone()
    };
    let first = said(&mut ui, 1, -10.0);
    let second = said(&mut ui, 2, -20.0);
    assert!(first.contains("10"), "{first}");
    assert!(second.contains("20"), "{second}");
    assert_eq!(said(&mut ui, 1, -10.0), first);
}

#[test]
fn what_a_reading_holds_is_the_items_own() {
    let mut meter = Control::new(ControlKind::Meter {
        orientation: Orientation::Vertical,
    })
    .bound(Binding::stream("t/gr{n}"))
    .slot(SlotRole::Value, TEXT);
    meter.hold = Some(Hold {
        hold_ms: 1000.0,
        fall: 0.0,
        lowest: false,
    });
    let text = format!("<Text id=\"{TEXT}\" name=\"v\" w=60 h=20>-</Text>");
    let look = "name=\"meter\" x=120 w=60 h=20";
    let mut ui = with_panel(&el("Frame", METER, look, Some(&meter), &text));
    let said = |ui: &Ui| {
        let s = ui.frame();
        let NodeKind::Text(t) = &s.node(NodeId(TEXT)).unwrap().kind else {
            panic!("no text");
        };
        t.characters.clone()
    };
    show(&mut ui, 1);
    let nothing = said(&ui);
    feed(&mut ui, "t/gr1", &[-5.0]);
    feed(&mut ui, "t/gr1", &[-9.0]);
    assert!(said(&ui).contains('5'), "{}", said(&ui));
    show(&mut ui, 2);
    assert_eq!(said(&ui), nothing);
    feed(&mut ui, "t/gr2", &[-20.0]);
    assert!(said(&ui).contains("20"), "{}", said(&ui));
    // Back again, it starts anew.
    show(&mut ui, 1);
    feed(&mut ui, "t/gr1", &[-12.0]);
    assert!(said(&ui).contains("12"), "{}", said(&ui));
}

#[test]
fn a_history_in_a_panel_is_the_items_own() {
    let history = |feed: &str| {
        Control::new(ControlKind::Plot {
            style: PlotStyle::Line,
            x: Axis::Time { len: 8 },
            y: PlotRange::linear(-20.0, 0.0),
        })
        .bound(Binding::stream(feed))
        .slot(SlotRole::Trace, id(213))
    };
    let points = |of: &str, keeps: bool| {
        let line = format!("<Vector id=\"{}\" name=\"line\" w=60 h=20 />", id(213));
        let plot = history(of);
        let mut ui = with_panel(&el(
            "Frame",
            PLOT,
            "name=\"plot\" x=120 w=60 h=20",
            Some(&plot),
            &line,
        ));
        let count = |ui: &Ui| {
            let c = ui.rt.surface().controls[&NodeId(PLOT)].clone();
            let trace = ui.rt.state(NodeId(PLOT), &c, ui.t).trace;
            trace.map_or(0, |t| t.points.len())
        };
        show(&mut ui, 1);
        for _ in 0..5 {
            feed(&mut ui, "t/gr1", &[-3.0]);
        }
        assert_eq!(count(&ui), 5);
        show(&mut ui, 2);
        assert_eq!(count(&ui), if keeps { 5 } else { 0 });
        for _ in 0..3 {
            feed(&mut ui, if keeps { "t/gr1" } else { "t/gr2" }, &[-9.0]);
        }
        assert_eq!(count(&ui), if keeps { 8 } else { 3 });
    };
    points("t/gr{n}", false);
    // One that is the same for every item goes on.
    points("t/gr1", true);
}

#[test]
fn a_tail_in_a_panel_is_the_items_own() {
    let tail = Control::new(ControlKind::Curve {
        provider: "spectrum.decay".into(),
        inputs: vec![
            CurveInput::feed("spectrum", "t/s{n}"),
            CurveInput::constant("decay", 6.0),
        ],
        series: Some("held".into()),
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-100.0, 0.0),
    })
    .slot(SlotRole::Trace, id(213));
    let line = format!("<Vector id=\"{}\" name=\"line\" w=60 h=20 />", id(213));
    let mut ui = with_panel(&el(
        "Frame",
        PLOT,
        "name=\"plot\" x=120 w=60 h=20",
        Some(&tail),
        &line,
    ));
    let top = |ui: &mut Ui, band: u32| {
        show(ui, band);
        feed(ui, &format!("t/s{band}"), &[-20.0; 16]);
        ui.wait(100.0);
        feed(ui, &format!("t/s{band}"), &[-90.0; 16]);
        let c = ui.rt.curve(NodeId(PLOT)).expect("a tail");
        c.points.iter().map(|p| p.1).fold(f64::MIN, f64::max)
    };
    let first = top(&mut ui, 1);
    assert!(first > -30.0, "{first}");
    near(top(&mut ui, 2), first, 0.5);
}

/// The panel of the band selected steps on to the next one that is there,
/// round and round, and back.
#[test]
fn a_panel_steps_through_the_items_there_are() {
    let step = |i: u128, name: &str, x: f64, command: Command| {
        let control = Control::new(ControlKind::Button {
            mode: ButtonMode::Trigger,
        })
        .interacting(Interact {
            press: vec![command],
            ..Interact::default()
        });
        let place = format!("name=\"{name}\" x={x} y=10 w=20 h=40");
        el("Frame", id(i), &place, Some(&control), "")
    };
    let steps = step(70, "before", 120.0, Command::SelectBefore)
        + &step(71, "next", 160.0, Command::SelectNext);
    let markup = eq_face_with(&canvas(), &handle(), &panel(), "", &steps);
    let mut ui = Ui::new(&markup, eq_catalog());
    // Three of the four are on.
    for n in 1..=BANDS {
        ui.band(n, 100.0 * 3.0_f64.powi(n as i32), 3.0);
    }
    let handles: Vec<NodeId> = (1..=BANDS)
        .map(|n| ui.instance(&format!("handle {n}")))
        .collect();
    ui.set("eq/b3_used", 0.0);
    ui.rt.select(&handles[..1]);
    let selected = |ui: &mut Ui, name: &str| {
        let (x, y) = ui.middle(name);
        ui.click(x, y);
        ui.wait(500.0);
        let at = ui.rt.selection();
        assert_eq!(at.len(), 1);
        handles.iter().position(|h| *h == at[0]).unwrap() + 1
    };
    let on: Vec<usize> = (0..3).map(|_| selected(&mut ui, "next")).collect();
    assert_eq!(on, [2, 4, 1]);
    let back: Vec<usize> = (0..3).map(|_| selected(&mut ui, "before")).collect();
    assert_eq!(back, [4, 2, 1]);
    assert_eq!(ui.calls, [], "it changes nothing");
}
