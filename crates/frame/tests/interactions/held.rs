//! The furthest reading of a feed, held and let fall.

use crate::common::*;
use frame::document::proto::{NodeId, NodeKind, Scene};
use frame::surface::proto::*;
use uuid::Uuid;

const READOUT: Uuid = id(80);
const TEXT: Uuid = id(81);
const METER: Uuid = id(82);
const MARK: Uuid = id(83);
const BAR: Uuid = id(85);

fn catalog() -> Catalog {
    let mut c = eq_catalog();
    c.streams.push(FeedInfo::new(
        "t/level",
        "Level",
        FeedKind::Scalar {
            range: Range::linear(-60.0, 0.0, Unit::Db),
        },
    ));
    c.streams
        .push(FeedInfo::new("t/gr", "Reduction", FeedKind::GainReduction));
    c
}

/// A readout cleared by a click, and a bar with a marker, on `feed`.
fn face(feed: &str, hold: Option<Hold>) -> Ui {
    let bound = |kind| {
        let mut c = Control::new(kind).bound(Binding::stream(feed));
        c.hold = hold;
        c
    };
    let readout = bound(ControlKind::Readout).slot(SlotRole::Value, TEXT);
    let clear = Control::new(ControlKind::Button {
        mode: ButtonMode::Trigger,
    })
    .interacting(Interact {
        press: vec![Command::Restart { node: READOUT }],
        ..Interact::default()
    });
    let meter = bound(ControlKind::Meter {
        orientation: Orientation::Vertical,
    })
    .slot(SlotRole::PeakHold, MARK)
    .slot(SlotRole::Fill, BAR);
    let text = format!("<Text id=\"{TEXT}\" name=\"v\" w=60 h=20>-</Text>");
    let mark = el(
        "Rectangle",
        MARK,
        "name=\"m\" w=10 h=2 fill=\"#ffffff\"",
        None,
        "",
    )
    .replace("></Rectangle>", " />");
    let level = el("Frame", BAR, "name=\"level\" w=10 h=100", None, "");
    let inner = format!("{level}{mark}");
    let parts = [
        el(
            "Frame",
            READOUT,
            "name=\"r\" w=60 h=20",
            Some(&readout),
            &text,
        ),
        el(
            "Frame",
            id(84),
            "name=\"clear\" x=0 y=40 w=60 h=20",
            Some(&clear),
            "",
        ),
        el(
            "Frame",
            METER,
            "name=\"bar\" x=100 y=0 w=10 h=100",
            Some(&meter),
            &inner,
        ),
    ];
    let markup = page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=200 h=100",
        None,
        &parts.concat(),
    ));
    if hold.is_some() {
        assert_eq!(errors(&markup, &catalog()), Vec::<String>::new());
    }
    Ui::new(&markup, catalog())
}

fn feed(ui: &mut Ui, id: &str, v: f64) {
    let id = EntryId::new(id);
    ui.rt.apply_frame(
        StreamFrame {
            id,
            values: vec![v],
        },
        ui.t,
    );
}

fn said(s: &Scene) -> f64 {
    let NodeKind::Text(t) = &s.node(NodeId(TEXT)).unwrap().kind else {
        panic!("no text");
    };
    let number: String = t
        .characters
        .replace('\u{2212}', "-")
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '-' || *c == '.')
        .collect();
    number
        .parse()
        .unwrap_or_else(|_| panic!("{}", t.characters))
}

fn hold(hold_ms: f64, fall: f64) -> Hold {
    Hold {
        hold_ms,
        fall,
        lowest: false,
    }
}

#[test]
fn it_holds_then_falls_to_what_is_read() {
    let mut ui = face("t/level", Some(hold(1000.0, 10.0)));
    feed(&mut ui, "t/level", -6.0);
    ui.wait(400.0);
    feed(&mut ui, "t/level", -30.0);
    near(said(&ui.frame()), -6.0, 0.05);
    ui.wait(600.0);
    near(said(&ui.frame()), -6.0, 0.05);
    assert!(ui.rt.animating());
    ui.wait(1000.0);
    near(said(&ui.frame()), -16.0, 0.05);
    // Something louder than where it has come to takes over, and holds.
    feed(&mut ui, "t/level", -12.0);
    ui.wait(500.0);
    feed(&mut ui, "t/level", f64::NAN);
    feed(&mut ui, "t/level", -40.0);
    near(said(&ui.frame()), -12.0, 0.05);
    ui.wait(10_000.0);
    near(said(&ui.frame()), -40.0, 0.05);
}

