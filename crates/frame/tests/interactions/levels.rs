//! A compressor's picture: its curve in every mode, what is lit of it, the
//! history behind it, and a meter's range.

use std::sync::Arc;

use frame::surface::proto::{Axis, BUILTIN_CURVES};
use frame::surface::runtime::{CurveInputs, CurveRegistry, FeedValues, Series};

use crate::common::near;

fn levels() -> CurveInputs {
    let axis = Axis::Linear {
        min: -60.0,
        max: 0.0,
    };
    CurveInputs::new(axis)
        .with("threshold", -20.0)
        .with("ratio", 4.0)
        .with("knee", 0.0)
}

fn series(provider: &str, inputs: &CurveInputs, name: &str) -> Option<Series> {
    let all = CurveRegistry::builtin().eval(provider, inputs)?;
    all.into_iter().find(|s| s.name == name)
}

fn at(s: &Series, x: f64) -> f64 {
    let near = |p: &&(f64, f64)| ((p.0 - x).abs() * 1e6) as i64;
    s.points.iter().min_by_key(near).expect("points").1
}

#[test]
fn a_mode_turns_its_own_side_of_the_threshold() {
    // Over it by 20 dB, and under it by 20 dB.
    for (mode, over, under) in [
        (0.0, -15.0, -40.0),
        (1.0, 0.0, -25.0),
        (2.0, 0.0, -60.0 - 40.0),
        (3.0, 60.0, -40.0),
    ] {
        let s = series("comp.transfer", &levels().with("mode", mode), "transfer").expect("a curve");
        near(at(&s, 0.0), over, 0.01);
        near(at(&s, -40.0), under, 0.6);
    }
    let s = series("comp.transfer", &levels().with("range", 6.0), "transfer").expect("a curve");
    near(at(&s, 0.0), -6.0, 0.01);
}

#[test]
fn the_curve_is_lit_up_to_the_level_and_says_what_comes_out() {
    assert_eq!(series("comp.transfer", &levels(), "lit"), None);
    let now = levels().with("level", -10.0).with("reduction", -3.0);
    let lit = series("comp.transfer", &now, "lit").expect("lit");
    let end = lit.points.last().expect("points");
    near(end.0, -10.0, 1e-9);
    near(end.1, -17.5, 1e-9);
    near(
        at(&series("comp.transfer", &now, "now").expect("now"), 0.0),
        -13.0,
        1e-9,
    );
}

#[test]
fn a_history_runs_the_whole_way_across_with_its_beats() {
    let mut inputs = CurveInputs::new(Axis::Linear { min: 0.0, max: 1.0 });
    let feed = |v: &[f64]| FeedValues {
        values: Arc::new(v.to_vec()),
        band: None,
    };
    inputs
        .feeds
        .insert("input".into(), feed(&[-9.0, -8.0, -7.0]));
    inputs.feeds.insert("beats".into(), feed(&[2.0, 0.0, 1.0]));
    let input = series("dynamics.history", &inputs, "input").expect("levels");
    assert_eq!(input.points, [(0.0, -9.0), (0.5, -8.0), (1.0, -7.0)]);
    let across = |name| {
        series("dynamics.history", &inputs, name)
            .expect("beats")
            .points[0]
            .0
    };
    assert_eq!((across("bars"), across("beats")), (0.0, 1.0));
    assert!(
        series("dynamics.history", &inputs, "output")
            .expect("levels")
            .points
            .is_empty()
    );
}

#[test]
fn a_design_can_name_them() {
    let known = |name| BUILTIN_CURVES.iter().any(|(n, _)| *n == name);
    assert!(known("comp.transfer") && known("dynamics.history"));
}
