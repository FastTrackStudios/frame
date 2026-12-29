//! Where handles stand, when a press is a drag, and how far curves reach.

use frame::surface::proto::*;
use frame::surface::runtime::Input;

use crate::common::*;

const CURVE: uuid::Uuid = id(90);

fn face(edit: impl Fn(&mut Control), extra: &str) -> Ui {
    let mut h = handle();
    edit(&mut h);
    let markup = eq_face(&canvas(), &h, &panel(), extra);
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    Ui::new(&markup, eq_catalog())
}

fn half(c: &mut Control) {
    if let ControlKind::Handle { y_map, .. } = &mut c.kind {
        y_map.scale = vec![Share {
            when: Some(Condition::any_of("eq/b{n}_shape", &[1.0])),
            by: 0.5,
        }];
    }
}

#[test]
fn a_handle_at_half_its_value_is_dragged_one_to_one() {
    let mut ui = face(half, "");
    ui.band(1, 632.0, 6.0);
    let full = ui.middle("handle 1").1;
    ui.set("eq/b1_shape", 1.0);
    let (x, y) = ui.middle("handle 1");
    near(H / 2.0 - y, (H / 2.0 - full) / 2.0, 0.5);
    ui.press(x, y);
    ui.drag_to(x, y - 30.0, 6);
    ui.release();
    ui.wait(50.0);
    near(ui.middle("handle 1").1, y - 30.0, 0.5);
}

#[test]
fn an_item_added_at_a_share_stands_where_the_click_was() {
    let mut h = handle();
    half(&mut h);
    let mut c = canvas();
    if let ControlKind::Canvas {
        add: Some(rule), ..
    } = &mut c.kind
    {
        rule.set = vec![Assign::new("eq/b{n}_shape", 1.0)];
    }
    let mut ui = Ui::new(&eq_face(&c, &h, &panel(), ""), eq_catalog());
    ui.click(300.0, 100.0);
    ui.press(300.0, 100.0);
    ui.input(Input::DoubleClick);
    ui.release();
    ui.wait(50.0);
    let (x, y) = ui.middle("handle 1");
    near(x, 300.0, 0.5);
    near(y, 100.0, 0.5);
}

#[test]
fn less_than_the_slop_is_a_click() {
    let mut ui = face(|c| c.interact.as_mut().unwrap().slop = 4.0, "");
    ui.band(1, 632.0, 0.0);
    let (x, y) = ui.middle("handle 1");
    let f = ui.real("eq/b1_freq");
    ui.press(x + 2.0, y);
    ui.drag_to(x + 5.0, y, 3);
    ui.release();
    near(ui.real("eq/b1_freq"), f, 1e-6);
    // Past it, the handle goes on from where it is, without a jump.
    ui.press(x, y);
    ui.hover(x + 5.0, y);
    near(ui.middle("handle 1").0, x, 0.5);
    ui.drag_to(x + 65.0, y, 6);
    ui.release();
    near(ui.middle("handle 1").0, x + 60.0, 0.5);
}

#[test]
fn a_range_grows_at_the_edge_that_is_seen() {
    let mut ui = face(
        |c| {
            c.zoom.as_mut().unwrap().grow = Some(Grow {
                top: 0.2,
                ..Grow::default()
            });
        },
        "",
    );
    ui.set("eq/range", 2.0);
    ui.band(1, 632.0, 0.0);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, 0.21 * H, 8);
    near(ui.real("eq/range"), 2.0, 1e-9);
    ui.drag_to(x, 0.1 * H, 4);
    near(ui.real("eq/range"), 3.0, 1e-9);
    ui.release();
}

