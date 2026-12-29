//! A value moved by itself, its unit apart, and a panel that points at its band.

use crate::common::*;
use frame::document::proto::{NodeId, PaintKind};
use frame::surface::proto::*;
use uuid::Uuid;

const KNOB: Uuid = id(80);
const ARC: Uuid = id(81);
const NOW: Uuid = id(82);
const NUMBER: Uuid = id(83);
const UNIT: Uuid = id(84);
const LIGHT: Uuid = id(85);
const LINK: Uuid = id(86);

fn catalog() -> Catalog {
    let mut c = eq_catalog();
    let kind = FeedKind::Scalar {
        range: Range::linear(-36.0, 36.0, Unit::Db),
    };
    c.streams.push(FeedInfo::new("eq/b1_now", "Now", kind));
    c
}

fn now(ui: &mut Ui, gain: f64) {
    let frame = StreamFrame {
        id: EntryId::new("eq/b1_now"),
        values: vec![gain],
    };
    ui.rt.apply_frame(frame, ui.t);
}

/// The page with band 1's knob bound to `field`, and what moves it.
fn knob(field: &str) -> Ui {
    let mut knob = Control::new(ControlKind::Gauge {
        sweep_degrees: 270.0,
        floor_db: 0.0,
        ceiling_db: 0.0,
    })
    .bound(Binding::param(format!("eq/b1_{field}")))
    .slot(SlotRole::ModArc, ARC)
    .slot(SlotRole::ModNeedle, NOW)
    .slot(SlotRole::Value, NUMBER)
    .slot(SlotRole::Unit, UNIT);
    if field == "gain" {
        knob.moved = Some(Moved {
            by: Some(ParamAddr::new("eq/b1_dyn_range")),
            now: Some(EntryId::new("eq/b1_now")),
        });
    }
    let body = format!(
        "<Ellipse id=\"{ARC}\" name=\"arc\" w=40 h=40 stroke=\"#ffffff\" /><Frame id=\"{NOW}\" name=\"now\" w=40 h=40></Frame><Text id=\"{NUMBER}\" name=\"n\" w=40 h=20>-</Text><Text id=\"{UNIT}\" name=\"u\" w=40 h=20>-</Text>"
    );
    let markup = page(&el(
        "Frame",
        KNOB,
        "name=\"k\" w=40 h=40",
        Some(&knob),
        &body,
    ));
    assert_eq!(errors(&markup, &catalog()), Vec::<String>::new());
    Ui::new(&markup, catalog())
}

#[test]
fn a_moved_gain_shows_how_far_it_may_go_and_where_it_is() {
    let mut ui = knob("gain");
    let shown = |ui: &Ui, node| ui.frame().node(NodeId(node)).unwrap().visible;
    ui.wait(16.0);
    assert!(!shown(&ui, ARC), "nothing moves it");
    assert!(!shown(&ui, NOW), "no reading");
    ui.set("eq/b1_dyn_range", -6.0);
    now(&mut ui, -3.0);
    assert!(shown(&ui, ARC) && shown(&ui, NOW));
    let turned = |ui: &Ui| {
        let t = ui.frame().node(NodeId(NOW)).unwrap().transform;
        t.c.abs().max(t.b.abs())
    };
    let there = turned(&ui);
    assert!(there > 0.05, "turned from the middle: {there}");
    now(&mut ui, 0.0);
    near(turned(&ui), 0.0, 1e-9);
}

#[test]
fn the_unit_is_apart_and_follows_the_number() {
    let mut ui = knob("freq");
    let text = |ui: &Ui, node| {
        ui.frame()
            .node(NodeId(node))
            .unwrap()
            .text()
            .unwrap()
            .characters
            .clone()
    };
    for (hz, number, unit) in [(850.0, "850", "Hz"), (3900.0, "3.90", "kHz")] {
        ui.set("eq/b1_freq", hz);
        assert_eq!(
            (text(&ui, NUMBER).as_str(), text(&ui, UNIT).as_str()),
            (number, unit)
        );
    }
}