#[test]
fn without_a_fall_it_stays_until_it_is_cleared() {
    let mut ui = face("t/level", Some(hold(0.0, 0.0)));
    feed(&mut ui, "t/level", -3.0);
    feed(&mut ui, "t/level", -50.0);
    ui.wait(60_000.0);
    near(said(&ui.frame()), -3.0, 0.05);
    ui.click(20.0, 50.0);
    near(said(&ui.frame()), -50.0, 0.05);
    feed(&mut ui, "t/level", -48.0);
    feed(&mut ui, "t/level", -52.0);
    near(said(&ui.frame()), -48.0, 0.05);
}

#[test]
fn the_deepest_reduction_and_its_marker() {
    let deep = Hold {
        lowest: true,
        ..hold(0.0, 0.0)
    };
    let mut ui = face("t/gr", Some(deep));
    let at = |ui: &Ui| ui.frame().node(NodeId(MARK)).unwrap().transform.ty;
    feed(&mut ui, "t/gr", -9.0);
    let deepest = at(&ui);
    feed(&mut ui, "t/gr", -1.0);
    ui.wait(30_000.0);
    near(said(&ui.frame()), -9.0, 0.05);
    near(at(&ui), deepest, 1e-6);
    // One that isn't held has gone back by then.
    let mut free = face("t/gr", None);
    feed(&mut free, "t/gr", -9.0);
    near(at(&free), deepest, 1e-6);
    feed(&mut free, "t/gr", -1.0);
    free.wait(30_000.0);
    assert!((at(&free) - deepest).abs() > 1.0);
}

#[test]
fn a_gauge_spans_what_a_choice_says() {
    let mut c = catalog();
    c.params
        .push(ParamInfo::new("ui/scale", "Scale", Range::default()).choice(&["30", "60", "90"]));
    let mut gauge = Control::new(ControlKind::Gauge {
        sweep_degrees: 0.0,
        floor_db: 0.0,
        ceiling_db: -60.0,
    })
    .bound(Binding::stream("t/gr"))
    .slot(SlotRole::Thumb, MARK);
    gauge.zoom = Some(Zoom::new("ui/scale", vec![30.0, 60.0, 90.0]));
    let mark = format!("<Rectangle id=\"{MARK}\" name=\"m\" w=10 h=2 fill=\"#ffffff\" />");
    let markup = page(&el(
        "Frame",
        METER,
        "name=\"bar\" w=10 h=92",
        Some(&gauge),
        &mark,
    ));
    let mut ui = Ui::new(&markup, c);
    feed(&mut ui, "t/gr", -15.0);
    for (scale, down) in [(0.0, 45.0), (1.0, 67.5), (2.0, 75.0)] {
        ui.set("ui/scale", scale);
        near(
            ui.frame().node(NodeId(MARK)).unwrap().transform.ty,
            down,
            0.01,
        );
    }
}

#[test]
fn a_mark_stands_behind_the_text_however_long_it_is() {
    let readout = Control::new(ControlKind::Readout)
        .bound(Binding::stream("t/level"))
        .formatted(ValueFormat::decimals(1).unit("").true_minus())
        .slot(SlotRole::Value, TEXT)
        .slot(SlotRole::After, MARK);
    let body = format!(
        "<Text id=\"{TEXT}\" name=\"v\" x=20 w=100 h=20>-</Text><Rectangle id=\"{MARK}\" name=\"m\" x=26 w=10 h=2 fill=\"#ffffff\" />"
    );
    let markup = page(&el(
        "Frame",
        READOUT,
        "name=\"r\" w=200 h=20",
        Some(&readout),
        &body,
    ));
    assert_eq!(errors(&markup, &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, catalog());
    ui.rt.set_text_measure(std::sync::Arc::new(|_, text| {
        text.chars().count() as f64 * 10.0
    }));
    for (value, text, x) in [
        (-3.0, "−3.0", 66.0),
        (-33.0, "−33.0", 76.0),
        (0.0, "0.0", 56.0),
    ] {
        feed(&mut ui, "t/level", value);
        let frame = ui.frame();
        assert_eq!(
            frame.node(NodeId(TEXT)).unwrap().text().unwrap().characters,
            text
        );
        near(frame.node(NodeId(MARK)).unwrap().transform.tx, x, 1e-9);
    }
}
