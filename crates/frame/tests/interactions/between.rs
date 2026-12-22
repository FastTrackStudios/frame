//! The region between two curves, and a curve moved by a live reading.

use crate::common::*;
use frame::document::proto::NodeKind;
use frame::surface::proto::*;

const REACH: uuid::Uuid = id(30);
const LIVE: uuid::Uuid = id(32);

fn band_curve(series: &str, extra: Vec<CurveInput>) -> Control {
    let mut inputs: Vec<CurveInput> = ["freq", "gain", "q", "shape", "dyn_range"]
        .iter()
        .map(|k| CurveInput::param(format!("b1_{k}"), format!("eq/b1_{k}")))
        .collect();
    inputs.extend(extra);
    Control::new(ControlKind::Curve {
        provider: "eq.response".into(),
        inputs,
        series: Some(series.into()),
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-12.0, 12.0),
    })
}

fn catalog() -> Catalog {
    let mut c = eq_catalog();
    c.streams
        .push(frame::surface::kit::viz::catalog::eq_live_streams("eq", 1).remove(0));
    c
}

fn face() -> String {
    let mut reach = band_curve("b1", Vec::new()).slot(SlotRole::Area, id(31));
    reach.between = Some(CurveRef::series("b1_dyn"));
    let live = band_curve(
        "b1_live",
        vec![CurveInput::stream("b1_live_gain", "eq/b1_live")],
    )
    .slot(SlotRole::Trace, id(33));
    let layer = |i, name: &str, c: &Control, v, look: &str| {
        el(
            "Frame",
            i,
            &format!("name=\"{name}\" w={W} h={H}"),
            Some(c),
            &el(
                "Vector",
                v,
                &format!("name=\"{name} shape\" w={W} h={H} {look}"),
                None,
                "",
            ),
        )
    };
    let extra = layer(REACH, "reach", &reach, id(31), "fill=\"#ffffff30\"")
        + &layer(LIVE, "live", &live, id(33), "stroke=\"#ffffff\"");
    eq_face(&canvas(), &handle(), &panel(), &extra)
}

fn ui() -> Ui {
    assert_eq!(errors(&face(), &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&face(), catalog());
    ui.band(1, 1000.0, 3.0);
    ui.set("eq/b1_shape", 0.0);
    ui
}

/// The points of a drawn outline (`M x y L x y …`), px.
fn outline(ui: &Ui, name: &str) -> Vec<(f64, f64)> {
    let s = ui.frame();
    let n = find(&s, name).unwrap();
    if !n.visible {
        return Vec::new();
    }
    assert_eq!(n.kind, NodeKind::Vector);
    let nums: Vec<f64> = n.fill_geometry[0]
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    nums.chunks(2).map(|c| (c[0], c[1])).collect()
}

/// px down the plot of `db`.
fn y(db: f64) -> f64 {
    (12.0 - db) / 24.0 * H
}

fn at_1k(points: &[(f64, f64)]) -> (f64, f64) {
    let x = hz().to_unit(1000.0) * W;
    let near = points.iter().filter(|p| (p.0 - x).abs() < 2.0).map(|p| p.1);
    near.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

#[test]
fn fills_from_the_band_to_the_end_of_its_dynamic_range() {
    let mut ui = ui();
    ui.set("eq/b1_dyn_range", -6.0);
    let (top, bottom) = at_1k(&outline(&ui, "reach shape"));
    near(top, y(3.0), 0.5);
    near(bottom, y(-3.0), 0.5);
    // Turning the range moves the far edge.
    ui.set("eq/b1_dyn_range", 6.0);
    let (top, bottom) = at_1k(&outline(&ui, "reach shape"));
    near(top, y(9.0), 0.5);
    near(bottom, y(3.0), 0.5);
}

#[test]
fn with_no_range_there_is_no_region() {
    let mut ui = ui();
    ui.set("eq/b1_dyn_range", 0.0);
    assert!(outline(&ui, "reach shape").is_empty());
}

#[test]
fn the_live_curve_follows_the_feed() {
    let mut ui = ui();
    assert!(outline(&ui, "live shape").is_empty(), "nothing fed yet");
    let feed = |ui: &mut Ui, db: f64| {
        let frame = StreamFrame {
            id: EntryId::new("eq/b1_live"),
            values: vec![db],
        };
        ui.rt.apply_frame(frame, ui.t);
    };
    for db in [0.0, -2.0, -4.5] {
        feed(&mut ui, db);
        near(at_1k(&outline(&ui, "live shape")).0, y(3.0 + db), 0.5);
    }
    // Many readings leave no pile of old curves behind: each is one more
    // evaluation, and asking again is none.
    let before = ui.rt.curve_evaluations();
    for i in 0..50 {
        feed(&mut ui, -f64::from(i) / 10.0);
        ui.frame();
        ui.frame();
    }
    assert_eq!(ui.rt.curve_evaluations() - before, 50);
}

#[test]
fn lint_wants_a_curve_and_an_area() {
    let mut h = handle();
    h.between = Some(CurveRef::series("b1"));
    let found = errors(&eq_face(&canvas(), &h, &panel(), ""), &catalog()).join("\n");
    assert!(found.contains("only a curve"), "{found}");
}
