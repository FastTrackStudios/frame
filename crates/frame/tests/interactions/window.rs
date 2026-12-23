//! The part of a frequency axis that is shown: by the wheel, by hand, and
//! what is drawn and dragged in it.

use crate::common::*;
use frame::document::proto::NodeId;
use frame::surface::kit::viz::catalog::eq_streams;
use frame::surface::proto::*;
use frame::surface::runtime::{EngineCall, Input, Key, Modifiers, Surface};
use uuid::Uuid;

const CURVE: Uuid = id(50);
const LINE: Uuid = id(52);

fn window() -> Window {
    Window::new("ui/low", "ui/high")
}

fn catalog() -> Catalog {
    let mut c = eq_catalog();
    let hz = |addr: &str, at: f64| {
        ParamInfo::new(addr, addr, Range::log(20.0, 20_000.0, Unit::Hz)).with_default_real(at)
    };
    c.params
        .extend([hz("ui/low", 20.0), hz("ui/high", 20_000.0)]);
    c
}

fn face(on_canvas: Window) -> (String, Catalog) {
    let (mut c, mut h) = (canvas(), handle());
    c.window = Some(on_canvas);
    h.window = Some(window());
    let mut curve = Control::new(ControlKind::Curve {
        provider: "eq.response".into(),
        inputs: ["freq", "gain", "q"]
            .into_iter()
            .map(|n| CurveInput::param(format!("b1_{n}"), format!("eq/b1_{n}")))
            .collect(),
        series: None,
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-12.0, 12.0),
    })
    .slot(SlotRole::Trace, id(51));
    curve.window = Some(window());
    let mut line = Control::new(ControlKind::Handle {
        x: None,
        y: None,
        wheel: None,
        x_map: HandleAxis::new(hz()).after(&[], 1000.0),
        y_map: HandleAxis::new(db(12.0)),
    });
    line.window = Some(window());
    let extra = format!(
        "{}{}",
        el(
            "Frame",
            CURVE,
            &format!("name=\"curve\" w={W} h={H}"),
            Some(&curve),
            &format!("<Vector id=\"{}\" name=\"trace\" w={W} h={H} />", id(51)),
        ),
        el(
            "Frame",
            LINE,
            &format!("name=\"1 kHz\" w=2 h={H}"),
            Some(&line),
            "",
        ),
    );
    (eq_face(&c, &h, &panel(), &extra), catalog())
}

fn hands() -> Window {
    Window {
        wheel: Some(Chord::NONE),
        pan: Some(Chord::SHIFT),
        drag: Some(Chord::OPTION),
        ..window()
    }
}

fn ui(w: Window) -> Ui {
    let (markup, catalog) = face(w);
    assert_eq!(errors(&markup, &catalog), Vec::<String>::new());
    let mut ui = Ui::new(&markup, catalog);
    ui.band(1, 1000.0, 6.0);
    ui.band(2, 100.0, -3.0);
    ui.wait(16.0);
    ui
}

/// Where `f` is across the plot, px.
fn at(ui: &Ui, f: f64) -> f64 {
    let (lo, hi) = (ui.real("ui/low"), ui.real("ui/high"));
    (f / lo).ln() / (hi / lo).ln() * W
}

fn wheel(ui: &mut Ui, x: f64, notches: f64, mods: Modifiers) -> Vec<EngineCall> {
    ui.hover(x, 280.0);
    let input = Input::Wheel { notches, mods };
    let calls = ui.rt.feed(NodeId(PLOT), input, ui.t);
    ui.echo(calls.clone());
    calls
}

fn trace(ui: &Ui, node: Uuid) -> Vec<(f64, f64)> {
    let c = ui.rt.surface().controls[&NodeId(node)].clone();
    let state = ui.rt.state(NodeId(node), &c, ui.t);
    state.trace.map_or_else(Vec::new, |t| t.points.to_vec())
}

const SHIFT: Modifiers = Modifiers {
    fine: true,
    alt: false,
    option: false,
};