#[test]
fn a_narrow_band_is_drawn_to_its_tip() {
    let tip = |samples: Option<u32>| {
        let input = |name: &str| CurveInput::param(format!("b1_{name}"), format!("eq/b1_{name}"));
        let mut c = Control::new(ControlKind::Curve {
            provider: "eq.response".into(),
            inputs: ["freq", "gain", "q"].map(input).to_vec(),
            series: None,
            style: PlotStyle::Line,
            x: hz(),
            y: PlotRange::linear(-30.0, 30.0),
        })
        .slot(SlotRole::Trace, id(91));
        c.samples = samples;
        let line = format!("<Vector id=\"{}\" name=\"line\" w={W} h={H} />", id(91));
        let curve = el(
            "Frame",
            CURVE,
            &format!("name=\"curve\" w={W} h={H}"),
            Some(&c),
            &line,
        );
        let mut ui = face(|_| {}, &curve);
        ui.band(1, 1013.0, 12.0);
        ui.set("eq/b1_q", 40.0);
        let s = ui.rt.curve(frame::document::proto::NodeId(CURVE)).unwrap();
        (
            s.points.iter().map(|p| p.1).fold(0.0, f64::max),
            s.points.len(),
        )
    };
    let gain = {
        let mut ui = face(|_| {}, "");
        ui.band(1, 1013.0, 12.0);
        ui.real("eq/b1_gain")
    };
    let ((rough, n), (exact, m)) = (tip(None), tip(Some(500)));
    assert_eq!((n, m), (256, 501));
    assert!(rough < gain - 0.1, "{rough}");
    near(exact, gain, 0.01);
}

#[test]
fn a_spectrum_goes_on_to_the_edges_of_a_wider_axis() {
    let ends = |to_edges: bool| {
        let mut c = Control::new(ControlKind::Plot {
            style: PlotStyle::Line,
            x: Axis::Log {
                f_min: 10.0,
                f_max: 30_000.0,
            },
            y: PlotRange::linear(-90.0, 0.0),
        })
        .bound(Binding {
            source: Source::Stream {
                id: EntryId::new("eq/spectrum"),
                channel: None,
            },
            ..Binding::param("eq/spectrum")
        })
        .slot(SlotRole::Trace, id(91));
        c.to_edges = to_edges;
        let line = format!("<Vector id=\"{}\" name=\"line\" w={W} h={H} />", id(91));
        let plot = el(
            "Frame",
            CURVE,
            &format!("name=\"plot 2\" w={W} h={H}"),
            Some(&c),
            &line,
        );
        let mut ui = face(|_| {}, &plot);
        ui.rt.apply_frame(
            StreamFrame {
                id: EntryId::new("eq/spectrum"),
                values: vec![-45.0; 64],
            },
            0.0,
        );
        let node = frame::document::proto::NodeId(CURVE);
        let control = ui.rt.surface().controls[&node].clone();
        let points = ui.rt.state(node, &control, 0.0).trace.unwrap().points;
        (points[0], points[points.len() - 1])
    };
    let (first, last) = ends(false);
    assert!(first.0 > 0.05 && last.0 < 0.97);
    let (first, last) = ends(true);
    assert_eq!((first.0, last.0), (0.0, 1.0));
    near(first.1, 0.5, 1e-9);
    near(last.1, 0.5, 1e-9);
}

#[test]
fn an_arc_starts_at_a_value_a_choice_steps_back_and_motions_know_their_item() {
    let mut knob = Control::new(ControlKind::knob())
        .bound(Binding::param("eq/range"))
        .slot(SlotRole::Needle, id(93));
    knob.arc_from = Some(2.0);
    let back = Control::new(ControlKind::Button {
        mode: ButtonMode::Momentary,
    })
    .interacting(Interact {
        press: vec![Command::CycleBack {
            addr: ParamAddr::new("eq/range"),
        }],
        ..Interact::default()
    });
    let needle = el("Frame", id(93), "name=\"n\" w=40 h=40", None, "");
    let repeat = Control::new(ControlKind::Repeat {
        first: 1,
        count: 2,
        used: None,
    });
    let extra = [
        el(
            "Frame",
            id(92),
            "name=\"k\" w=40 h=40",
            Some(&knob),
            &needle,
        ),
        el(
            "Frame",
            id(94),
            "name=\"back\" x=60 w=40 h=40",
            Some(&back),
            "",
        ),
        el(
            "Frame",
            id(95),
            "name=\"lamp {n}\" x=200 w=40 h=40 \
             motion={{\"target\":\"opacity\",\"input\":\"norm(eq/b{n}_gain)\"}}",
            Some(&repeat),
            "",
        ),
    ]
    .concat();
    let mut ui = Ui::new(
        &eq_face(&canvas(), &handle(), &panel(), &extra),
        eq_catalog(),
    );
    let node = frame::document::proto::NodeId(id(92));
    let control = ui.rt.surface().controls[&node].clone();
    let from = ui.rt.state(node, &control, 0.0).arc_from.unwrap();
    near(from, 2.0 / 5.0, 1e-9);

    ui.set("eq/range", 1.0);
    ui.click(80.0, 20.0);
    near(ui.real("eq/range"), 0.0, 1e-9);
    ui.wait(400.0);
    ui.click(80.0, 20.0);
    near(ui.real("eq/range"), 5.0, 1e-9);

    ui.set("eq/b1_gain", 30.0);
    ui.set("eq/b2_gain", -30.0);
    ui.wait(16.0);
    let s = ui.frame();
    near(find(&s, "lamp 1").unwrap().opacity, 1.0, 1e-6);
    near(find(&s, "lamp 2").unwrap().opacity, 0.0, 1e-6);
}

