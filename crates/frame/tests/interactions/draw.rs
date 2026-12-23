//! Freehand drawing on a canvas: the path, its look, where it goes.

use crate::common::*;
use frame::surface::proto::*;
use frame::surface::runtime::curves::{CurveInputs, eq_response};
use frame::surface::runtime::{EngineCall, Key};
use uuid::Uuid;

const PEN: Uuid = id(40);
const BACK: Uuid = id(41);

fn catalog() -> Catalog {
    let mut c = eq_catalog();
    c.params
        .push(ParamInfo::new("eq/drawing", "Draw", Range::default()).toggle());
    c.actions.push(ActionInfo {
        id: EntryId::new("eq/draw"),
        name: "Draw".into(),
        group: None,
    });
    c
}

fn to_engine() -> DrawRule {
    DrawRule {
        when: Some(Condition::on("eq/drawing")),
        action: Some(EntryId::new("eq/draw")),
        then: vec![Command::Set {
            addr: ParamAddr::new("eq/drawing"),
            value: 0.0,
        }],
        dim: vec![Dim {
            node: BACK,
            opacity: 0.25,
        }],
        fade_ms: 100.0,
        max_points: 1024,
        ..DrawRule::default()
    }
}

fn to_bands() -> DrawRule {
    let field = |name: &str, k: &str| FitField {
        name: name.into(),
        addr: ParamAddr::new(format!("eq/b{{n}}_{k}")),
    };
    DrawRule {
        action: None,
        fit: Some(FitRule {
            provider: "eq.bands".into(),
            repeat: BAND,
            max: 0,
            inputs: Vec::new(),
            fields: vec![
                field("freq", "freq"),
                field("gain", "gain"),
                field("q", "q"),
                field("shape", "shape"),
                field("slope_index", "slope"),
            ],
            set: vec![Assign::new("eq/b{n}_on", 1.0)],
            replace: true,
        }),
        ..to_engine()
    }
}

fn markup(rule: DrawRule) -> String {
    let mut c = canvas().slot(SlotRole::Trace, PEN);
    c.draw = Some(rule);
    let extra = el(
        "Frame",
        BACK,
        "name=\"back\" w=100 h=100 fill=\"#fff\"",
        None,
        "",
    ) + &el(
        "Vector",
        PEN,
        &format!("name=\"pen\" w={W} h={H} stroke=\"#ffffff\""),
        None,
        "",
    );
    eq_face(&c, &handle(), &panel(), &extra)
}