#[test]
fn a_panel_at_the_edge_points_at_its_band() {
    let more = format!(
        "<Rectangle id=\"{LIGHT}\" name=\"light\" w=200 h=2 fill={{[{{\"kind\":{{\"LinearGradient\":{{\"stops\":[{{\"position\":0,\"color\":\"#ffffff00\"}},{{\"position\":0.5,\"color\":\"#ffffff\"}},{{\"position\":1,\"color\":\"#ffffff00\"}}]}}}}}}]}} /><Rectangle id=\"{LINK}\" name=\"link\" w=2 h=10 fill=\"#ffffff\" />"
    );
    let panel = panel()
        .slot(SlotRole::Pointer, LIGHT)
        .slot(SlotRole::Link, LINK);
    let markup = eq_face_with(&canvas(), &handle(), &panel, "", &more);
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    let along = |ui: &Ui| {
        let frame = ui.frame();
        let PaintKind::LinearGradient { transform, .. } =
            &frame.node(NodeId(LIGHT)).unwrap().fills[0].kind
        else {
            panic!("a gradient")
        };
        transform.unwrap_or_default().tx * 200.0
    };
    ui.band(1, 632.0, 0.0);
    let (hx, hy) = ui.middle("handle 1");
    ui.click(hx, hy);
    ui.wait(200.0);
    let middle = along(&ui);
    let (x, y, _) = ui.shown(LINK).expect("a line to the band");
    near(x + 1.0, hx, 1e-6);
    let panel_top = ui.panel().unwrap().1;
    let tall = ui.frame().node(NodeId(LINK)).unwrap().size.height;
    near(y, hy + 15.0, 1e-6);
    near(y + tall, panel_top, 1e-6);

    // At the left end the panel can't stand under its band's middle.
    ui.band(1, 30.0, 0.0);
    ui.wait(2000.0);
    let (hx, _) = ui.middle("handle 1");
    let (px, _, _) = ui.panel().unwrap();
    let expected = (hx - px).max(15.0) - 100.0;
    near(along(&ui) - middle, expected, 1.0);
    assert!(expected < -40.0, "{expected}");
}

#[test]
fn a_part_of_the_active_band_only() {
    let other = id(87);
    let bright = id(88);
    let mut part = Control::new(ControlKind::Readout)
        .bound(Binding::param("eq/b{n}_gain"))
        .slot(SlotRole::Value, id(89));
    part.while_active = Some(BAND);
    let repeat = Control::new(ControlKind::Repeat {
        first: 1,
        count: BANDS,
        used: Some(ParamAddr::new("eq/b{n}_used")),
    });
    let text = format!(
        "<Text id=\"{}\" name=\"bright {{n}}\" w=40 h=20>-</Text>",
        id(89)
    );
    let extra = el(
        "Frame",
        other,
        "name=\"others\" w=40 h=40",
        Some(&repeat),
        &el(
            "Frame",
            bright,
            "name=\"part\" w=40 h=40",
            Some(&part),
            &text,
        ),
    );
    let markup = eq_face(&canvas(), &handle(), &panel(), &extra);
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 100.0, 0.0);
    ui.band(2, 5000.0, 0.0);
    ui.wait(16.0);
    let seen = |ui: &Ui| {
        let frame = ui.frame();
        let shown = |n: &str| {
            let mut at = find(&frame, n);
            while let Some(node) = at {
                if !node.visible {
                    return false;
                }
                at = node.parent.and_then(|p| frame.node(p));
            }
            find(&frame, n).is_some()
        };
        (shown("bright 1"), shown("bright 2"))
    };
    assert_eq!(seen(&ui), (false, false));
    for (handle, there) in [("handle 1", (true, false)), ("handle 2", (false, true))] {
        let (x, y) = ui.middle(handle);
        ui.click(x, y);
        assert_eq!(seen(&ui), there);
    }
}

#[test]
fn a_bar_uncovers_its_gradient() {
    let bar = id(90);
    let gauge = Control::new(ControlKind::Gauge {
        sweep_degrees: 0.0,
        floor_db: -36.0,
        ceiling_db: 36.0,
    })
    .bound(Binding::stream("eq/b1_now"))
    .slot(SlotRole::Uncovered, bar);
    let fill = "fill={[{\"kind\":{\"LinearGradient\":{\"stops\":[{\"position\":0,\"color\":\"#ffffff\"},{\"position\":1,\"color\":\"#000000\"}],\"transform\":{\"a\":0,\"b\":1,\"tx\":0,\"c\":1,\"d\":0,\"ty\":0}}}}]}";
    let body = format!("<Rectangle id=\"{bar}\" name=\"b\" w=10 h=100 {fill} />");
    let markup = page(&el(
        "Frame",
        KNOB,
        "name=\"k\" w=10 h=100",
        Some(&gauge),
        &body,
    ));
    assert_eq!(errors(&markup, &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, catalog());
    for level in [-18.0, 0.0, 18.0] {
        now(&mut ui, level);
        let frame = ui.frame();
        let node = frame.node(NodeId(bar)).unwrap();
        let PaintKind::LinearGradient {
            transform: Some(t), ..
        } = &node.fills[0].kind
        else {
            panic!("a gradient")
        };
        // The gradient's two ends in the bar's own holder.
        let y = |u: f64| node.transform.ty + node.size.height * (t.c * u + t.d * 0.5 + t.ty);
        near(y(0.0), 0.0, 1e-6);
        near(y(1.0), 100.0, 1e-6);
    }
}