#[test]
fn every_press_is_a_click_or_a_drag() {
    // Clicked, the band goes to 9 dB; past 10 px it is dragged.
    let mut ui = face(
        |c| {
            let i = c.interact.as_mut().unwrap();
            i.slop = 10.0;
            i.press = vec![Command::Set {
                addr: ParamAddr::new("eq/b{n}_gain"),
                value: 9.0,
            }];
        },
        "",
    );
    for (travel, clicked) in [(0.0, true), (6.0, true), (9.5, true), (12.0, false)] {
        ui.band(1, 632.0, 0.0);
        ui.wait(500.0);
        let (x, y) = ui.middle("handle 1");
        let f = ui.real("eq/b1_freq");
        ui.press(x, y);
        ui.hover(x + travel, y);
        ui.hover(x + travel, y);
        ui.release();
        let moved = (ui.real("eq/b1_freq") - f).abs() > 1e-6;
        assert_eq!(ui.real("eq/b1_gain") > 8.9, clicked, "{travel} px");
        assert!(clicked != moved || travel == 12.0);
    }
}

/// The outline and the sweep of colour of the arc of a knob on `eq/range`.
fn arc(turned: f64) -> (String, Vec<f64>) {
    let mut knob = Control::new(ControlKind::Knob {
        sweep_degrees: 270.0,
    })
    .bound(Binding::param("eq/range"))
    .slot(SlotRole::ValueArc, id(93));
    knob.arc_sweeps = true;
    let fills = "fill={[{\"kind\":{\"AngularGradient\":{\"stops\":[{\"position\":0,\"color\":\"#ffffff20\"},{\"position\":1,\"color\":\"#ffffff\"}]}}}]}";
    let stroke = "stroke-weight=4 stroke-dash-offset=2";
    let ring = el(
        "Frame",
        id(93),
        &format!("name=\"arc\" w=40 h=40 radius=1 {fills} {stroke}"),
        None,
        "",
    );
    let face = el("Frame", id(92), "name=\"k\" w=40 h=40", Some(&knob), &ring);
    let mut ui = Ui::new(
        &eq_face(&canvas(), &handle(), &panel(), &face),
        eq_catalog(),
    );
    ui.set("eq/range", turned);
    let scene = ui.frame();
    let node = scene
        .node(frame::document::proto::NodeId(id(93)))
        .expect("the arc");
    let frame::document::proto::PaintKind::AngularGradient { stops, .. } = &node.fills[0].kind
    else {
        panic!("a sweep");
    };
    (
        format!("{:?}", node.fill_geometry),
        stops.iter().map(|s| s.position * 360.0).collect(),
    )
}

#[test]
fn an_arcs_colour_runs_to_the_value_and_its_ends_go_past_it() {
    // The whole way: 270 degrees, the gap's middle where the colour starts.
    let (_, stops) = arc(5.0);
    near(stops[0], 45.0, 1e-6);
    near(stops[1], 315.0, 1e-6);
    // Two fifths of it: as bright at its end.
    let (outline, stops) = arc(2.0);
    near(stops[1] - stops[0], 108.0, 1e-6);
    assert!(outline.contains(" Q "), "round ends: {outline}");
}