#[test]
fn the_wheel_zooms_about_the_pointer_and_moves_it_along() {
    let mut ui = ui(hands());
    let x = at(&ui, 2000.0);
    wheel(&mut ui, x, 3.0, Modifiers::default());
    near(at(&ui, 2000.0), x, 0.01);
    let octaves = (ui.real("ui/high") / ui.real("ui/low")).log2();
    near(octaves, 1000f64.log2() * 0.8f64.powi(3), 1e-6);
    let (lo, hi) = (ui.real("ui/low"), ui.real("ui/high"));
    wheel(&mut ui, x, 2.0, SHIFT);
    assert!(ui.real("ui/low") < lo);
    near(ui.real("ui/high") / ui.real("ui/low"), hi / lo, 1e-6);
    // To the end of the axis and no further, as wide as it was.
    wheel(&mut ui, x, 100.0, SHIFT);
    near(ui.real("ui/low"), 20.0, 1e-6);
    near(ui.real("ui/high") / 20.0, hi / lo, 1e-6);
    // Never narrower than its least, nor wider than all.
    wheel(&mut ui, x, 100.0, Modifiers::default());
    let octaves = (ui.real("ui/high") / ui.real("ui/low")).log2();
    near(octaves, 1000f64.log2() * 0.05, 1e-6);
    wheel(&mut ui, x, -100.0, Modifiers::default());
    near(ui.real("ui/low"), 20.0, 1e-6);
    near(ui.real("ui/high"), 20_000.0, 1e-3);
}

#[test]
fn a_drag_holds_the_axis_and_a_double_click_shows_it_all() {
    let mut ui = ui(hands());
    ui.mods.option = true;
    let x = at(&ui, 3000.0);
    ui.press(x, 200.0);
    ui.drag_to(x - 60.0, 80.0, 10);
    // What was pressed is under the pointer, closer by e.
    near(at(&ui, 3000.0), x - 60.0, 0.01);
    let octaves = (ui.real("ui/high") / ui.real("ui/low")).log2();
    near(octaves, 1000f64.log2() / 1f64.exp(), 1e-6);
    assert_eq!(open_gestures(&ui.calls).len(), 2);
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
    assert!(ui.rt.selection().is_empty());
    ui.press(400.0, 200.0);
    ui.input(Input::DoubleClick);
    ui.release();
    near(ui.real("ui/low"), 20.0, 1e-6);
    near(ui.real("ui/high"), 20_000.0, 1e-3);
    near(ui.real("eq/b3_used"), 0.0, 1e-9);
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn everything_over_the_axis_goes_with_it() {
    let mut ui = ui(hands());
    ui.set("ui/low", 500.0);
    ui.set("ui/high", 8000.0);
    near(ui.middle("handle 1").0, at(&ui, 1000.0), 0.01);
    near(ui.middle("1 kHz").0, at(&ui, 1000.0), 0.01);
    // The peak of the curve is at its band.
    let points = trace(&ui, CURVE);
    let top = points.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    near(top.0 * W, at(&ui, 1000.0), 3.0);
    assert!(points.iter().all(|p| (0.0..=1.0).contains(&p.0)));
    near(points[0].0, 0.0, 1e-9);
    near(points[points.len() - 1].0, 1.0, 1e-9);
    // The band at 100 Hz is not there, nor under the pointer.
    assert!(find(&ui.frame(), "handle 2").is_none_or(|n| !n.visible));
    assert_eq!(ui.rt.hit(1.0, H / 2.0 + 3.0 * H / 24.0), Some(NodeId(PLOT)));
    // Nor is the line in the way of what is under it.
    assert_eq!(ui.rt.hit(at(&ui, 1000.0), 280.0), Some(NodeId(PLOT)));
    ui.set("ui/low", 2000.0);
    assert!(find(&ui.frame(), "1 kHz").is_none_or(|n| !n.visible));
}

#[test]
fn what_is_dragged_and_added_is_where_the_pointer_is() {
    let mut ui = ui(hands());
    ui.set("ui/low", 500.0);
    ui.set("ui/high", 8000.0);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(at(&ui, 4000.0), y, 8);
    near(ui.real("eq/b1_freq"), 4000.0, 0.5);
    // Past the edge it stays at it, in the hand.
    ui.drag_to(W + 2.0, y, 4);
    near(ui.real("eq/b1_freq"), 8000.0, 0.5);
    assert!(find(&ui.frame(), "handle 1").is_some_and(|n| n.visible));
    // Let go out there it would be gone.
    ui.drag_to(W - 20.0, y, 4);
    ui.release();
    // Clear of the panel of the band that was dragged.
    let x = at(&ui, 700.0);
    ui.press(x, 60.0);
    ui.input(Input::DoubleClick);
    ui.release();
    near(ui.real("eq/b3_used"), 1.0, 1e-9);
    near(ui.real("eq/b3_freq"), 700.0, 0.5);
}

#[test]
fn a_spectrum_is_cut_at_the_edges() {
    let spectrum = id(60);
    let mut plot = Control::new(ControlKind::Plot {
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-100.0, 0.0),
    })
    .bound(Binding::stream("eq/spectrum"));
    plot.window = Some(window());
    let body = el(
        "Frame",
        spectrum,
        &format!("name=\"s\" w={W} h={H}"),
        Some(&plot),
        "",
    );
    let markup = page(&el(
        "Frame",
        id(10),
        &format!("name=\"f\" w={W} h={H}"),
        None,
        &body,
    ));
    let mut c = catalog();
    c.streams = eq_streams("eq", 100);
    let mut ui = Ui::new(&markup, c);
    ui.set("ui/low", 200.0);
    ui.set("ui/high", 2000.0);
    // Level goes up evenly over the octaves.
    let values = (0..100).map(|i| f64::from(i) + 0.5 - 100.0).collect();
    let id = EntryId::new("eq/spectrum");
    ui.rt.apply_frame(StreamFrame { id, values }, ui.t);
    let points = trace(&ui, spectrum);
    assert!(points.len() > 30 && points.len() < 40, "{}", points.len());
    near(points[0].0, 0.0, 1e-9);
    near(points[0].1, 1.0 / 3.0, 1e-6);
    let last = points[points.len() - 1];
    near(last.0, 1.0, 1e-9);
    near(last.1, 2.0 / 3.0, 1e-6);
}

