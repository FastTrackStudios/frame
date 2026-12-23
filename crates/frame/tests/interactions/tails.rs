//! A spectrum's tail dying away, each frequency at its own rate.

use crate::common::*;
use frame::document::proto::Scene;
use frame::surface::proto::*;
use std::fmt::Write as _;
use uuid::Uuid;

const LINES: u128 = 3;

fn catalog() -> Catalog {
    let mut cat = eq_catalog();
    cat.streams.push(StreamInfo::new(
        "eq/decay",
        "Decay",
        StreamKind::Spectrum {
            bins: 128,
            f_min: 20.0,
            f_max: 20_000.0,
            floor_db: 0.0,
        },
    ));
    cat
}

fn line(series: &str, decay: &[CurveInput], node: Uuid) -> Control {
    let mut inputs = vec![
        CurveInput::feed("spectrum", "eq/spectrum"),
        CurveInput::constant("lines", LINES as f64),
        CurveInput::constant("every", 0.1),
        CurveInput::constant("floor", -90.0),
    ];
    inputs.extend_from_slice(decay);
    Control::new(ControlKind::Curve {
        provider: "spectrum.decay".into(),
        inputs,
        series: Some(series.into()),
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-90.0, 0.0),
    })
    .slot(SlotRole::Trace, node)
}

/// The fading lines, each fainter than the one before.
fn markup(decay: &[CurveInput]) -> String {
    let mut lines = String::new();
    for k in 0..=LINES {
        let series = if k == 0 {
            "held".to_owned()
        } else {
            format!("tail{k}")
        };
        let trace = id(80 + k);
        let path = el(
            "Vector",
            trace,
            &format!(
                "name=\"{series}\" w={W} h={H} stroke=\"#ffffff\" opacity={}",
                1.0 - k as f64 * 0.25
            ),
            None,
            "",
        );
        let _ = write!(
            lines,
            "{}",
            el(
                "Frame",
                id(70 + k),
                &format!("name=\"line {series}\" w={W} h={H}"),
                Some(&line(&series, decay, trace)),
                &path,
            )
        );
    }
    eq_face(&canvas(), &handle(), &panel(), &lines)
}

fn feed(ui: &mut Ui, id: &str, level: impl Fn(f64) -> f64) {
    let values = (0..128).map(|i| level((i as f64 + 0.5) / 128.0)).collect();
    let id = EntryId::new(id);
    ui.rt.apply_frame(StreamFrame { id, values }, ui.t);
}

/// The dB drawn by line `name` at `u` across the plot.
fn level(s: &Scene, name: &str, u: f64) -> f64 {
    let n = find(s, name).unwrap();
    let path = n
        .stroke_geometry
        .first()
        .or_else(|| n.fill_geometry.first())
        .unwrap_or_else(|| panic!("{name} draws nothing"));
    let (_, y) = path
        .split(['M', 'L'])
        .filter_map(|p| {
            let mut xy = p.split_whitespace().map(|v| v.parse::<f64>().ok());
            Some((xy.next()??, xy.next()??))
        })
        .min_by(|a, b| (a.0 - u * W).abs().total_cmp(&(b.0 - u * W).abs()))
        .unwrap();
    -90.0 * y / H
}

/// 0.6 s to fall 60 dB in the lows, 0.2 s in the highs.
fn by_feed() -> [CurveInput; 1] {
    [CurveInput::feed("decay", "eq/decay")]
}

fn rates(u: f64) -> f64 {
    if u < 0.5 { 0.6 } else { 0.2 }
}

