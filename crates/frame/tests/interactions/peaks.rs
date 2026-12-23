//! A spectrum's peaks: found, marked, grabbed.

use crate::common::*;
use frame::surface::proto::*;
use uuid::Uuid;

const MARK: [Uuid; 3] = [id(50), id(51), id(52)];
const SAYS: [Uuid; 3] = [id(53), id(54), id(55)];
const BINS: usize = 400;

fn rule() -> PeakRule {
    PeakRule {
        delay_ms: 500.0,
        fade_ms: 100.0,
        y: Some(0.0),
        set: vec![Assign::new("eq/b{n}_q", 3.0)],
        others: 0.5,
        ..PeakRule::new("eq/spectrum", -90.0, 0.0)
    }
}

fn markup(rule: PeakRule) -> String {
    let mut c = canvas();
    let mut extra = String::new();
    for i in 0..3 {
        c = c
            .slot(SlotRole::PeakMarker, MARK[i])
            .slot(SlotRole::PeakLabel, SAYS[i]);
        extra += &el(
            "Frame",
            MARK[i],
            &format!("name=\"peak {i}\" w=10 h=10 fill=\"#fff\""),
            None,
            &el(
                "Text",
                SAYS[i],
                &format!("name=\"says {i}\" w=60 h=12"),
                None,
                "?",
            ),
        );
    }
    c.peaks = Some(rule);
    eq_face(&c, &handle(), &panel(), &extra)
}