#[test]
fn a_window_that_can_not_be_is_said() {
    let both = Window {
        pan: Some(Chord::NONE),
        high: ParamAddr::new("ui/low"),
        ..hands()
    };
    let (markup, catalog) = face(both);
    let said = errors(&markup, &catalog);
    for part in ["both ends", "both zooms and moves"] {
        assert!(said.iter().any(|s| s.contains(part)), "{part}: {said:?}");
    }
    let mut c = canvas();
    c.window = Some(window());
    let mut h = handle();
    h.window = Some(Window {
        least: 0.0,
        ..hands()
    });
    let said = errors(&eq_face(&c, &h, &panel(), ""), &catalog);
    for part in ["only a canvas", "`least` is 0"] {
        assert!(said.iter().any(|s| s.contains(part)), "{part}: {said:?}");
    }
}

/// Bands at 1 kHz and 100 Hz, both selected, then only 500 Hz to 5 kHz shown.
fn close_up() -> Ui {
    let mut ui = ui(hands());
    let ids = [ui.instance("handle 1"), ui.instance("handle 2")];
    ui.rt.select(&ids);
    ui.set("ui/low", 500.0);
    ui.set("ui/high", 5000.0);
    ui.wait(16.0);
    ui
}

#[test]
fn a_selection_goes_along_outside_the_window_too() {
    let mut ui = close_up();
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, y - 20.0, 4);
    near(ui.real("eq/b1_freq"), 1000.0, 1e-3);
    near(ui.real("eq/b2_freq"), 100.0, 1e-3);
    // An octave up, both of them.
    ui.drag_to(at(&ui, 2000.0), y - 20.0, 8);
    ui.release();
    near(ui.real("eq/b1_freq"), 2000.0, 0.1);
    near(ui.real("eq/b2_freq"), 200.0, 0.1);
    // As far as the axis goes, and no further.
    let (x, y) = ui.middle("handle 1");
    ui.set("eq/b2_freq", 30.0);
    ui.press(x, y);
    ui.drag_to(at(&ui, 600.0), y, 8);
    ui.release();
    near(ui.real("eq/b2_freq"), 20.0, 1e-3);
}