fn face(rule: DrawRule) -> Ui {
    let m = markup(rule);
    assert_eq!(errors(&m, &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&m, catalog());
    ui.band(1, 632.0, 0.0);
    ui
}

fn drawn(ui: &Ui) -> Vec<(EntryId, Vec<PathPoint>)> {
    ui.calls
        .iter()
        .filter_map(|c| match c {
            EngineCall::Draw { action, path } => Some((action.clone(), path.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_path_is_drawn_live_and_leaves_as_one_edit_in_axis_units() {
    let mut ui = face(to_engine());
    ui.set("eq/drawing", 1.0);
    // Right over a band: it is drawn over, not dragged.
    let (hx, hy) = ui.middle("handle 1");
    ui.press(hx, hy);
    assert!(ui.rt.is_drawing());
    ui.drag_to(hx + 200.0, 75.0, 20);
    let pen = ui.frame();
    let pen = find(&pen, "pen").unwrap();
    assert!(pen.visible && pen.fill_geometry[0].len() > 100);
    // The rest has faded by now.
    near(ui.shown(BACK).unwrap().2, 0.25, 1e-9);
    assert!(drawn(&ui).is_empty(), "nothing goes out before the end");

    ui.release();
    let paths = drawn(&ui);
    assert_eq!(paths.len(), 1);
    let (action, path) = &paths[0];
    assert_eq!(action.0, "eq/draw");
    let (a, b) = (path[0], path[path.len() - 1]);
    near(a.x, hz().from_unit(hx / W), 1.0);
    near(a.y, 0.0, 0.2);
    near(b.x, hz().from_unit((hx + 200.0) / W), 5.0);
    near(b.y, 6.0, 0.1);
    assert!(path.windows(2).all(|w| w[0].x < w[1].x));
    near(ui.real("eq/b1_gain"), 0.0, 1e-6);
    // One stroke, and the mode is off again; the rest comes back.
    near(ui.real("eq/drawing"), 0.0, 1e-9);
    ui.wait(50.0);
    let o = ui.shown(BACK).unwrap().2;
    assert!(o > 0.3 && o < 0.95, "{o}");
    ui.wait(100.0);
    near(ui.shown(BACK).unwrap().2, 1.0, 1e-9);
    assert!(!find(&ui.frame(), "pen").unwrap().visible);
}

#[test]
fn drawing_back_takes_back_and_the_other_way_works() {
    let mut ui = face(to_engine());
    ui.set("eq/drawing", 1.0);
    ui.press(600.0, 150.0);
    ui.drag_to(200.0, 100.0, 40);
    ui.drag_to(300.0, 200.0, 10);
    ui.release();
    let path = &drawn(&ui)[0].1;
    assert!(path.windows(2).all(|w| w[0].x < w[1].x), "left to right");
    near(path[0].x, hz().from_unit(300.0 / W), 2.0);
    near(path[0].y, -4.0, 0.3);
    near(path[path.len() - 1].x, hz().from_unit(600.0 / W), 5.0);
}

#[test]
fn escape_and_a_lost_pointer_drop_it() {
    let mut ui = face(to_engine());
    ui.set("eq/drawing", 1.0);
    ui.press(100.0, 100.0);
    ui.drag_to(300.0, 100.0, 10);
    assert!(ui.key(Key::Escape));
    ui.release();
    assert!(drawn(&ui).is_empty());
    ui.press(100.0, 100.0);
    ui.drag_to(300.0, 100.0, 10);
    let t = ui.t;
    ui.input(frame::surface::runtime::Input::Cancel { t });
    assert!(drawn(&ui).is_empty() && !ui.rt.is_drawing());
    near(ui.real("eq/drawing"), 1.0, 1e-9);
}

#[test]
fn a_chord_draws_on_empty_space_only() {
    let mut rule = to_engine();
    rule.when = None;
    rule.chord = Some(Chord::COMMAND);
    let mut ui = face(rule);
    ui.press(100.0, 100.0);
    assert!(!ui.rt.is_drawing());
    ui.release();
    ui.mods.alt = true;
    ui.press(100.0, 100.0);
    assert!(ui.rt.is_drawing());
    ui.drag_to(200.0, 120.0, 10);
    ui.release();
    assert_eq!(drawn(&ui).len(), 1);
    let (hx, hy) = ui.middle("handle 1");
    ui.press(hx, hy);
    assert!(!ui.rt.is_drawing(), "a band is still a band");
}

#[test]
fn a_long_scribble_stays_small() {
    let mut rule = to_engine();
    rule.mode = DrawMode::Free;
    rule.max_points = 64;
    let mut ui = face(rule);
    ui.set("eq/drawing", 1.0);
    ui.press(400.0, 150.0);
    for i in 0..2000 {
        let a = f64::from(i) / 20.0;
        ui.hover(400.0 + 100.0 * a.cos(), 150.0 + 100.0 * a.sin());
    }
    ui.release();
    let n = drawn(&ui)[0].1.len();
    assert!((32..=64).contains(&n), "{n}");
}

/// What the bands in use add up to at `f`, dB.
fn response(ui: &Ui, f: &[f64]) -> Vec<f64> {
    let mut i = CurveInputs::new(hz());
    for n in 1..=BANDS {
        for (k, arg) in [
            ("used", "used"),
            ("freq", "freq"),
            ("gain", "gain"),
            ("q", "q"),
            ("shape", "shape"),
            ("slope", "slope_index"),
        ] {
            i = i.with(&format!("b{n}_{arg}"), ui.real(&format!("eq/b{n}_{k}")));
        }
    }
    let sum = eq_response(&i).remove(0).points;
    f.iter()
        .map(|f| sum[sum.partition_point(|p| p.0 < *f).min(sum.len() - 1)].1)
        .collect()
}

#[test]
fn a_drawn_curve_becomes_the_bands_that_make_it() {
    let mut ui = face(to_bands());
    ui.set("eq/drawing", 1.0);
    // Draw a real response: a low shelf, a dip and a broad lift.
    let shape = |f: f64| {
        let i = CurveInputs::new(Axis::Linear {
            min: f,
            max: f + 1e-3,
        });
        let i = [
            ("b1_freq", 120.0),
            ("b1_gain", 5.0),
            ("b1_q", 0.7),
            ("b1_shape", 1.0),
            ("b2_freq", 900.0),
            ("b2_gain", -7.0),
            ("b2_q", 1.8),
            ("b2_shape", 0.0),
            ("b3_freq", 5000.0),
            ("b3_gain", 4.0),
            ("b3_q", 0.8),
            ("b3_shape", 0.0),
        ]
        .iter()
        .fold(i, |i, (k, v)| i.with(k, *v));
        eq_response(&i)[0].points[0].1
    };
    let y = |x: f64| (12.0 - shape(hz().from_unit(x / W))) / 24.0 * H;
    ui.press(0.5, y(0.5));
    for x in (4..=796).step_by(4) {
        let x = f64::from(x);
        // A hand that shakes by half a pixel.
        ui.hover(x, y(x) + if (x as i64) % 8 == 0 { 0.5 } else { -0.5 });
    }
    let start = std::time::Instant::now();
    ui.release();
    let took = start.elapsed();

    let used: Vec<u32> = (1..=BANDS)
        .filter(|n| ui.real(&format!("eq/b{n}_used")) > 0.5)
        .collect();
    assert!((2..=4).contains(&used.len()), "{used:?}");
    let f: Vec<f64> = (1..40)
        .map(|i| hz().from_unit(f64::from(i) / 40.0))
        .collect();
    let worst = f
        .iter()
        .zip(response(&ui, &f))
        .map(|(f, got)| (got - shape(*f)).abs())
        .fold(0.0, f64::max);
    assert!(worst < 1.5, "off by {worst} dB");
    println!("fitted {} bands, worst {worst:.2} dB, {took:?}", used.len());
}

#[test]
fn an_engine_can_bring_its_own_fitter() {
    let mut rule = to_bands();
    if let Some(f) = &mut rule.fit {
        f.provider = "mine".into();
        f.replace = false;
    }
    let mut ui = Ui::new(&markup(rule), catalog());
    ui.band(1, 632.0, 3.0);
    ui.rt.fits_mut().register("mine", |i| {
        assert_eq!(i.max, 3, "band 1 is taken");
        vec![vec![("freq", i.path[0].x), ("gain", 2.0)]]
    });
    ui.set("eq/drawing", 1.0);
    ui.press(400.0, 100.0);
    ui.drag_to(500.0, 120.0, 10);
    ui.release();
    near(ui.real("eq/b1_gain"), 3.0, 1e-6);
    near(ui.real("eq/b2_gain"), 2.0, 1e-6);
    near(ui.real("eq/b2_used"), 1.0, 1e-9);
}

#[test]
fn points_keeps_the_corners() {
    let path: Vec<PathPoint> = (0..=100)
        .map(|i| f64::from(i) / 100.0)
        .map(|x| PathPoint {
            x,
            y: if x < 0.3 { x } else { 0.3 },
        })
        .collect();
    let axis = Axis::Linear { min: 0.0, max: 1.0 };
    let got = frame::surface::runtime::FitRegistry::builtin()
        .fit(
            "points",
            &frame::surface::runtime::FitInputs {
                path: &path,
                x: &axis,
                y: &axis,
                max: 8,
                values: &Default::default(),
            },
        )
        .unwrap();
    assert_eq!(got.len(), 3);
    near(got[1][0].1, 0.3, 0.011);
}

#[test]
fn lint_says_what_a_rule_is_missing() {
    let found = |rule| errors(&markup(rule), &catalog()).join("\n");
    let none = found(DrawRule::default());
    assert!(
        none.contains("to start") && none.contains("goes nowhere"),
        "{none}"
    );
    let mut r = to_engine();
    r.action = Some(EntryId::new("eq/drw"));
    r.dim[0].node = id(999);
    let bad = found(r);
    assert!(
        bad.contains("eq/drw") && bad.contains("not in the document"),
        "{bad}"
    );
    let mut r = to_bands();
    if let Some(f) = &mut r.fit {
        f.repeat = PLOT;
        f.fields[0].name = "frequency".into();
    }
    let bad = found(r);
    assert!(
        bad.contains("not a repeat") && bad.contains("frequency"),
        "{bad}"
    );
}

#[test]
fn bands_are_fitted_on_an_upside_down_canvas_too() {
    let mut c = canvas().slot(SlotRole::Trace, PEN);
    c.zoom = None;
    if let ControlKind::Canvas { y, .. } = &mut c.kind {
        *y = Axis::Linear {
            min: 12.0,
            max: -12.0,
        };
    }
    c.draw = Some(to_bands());
    let pen = el("Vector", PEN, "name=\"pen\" w=800 h=300", None, "");
    let back = el("Frame", BACK, "name=\"back\" w=9 h=9", None, "");
    let m = eq_face(&c, &handle(), &panel(), &(pen + &back));
    assert_eq!(errors(&m, &catalog()), Vec::<String>::new());
    let scene = frame::document::text::parse(&m, Default::default()).unwrap();
    let said = frame::design::lint::lint(&scene, &catalog(), &Default::default());
    assert!(
        said.iter().any(|i| i.rule == "draw-axis"),
        "it is told that up is down"
    );
    let mut ui = Ui::new(&m, catalog());
    ui.set("eq/drawing", 1.0);
    ui.press(200.0, 150.0);
    for i in 0..=40 {
        let u = f64::from(i) / 40.0;
        ui.hover(
            200.0 + 400.0 * u,
            150.0 - 75.0 * (u * std::f64::consts::PI).sin(),
        );
        ui.wait(8.0);
    }
    ui.release();
    near(ui.real("eq/b1_used"), 1.0, 1e-9);
    assert!(ui.real("eq/b1_gain") < -3.0, "drawn upwards it is a cut");
}

#[test]
fn a_canvas_without_height_is_an_error_and_fits_nothing() {
    use frame::surface::runtime::{FitInputs, FitRegistry};
    let mut c = canvas();
    c.zoom = None;
    if let ControlKind::Canvas { y, .. } = &mut c.kind {
        *y = Axis::Linear { min: 3.0, max: 3.0 };
    }
    c.draw = Some(to_bands());
    let back = el("Frame", BACK, "name=\"back\" w=9 h=9", None, "");
    let found = errors(&eq_face(&c, &handle(), &panel(), &back), &catalog()).join("\n");
    assert!(found.contains("y axis from 3 to 3"), "{found}");

    let path = [(100.0, 1.0), (1000.0, 5.0), (9000.0, 1.0)].map(|(x, y)| PathPoint { x, y });
    let fit = |x: Axis, y: Axis, path: &[PathPoint]| {
        let values = Default::default();
        let i = FitInputs {
            path,
            x: &x,
            y: &y,
            max: 4,
            values: &values,
        };
        FitRegistry::builtin().fit("eq.bands", &i).unwrap().len()
    };
    assert!(fit(hz(), db(12.0), &path) > 0);
    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(fit(hz(), db(bad), &path), 0);
        let mut p = path;
        p[1].y = bad;
        assert_eq!(fit(hz(), db(12.0), &p), 0);
    }
    let backwards = Axis::Log {
        f_min: 20_000.0,
        f_max: 20.0,
    };
    assert_eq!(fit(backwards, db(12.0), &path), 0);
}

/// Bands numbered up to the last number there is.
#[test]
fn the_last_numbers_there_are_do_not_overflow() {
    let bands = "\"first\":1,\"count\":4";
    let markup = markup(to_bands());
    assert!(markup.contains(bands), "{markup}");
    let last = format!("\"first\":{},\"count\":4", u32::MAX - 1);
    let mut ui = Ui::new(&markup.replace(bands, &last), catalog());
    ui.set("eq/drawing", 1.0);
    ui.press(100.0, 150.0);
    ui.drag_to(500.0, 80.0, 20);
    ui.release();
    assert!(!ui.rt.is_drawing());
}