fn face() -> Ui {
    let m = markup(rule());
    assert_eq!(errors(&m, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&m, eq_catalog());
    ui.band(1, 100.0, 6.0);
    ui
}

/// A frame with a bump per (Hz, dB), over a −80 dB floor.
fn feed(ui: &mut Ui, bumps: &[(f64, f64)]) {
    let values = (0..BINS)
        .map(|i| {
            let u = (i as f64 + 0.5) / BINS as f64;
            bumps
                .iter()
                .map(|(f, db)| db - ((u - hz().to_unit(*f)) * 60.0).powi(2) * 6.0)
                .fold(-80.0, f64::max)
        })
        .collect();
    let id = EntryId::new("eq/spectrum");
    ui.rt.apply_frame(StreamFrame { id, values }, ui.t);
}

const BUMPS: [(f64, f64); 3] = [(400.0, -30.0), (1500.0, -20.0), (6000.0, -45.0)];

fn x_of(f: f64) -> f64 {
    hz().to_unit(f) * W
}

/// The marker drawn nearest `f`: which, where (its middle) and how opaque.
fn marker(ui: &Ui, f: f64) -> Option<(usize, f64, f64, f64)> {
    (0..3)
        .filter_map(|i| ui.shown(MARK[i]).map(|(x, y, o)| (i, x + 5.0, y + 5.0, o)))
        .find(|m| (m.1 - x_of(f)).abs() < 4.0)
}

#[test]
fn resting_on_the_spectrum_marks_its_peaks() {
    let mut ui = face();
    feed(&mut ui, &BUMPS);
    ui.hover(300.0, 250.0);
    ui.wait(400.0);
    assert!(marker(&ui, 1500.0).is_none(), "not yet");
    assert!(ui.rt.transitioning(), "but the host keeps asking");
    ui.wait(150.0);
    let o = marker(&ui, 1500.0).unwrap().3;
    assert!(o > 0.0 && o < 1.0, "fading in: {o}");
    ui.wait(100.0);
    for (f, db) in BUMPS {
        let (i, x, y, o) = marker(&ui, f).unwrap();
        near(x, x_of(f), 1.0);
        near(y, -db / 90.0 * H, 3.0);
        near(o, 1.0, 1e-9);
        let s = ui.frame();
        let text = s.node(frame::document::proto::NodeId(SAYS[i])).unwrap();
        let says = &text.text().unwrap().characters;
        assert!(says.contains("Hz"), "{says}");
    }
    // Off the canvas they go.
    ui.rt.pointer_left(ui.t);
    ui.wait(150.0);
    assert!(marker(&ui, 1500.0).is_none());
    assert!(!ui.rt.transitioning());
}

#[test]
fn a_peak_keeps_its_marker_as_it_moves() {
    let mut ui = face();
    feed(&mut ui, &BUMPS);
    ui.hover(300.0, 250.0);
    ui.wait(700.0);
    let i = marker(&ui, 1500.0).unwrap().0;
    for k in 1..=20 {
        let f = 1500.0 + 40.0 * f64::from(k);
        // Now louder, now quieter than the others.
        let db = if k % 2 == 0 { -20.0 } else { -40.0 };
        feed(&mut ui, &[(400.0, -30.0), (f, db)]);
        ui.wait(16.0);
        assert_eq!(marker(&ui, f).unwrap().0, i);
    }
    ui.wait(8.0);
    feed(&mut ui, &[(400.0, -30.0), (2300.0, -20.0)]);
    ui.wait(8.0);
    assert!(marker(&ui, 6000.0).is_none(), "gone from the feed");
}

#[test]
fn dragging_a_marker_makes_a_band_there_and_drags_it() {
    let mut ui = face();
    feed(&mut ui, &BUMPS);
    ui.hover(300.0, 250.0);
    ui.wait(700.0);
    let (_, x, y, _) = marker(&ui, 1500.0).unwrap();
    ui.hover(x + 3.0, y + 2.0);
    ui.wait(16.0);
    near(marker(&ui, 1500.0).unwrap().3, 1.0, 1e-9);
    near(marker(&ui, 400.0).unwrap().3, 0.5, 1e-9);
    ui.press(x + 3.0, y + 2.0);
    near(ui.real("eq/b2_used"), 0.0, 1e-9);
    ui.drag_to(x + 3.0, y - 48.0, 10);
    // A flat band at the peak, moved by the hand's travel: 50 of 300 px.
    near(ui.real("eq/b2_used"), 1.0, 1e-9);
    near(ui.real("eq/b2_freq"), 1500.0, 20.0);
    near(ui.real("eq/b2_gain"), 4.0, 0.05);
    near(ui.real("eq/b2_q"), 3.0, 0.01);
    ui.release();
    ui.wait(200.0);
    assert!(ui.rt.selection().contains(&ui.instance("handle 2")));
    near(ui.real("eq/b1_gain"), 6.0, 1e-6);
}

#[test]
fn a_click_on_a_marker_makes_nothing_and_elsewhere_the_canvas_is_itself() {
    let mut ui = face();
    feed(&mut ui, &BUMPS);
    ui.hover(300.0, 250.0);
    ui.wait(700.0);
    let (_, x, y, _) = marker(&ui, 1500.0).unwrap();
    ui.click(x, y);
    near(ui.real("eq/b2_used"), 0.0, 1e-9);
    // A marquee over band 1.
    let (hx, hy) = ui.middle("handle 1");
    ui.press(hx - 40.0, hy - 40.0);
    ui.drag_to(hx + 40.0, hy + 40.0, 6);
    ui.release();
    assert_eq!(ui.rt.selection().len(), 1);
}

#[test]
fn the_feed_is_asked_for_and_lint_checks_it() {
    let ui = face();
    let asked = ui.rt.feed_requests();
    assert!(
        asked
            .iter()
            .any(|r| r.id.0 == "eq/spectrum" && r.options.bins == Some(400))
    );
    let mut r = rule();
    r.feed = EntryId::new("eq/spectrm");
    let found = errors(&markup(r), &eq_catalog()).join("\n");
    assert!(found.contains("eq/spectrm"), "{found}");
    let mut c = canvas();
    c.peaks = Some(rule());
    let found = errors(&eq_face(&c, &handle(), &panel(), ""), &eq_catalog()).join("\n");
    assert!(found.contains("PeakMarker"), "{found}");
}

#[test]
fn the_marked_peak_is_part_of_what_is_shown() {
    let mut ui = face();
    feed(&mut ui, &BUMPS);
    ui.hover(x_of(400.0), 290.0);
    ui.wait(800.0);
    ui.hover(x_of(1500.0) - 60.0, 250.0);
    ui.wait(20.0);
    let far = ui.rt.ui_mark();
    let i = marker(&ui, 1500.0).unwrap();
    ui.hover(i.1, i.2);
    assert_ne!(ui.rt.ui_mark(), far, "a host that draws on change draws it");
}
