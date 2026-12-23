//! Curves that read whole feeds: shading where two spectra collide.

use crate::common::*;
use frame::surface::proto::*;
use uuid::Uuid;

const HOLD: Uuid = id(60);
const FILL: Uuid = id(61);

fn collision(a: InputSource) -> Control {
    Control::new(ControlKind::Curve {
        provider: "spectrum.collision".into(),
        inputs: vec![
            CurveInput {
                name: "a".into(),
                source: a,
            },
            CurveInput::feed("b", "eq/sidechain"),
            CurveInput::constant("margin", 10.0),
            CurveInput::constant("threshold", -50.0),
        ],
        series: Some("overlap".into()),
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-90.0, 0.0),
    })
    .slot(SlotRole::Area, FILL)
}

fn markup(c: &Control) -> String {
    let fill = el(
        "Vector",
        FILL,
        &format!("name=\"shade\" w={W} h={H} fill=\"#ff000040\""),
        None,
        "",
    );
    let extra = el(
        "Frame",
        HOLD,
        &format!("name=\"hold\" w={W} h={H}"),
        Some(c),
        &fill,
    );
    eq_face(&canvas(), &handle(), &panel(), &extra)
}

fn feed(ui: &mut Ui, id: &str, level: impl Fn(f64) -> f64) {
    let values = (0..128).map(|i| level((i as f64 + 0.5) / 128.0)).collect();
    let id = EntryId::new(id);
    ui.rt.apply_frame(StreamFrame { id, values }, ui.t);
}

/// The shaded spans, px.
fn spans(ui: &Ui) -> Vec<(f64, f64)> {
    let s = ui.frame();
    let n = find(&s, "shade").unwrap();
    if !n.visible {
        return Vec::new();
    }
    n.fill_geometry[0]
        .split('Z')
        .filter(|r| !r.trim().is_empty())
        .map(|r| {
            let xs: Vec<f64> = r
                .split(['M', 'L'])
                .filter_map(|p| p.split_whitespace().next()?.parse().ok())
                .collect();
            (xs[0], xs[xs.len() - 1])
        })
        .collect()
}

#[test]
fn shades_only_where_both_are_loud_and_close() {
    let m = markup(&collision(InputSource::Feed {
        id: EntryId::new("eq/spectrum"),
    }));
    assert_eq!(errors(&m, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&m, eq_catalog());
    let post = |u: f64| if u < 0.5 { -20.0 } else { -70.0 };
    feed(&mut ui, "eq/spectrum", post);
    assert!(spans(&ui).is_empty(), "one feed collides with nothing");
    let side = |u: f64| {
        if (0.25..0.75).contains(&u) {
            -26.0
        } else {
            -45.0
        }
    };
    feed(&mut ui, "eq/sidechain", side);
    let got = spans(&ui);
    assert_eq!(got.len(), 1, "{got:?}");
    near(got[0].0, 0.25 * W, 8.0);
    near(got[0].1, 0.5 * W, 8.0);
    // Once per new frame, however often it is drawn.
    let n = ui.rt.curve_evaluations();
    ui.frame();
    ui.frame();
    assert_eq!(ui.rt.curve_evaluations(), n);
    feed(&mut ui, "eq/sidechain", |_| -80.0);
    assert!(spans(&ui).is_empty());
    assert_eq!(ui.rt.curve_evaluations(), n + 1);
}

#[test]
fn both_feeds_are_asked_for_as_wide_as_they_are_drawn() {
    let m = markup(&collision(InputSource::Feed {
        id: EntryId::new("eq/spectrum"),
    }));
    let ui = Ui::new(&m, eq_catalog());
    let asked = ui.rt.feed_requests();
    for id in ["eq/spectrum", "eq/sidechain"] {
        assert!(
            asked
                .iter()
                .any(|r| r.id.0 == id && r.options.bins == Some(400))
        );
    }
}

#[test]
fn lint_knows_a_feed_from_a_reading() {
    let mut cat = eq_catalog();
    cat.streams
        .push(StreamInfo::new("eq/gr", "GR", StreamKind::GainReduction));
    let gr = InputSource::Feed {
        id: EntryId::new("eq/gr"),
    };
    let found = errors(&markup(&collision(gr)), &cat).join("\n");
    assert!(found.contains("one value"), "{found}");
    let gone = InputSource::Feed {
        id: EntryId::new("eq/gone"),
    };
    let found = errors(&markup(&collision(gone)), &cat).join("\n");
    assert!(found.contains("eq/gone"), "{found}");
}
