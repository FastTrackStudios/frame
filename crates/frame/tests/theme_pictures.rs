//! A record unit's kept picture is the picture: replaying what a unit
//! painted for the same binding values gives command for command what
//! painting it afresh does.

use frame::render::canvas::Cmd;
use frame::theme::runtime::{Recording, Rgba, Schema, Theme, Value};
use kurbo::Affine;

const SOURCES: &[(&str, &str)] = &[
    ("tokens.frame", include_str!("../benches/pack/tokens.frame")),
    (
        "controls.frame",
        include_str!("../benches/pack/controls.frame"),
    ),
    ("tcp.frame", include_str!("../benches/pack/tcp.frame")),
    (
        "arrange.frame",
        include_str!("../benches/pack/arrange.frame"),
    ),
    ("strip.frame", include_str!("../benches/pack/strip.frame")),
    ("editor.frame", include_str!("../benches/pack/editor.frame")),
];

const FIELDS: &[&str] = &[
    "track.name",
    "track.color",
    "track.mute",
    "track.solo",
    "track.armed",
    "track.selected",
    "track.folder",
    "track.fx",
    "track.volume",
    "track.pan",
    "row.indent",
    "row.number",
    "ui.recording",
    "ui.hover",
    "item.name",
    "item.color",
    "item.selected",
    "item.muted",
    "item.fade_in",
    "item.fade_out",
    "key.black",
    "key.pressed",
    "key.name",
    "note.velocity",
    "note.selected",
];
const LIVE: &[&str] = &["strip.fader", "meter.l", "meter.r"];

fn theme() -> Theme {
    let s = FIELDS.iter().fold(Schema::new(), |s, f| s.field(f));
    let s = LIVE.iter().fold(s, |s, f| s.live(f));
    Theme::from_sources(SOURCES, s, None).expect("the pack compiles")
}

/// Instance `i`'s values: few enough distinct ones that units repeat, and
/// every field changing at its own rate so most combinations turn up.
fn values(i: usize) -> Vec<Value> {
    let hues = ["#3b82f6", "#22c55e", "#eab308"];
    let b = |n: usize| Value::Bool(i.is_multiple_of(n));
    let n = |m: usize, k: f64| Value::Num((i % m) as f64 * k);
    vec![
        Value::text(&format!("Track {}", i % 5)),
        Value::Color(Rgba::from_hex(hues[i % 3]).unwrap()),
        b(2),
        b(3),
        b(5),
        b(7),
        b(4),
        n(3, 1.0),
        n(4, 0.25),
        n(5, 0.2),
        n(3, 12.0),
        Value::text(&format!("{}", i % 4)),
        b(2),
        Value::text(if i.is_multiple_of(6) { "name" } else { "" }),
        Value::text(&format!("Take {}", i % 4)),
        Value::Color(Rgba::from_hex(hues[(i / 2) % 3]).unwrap()),
        b(3),
        b(4),
        n(3, 4.0),
        n(2, 6.0),
        b(2),
        b(5),
        Value::text(if i.is_multiple_of(3) { "C4" } else { "" }),
        n(4, 0.3),
        b(3),
        Value::Num(0.5),
        Value::Num(0.5),
        Value::Num(0.5),
    ]
}

const PAGES: &[(&str, &[(f64, f64)])] = &[
    ("tcp.row", &[(343.0, 70.0), (343.0, 24.0), (300.0, 100.0)]),
    ("arr.item", &[(120.0, 68.0), (25.0, 68.0), (80.0, 20.0)]),
    ("arr.lane", &[(1600.0, 70.0)]),
    ("mcp.strip", &[(86.0, 400.0), (86.0, 250.0)]),
    ("midi.key", &[(64.0, 12.0), (64.0, 8.0)]),
    ("midi.note", &[(40.0, 12.0)]),
];

fn record(theme: &Theme, role: &str, size: (f64, f64), i: usize) -> Recording {
    let mut rec = Recording::new();
    let at = Affine::translate((i as f64 * 3.0, 7.0)) * Affine::scale(1.25);
    assert!(theme.record(role, size, &values(i), &mut rec, at));
    rec
}

/// `rec` with every transform rounded to a billionth.
fn rounded(rec: &Recording) -> Recording {
    let r = |t: &mut Affine| *t = Affine::new(t.as_coeffs().map(|c| (c * 1e9).round() / 1e9));
    let mut out = rec.clone();
    for cmd in &mut out.cmds {
        match cmd {
            Cmd::Fill {
                transform,
                brush_transform,
                ..
            } => {
                r(transform);
                if let Some(t) = brush_transform {
                    r(t);
                }
            }
            Cmd::FillRect {
                transform,
                brush_transform,
                ..
            } => {
                r(transform);
                if let Some(t) = brush_transform {
                    r(t);
                }
            }
            Cmd::Stroke { transform, .. }
            | Cmd::StrokeRect { transform, .. }
            | Cmd::PushClip { transform, .. }
            | Cmd::PushClipRect { transform, .. }
            | Cmd::PushOpacity { transform, .. }
            | Cmd::Glyphs { transform, .. } => r(transform),
            Cmd::Text {
                transform,
                fallback,
                ..
            } => {
                r(transform);
                *fallback = rounded(fallback);
            }
            Cmd::Pop => {}
        }
    }
    out
}

/// The two recordings are command for command the same; the first
/// command that is not is what the failure shows.
///
/// Transforms are compared to a billionth of a pixel: a kept picture is
/// painted at the origin and replayed under the instance's transform, so
/// its matrices are multiplied in another order and can differ in the last
/// bit. Everything else (shapes, brushes, text, order) is exact.
fn same(a: &Recording, b: &Recording, what: &str) {
    let (a, b) = (&rounded(a), &rounded(b));
    if a == b {
        return;
    }
    let at = a
        .cmds
        .iter()
        .zip(&b.cmds)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    panic!(
        "{what}: {} commands kept, {} afresh; command {at} differs:\n kept:   {:?}\n afresh: {:?}",
        a.len(),
        b.len(),
        a.cmds.get(at),
        b.cmds.get(at)
    );
}

#[test]
fn a_kept_picture_is_what_painting_afresh_gives() {
    let kept = theme();
    let fresh = theme();
    fresh.keep_pictures(false);
    let mut compared = 0;
    // Twice over: the second pass replays what the first kept.
    for pass in 0..2 {
        for (role, sizes) in PAGES {
            for &size in *sizes {
                for i in 0..240 {
                    let a = record(&kept, role, size, i);
                    let b = record(&fresh, role, size, i);
                    assert!(!a.is_empty(), "{role} draws something");
                    same(
                        &a,
                        &b,
                        &format!("{role} at {size:?}, instance {i}, pass {pass}"),
                    );
                    compared += 1;
                }
            }
        }
    }
    assert_eq!(compared, 2 * 240 * 12);
}

#[test]
fn a_unit_whose_values_never_repeat_stops_being_kept_and_still_paints_right() {
    let kept = theme();
    let fresh = theme();
    fresh.keep_pictures(false);
    let one = |theme: &Theme, i: usize| {
        let mut v = values(i);
        // A name no other instance has: the name's unit never hits.
        v[14] = Value::text(&format!("Take {i}"));
        let mut rec = Recording::new();
        theme.record("arr.item", (120.0, 68.0), &v, &mut rec, Affine::IDENTITY);
        rec
    };
    // Past the cap (1024 a unit) and round again.
    for i in 0..2600 {
        same(&one(&kept, i), &one(&fresh, i), &format!("instance {i}"));
    }
}