#[test]
fn a_tail_falls_behind_the_sound_each_frequency_at_its_own_rate() {
    let m = markup(&by_feed());
    assert_eq!(errors(&m, &catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&m, catalog());
    feed(&mut ui, "eq/decay", rates);
    feed(&mut ui, "eq/spectrum", |_| -10.0);
    let s = ui.frame();
    // While it sounds: the lines step down from it, further in the highs.
    near(level(&s, "held", 0.2), -10.0, 0.1);
    near(level(&s, "tail1", 0.2), -20.0, 0.1);
    near(level(&s, "tail2", 0.2), -30.0, 0.1);
    near(level(&s, "tail1", 0.8), -40.0, 0.1);
    assert!(!ui.rt.transitioning(), "a steady sound leaves it at rest");

    // It stops. The live curve is gone at once; the tail falls behind it.
    feed(&mut ui, "eq/spectrum", |_| -90.0);
    assert!(ui.rt.transitioning());
    ui.wait(100.0);
    let s = ui.frame();
    near(level(&s, "held", 0.2), -20.0, 0.1);
    near(level(&s, "tail1", 0.2), -30.0, 0.1);
    near(level(&s, "held", 0.8), -40.0, 0.1);

    // Silent frames going on coming change nothing about it.
    for _ in 0..10 {
        ui.wait(10.0);
        feed(&mut ui, "eq/spectrum", |_| -90.0);
    }
    let s = ui.frame();
    near(level(&s, "held", 0.2), -30.0, 0.1);
    near(level(&s, "held", 0.8), -70.0, 0.1);

    // Then it is over, and nothing is drawn again for it.
    ui.wait(700.0);
    let s = ui.frame();
    near(level(&s, "held", 0.2), -90.0, 0.1);
    assert!(!ui.rt.transitioning());
    let n = ui.rt.curve_evaluations();
    ui.wait(100.0);
    ui.frame();
    assert_eq!(ui.rt.curve_evaluations(), n);
}

#[test]
fn a_new_sound_lifts_what_is_left() {
    let mut ui = Ui::new(&markup(&by_feed()), catalog());
    feed(&mut ui, "eq/decay", rates);
    feed(&mut ui, "eq/spectrum", |_| -10.0);
    ui.wait(100.0);
    // Louder than what is left in the highs, quieter than in the lows.
    feed(&mut ui, "eq/spectrum", |_| -30.0);
    let s = ui.frame();
    near(level(&s, "held", 0.2), -20.0, 0.1);
    near(level(&s, "held", 0.8), -30.0, 0.1);
}

#[test]
fn the_rates_can_be_a_curve_of_params() {
    // From 0.6 s at 20 Hz to 0.1 s at 20 kHz.
    let points = [
        CurveInput::constant("d1_freq", 20.0),
        CurveInput::constant("d1_time", 0.6),
        CurveInput::constant("d2_freq", 20_000.0),
        CurveInput::constant("d2_time", 0.1),
    ];
    let mut ui = Ui::new(&markup(&points), catalog());
    feed(&mut ui, "eq/spectrum", |_| -10.0);
    feed(&mut ui, "eq/spectrum", |_| -90.0);
    ui.wait(100.0);
    let s = ui.frame();
    near(level(&s, "held", 0.0), -20.0, 0.3);
    // Half-way, the time between them: √(0.6 × 0.1) s.
    near(level(&s, "held", 0.5), -10.0 - 6.0 / 0.06f64.sqrt(), 0.5);
    near(level(&s, "held", 1.0), -70.0, 1.0);
}

#[test]
fn a_tail_without_its_spectrum_is_an_error() {
    let mut m = markup(&by_feed());
    m = m.replace("\"name\":\"spectrum\"", "\"name\":\"sound\"");
    let found = errors(&m, &catalog()).join("\n");
    assert!(found.contains("no input `spectrum`"), "{found}");
}

#[test]
fn a_level_that_is_no_number_does_not_ring() {
    let mut ui = Ui::new(&markup(&by_feed()), catalog());
    feed(&mut ui, "eq/decay", rates);
    for bad in [f64::INFINITY, f64::NAN] {
        feed(&mut ui, "eq/spectrum", |u| {
            if (0.19..0.21).contains(&u) {
                bad
            } else {
                -10.0
            }
        });
        ui.wait(16.0);
        feed(&mut ui, "eq/spectrum", |_| -90.0);
        ui.wait(1000.0);
        near(level(&ui.frame(), "held", 0.2), -90.0, 0.1);
        assert!(!ui.rt.transitioning());
    }
}