#[test]
fn a_key_moves_what_is_outside_the_window_from_where_it_is() {
    let mut ui = close_up();
    let band = ui.instance("handle 2");
    let gain = ui.real("eq/b2_gain");
    for (key, higher) in [(Key::Up, false), (Key::Right, true)] {
        let mods = Modifiers::default();
        let calls = ui.rt.feed(band, Input::Key { key, mods }, ui.t);
        ui.echo(calls);
        let f = ui.real("eq/b2_freq");
        assert!((99.999..110.0).contains(&f), "{f}");
        assert_eq!(f > 100.01, higher, "{f}");
    }
    assert!(ui.real("eq/b2_gain") > gain);
}

#[test]
fn a_wheel_in_a_drag_is_part_of_it() {
    let mut ui = ui(hands());
    ui.mods.option = true;
    ui.press(400.0, 200.0);
    ui.drag_to(420.0, 180.0, 4);
    let wide = (ui.real("ui/high") / ui.real("ui/low")).ln();
    let input = Input::Wheel {
        notches: 1.0,
        mods: Modifiers::default(),
    };
    let calls = ui.rt.feed(NodeId(PLOT), input, ui.t);
    ui.echo(calls);
    assert_eq!(open_gestures(&ui.calls).len(), 2);
    let closer = (ui.real("ui/high") / ui.real("ui/low")).ln();
    near(closer, wide * 0.8, 1e-6);
    // The drag goes on from there.
    let under = ui.real("ui/low") * ((420.0 / W) * closer).exp();
    ui.drag_to(440.0, 180.0, 4);
    near((ui.real("ui/high") / ui.real("ui/low")).ln(), closer, 1e-6);
    near(at(&ui, under), 440.0, 0.01);
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
}

#[test]
fn a_drag_ends_when_a_new_face_has_no_window() {
    let mut ui = ui(hands());
    ui.mods.option = true;
    ui.press(400.0, 200.0);
    ui.drag_to(420.0, 180.0, 4);
    let plain = eq_face(&canvas(), &handle(), &panel(), "");
    let scene = frame::document::text::parse(&plain, Default::default()).unwrap();
    ui.rt.swap_surface(Surface::from_scene(scene));
    ui.wait(16.0);
    ui.release();
    ui.wait(50.0);
    assert!(open_gestures(&ui.calls).is_empty());
}

/// The host may move the window while a selection is dragged.
#[test]
fn a_selection_keeps_its_ratio_when_the_window_moves_under_it() {
    let mut ui = ui(hands());
    let ids = [ui.instance("handle 1"), ui.instance("handle 2")];
    ui.rt.select(&ids);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x + 40.0, y, 4);
    for (low, high) in [(50.0, 5000.0), (500.0, 20_000.0)] {
        ui.set("ui/low", low);
        ui.set("ui/high", high);
        ui.wait(16.0);
        ui.drag_to(x + 41.0, y, 2);
        ui.drag_to(x + 40.0, y, 2);
        let (first, second) = (ui.real("eq/b1_freq"), ui.real("eq/b2_freq"));
        // Under the pointer, and the other a tenth of it.
        near(at(&ui, first), x + 40.0, 0.01);
        near(second / first, 0.1, 1e-6);
    }
    ui.release();
    assert!(open_gestures(&ui.calls).is_empty());
}

/// A drag up and down only keeps the frequency, wherever the window goes.
#[test]
fn an_upright_drag_is_not_pulled_along_by_the_window() {
    let (mut c, mut h) = (canvas(), handle());
    c.window = Some(hands());
    h.window = Some(window());
    h.interact.as_mut().unwrap().drag = vec![DragRule {
        chord: Chord::NONE,
        mode: DragMode::YOnly,
        when: None,
    }];
    let mut ui = Ui::new(&eq_face(&c, &h, &panel(), ""), catalog());
    ui.band(1, 1000.0, 0.0);
    ui.wait(16.0);
    let (x, y) = ui.middle("handle 1");
    ui.press(x, y);
    ui.drag_to(x, y - 10.0, 4);
    ui.set("ui/low", 2000.0);
    ui.drag_to(x, y - 20.0, 4);
    ui.release();
    near(ui.real("eq/b1_freq"), 1000.0, 1e-3);
    assert!(ui.real("eq/b1_gain") > 0.5);
}
