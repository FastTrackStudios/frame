//! Sizing a page to its text: `hug` texts and frames, `Theme::measure`,
//! `truncate`, `text_width(…)`.

use frame::render::canvas::Cmd;
use frame::theme::runtime::{Recording, Schema, Theme, Value};
use kurbo::Affine;

const PAGES: &str = r##"<Document>
  <Page name="chip">
    <Frame name="Chip" w=40 h=18 layout="row" hug="main" gap=4 padding="0 5" align="center" radius=4 fill="#333333">
      <Text name="Label" hug w=20 h=14 size=9 weight=600 bind:text="chip.label">x</Text>
      <Rectangle name="Icon" w=10 h=10 fill="#ffffff" />
    </Frame>
  </Page>
  <Page name="name">
    <Frame name="Row" w=80 h=16>
      <Text name="Name" w=60 h=14 size=11 truncate="end" bind:text="chip.label">x</Text>
      <Text name="File" y=16 w=60 h=14 size=11 truncate="middle" bind:text="chip.label">x</Text>
    </Frame>
  </Page>
  <Page name="tag">
    <Frame name="Tag" w=100 h=16>
      <Rectangle name="Back" w=10 h=16 fill="#222222" bind:w="text_width(chip.label, 9, 600) + 10" />
    </Frame>
  </Page>
</Document>
"##;

fn theme() -> Theme {
    Theme::from_markup(PAGES, Schema::new().field("chip.label"), None).expect("compiles")
}

fn label(s: &str) -> Vec<Value> {
    vec![Value::text(s)]
}

/// The text runs and the filled rectangles a record paints.
fn record(theme: &Theme, role: &str, size: (f64, f64), fields: &[Value]) -> Recording {
    let mut rec = Recording::new();
    assert!(theme.record(role, size, &fields.to_vec(), &mut rec, Affine::IDENTITY));
    rec
}

fn runs(rec: &Recording) -> Vec<frame::render::canvas::TextRun> {
    rec.cmds
        .iter()
        .filter_map(|c| match c {
            Cmd::Text { run, .. } => Some(run.clone()),
            _ => None,
        })
        .collect()
}

fn rects(rec: &Recording) -> Vec<kurbo::Rect> {
    rec.cmds
        .iter()
        .filter_map(|c| match c {
            Cmd::FillRect {
                transform, rect, ..
            } => Some(transform.transform_rect_bbox(rect.rect())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_hugging_page_measures_as_wide_as_its_text() {
    let theme = theme();
    let text = |s: &str| theme.text_width(s, 9.0, Some(600.0));
    let short = theme.measure("chip", &label("Am")).expect("a role");
    let long = theme.measure("chip", &label("Cmaj7/G")).expect("a role");
    // padding 5 + (text + 1 px each side) + gap 4 + icon 10 + padding 5.
    assert!(
        (short.0 - (5.0 + text("Am") + 2.0 + 4.0 + 10.0 + 5.0)).abs() < 1e-9,
        "{short:?}"
    );
    assert!((long.0 - (5.0 + text("Cmaj7/G") + 2.0 + 4.0 + 10.0 + 5.0)).abs() < 1e-9);
    assert!(long.0 > short.0 + 10.0);
    // Height: it hugs along its row only.
    assert_eq!(short.1, 18.0);
    // A page that hugs nothing measures what it was drawn at.
    assert_eq!(theme.measure("name", &label("x")), Some((80.0, 16.0)));
    assert_eq!(theme.measure("nope", &label("x")), None);
}

#[test]
fn drawn_at_its_measure_the_text_fits_and_what_follows_it_moves_up() {
    let theme = theme();
    for s in ["Am", "Cmaj7/G", "A much longer chord name"] {
        let size = theme.measure("chip", &label(s)).unwrap();
        let rec = record(&theme, "chip", size, &label(s));
        let run = runs(&rec).pop().expect("the label");
        assert_eq!(run.text, s);
        let advance = theme.text_width(s, 9.0, Some(600.0));
        assert!(
            (run.width - (advance + 2.0)).abs() < 1e-9,
            "{s}: {}",
            run.width
        );
        // The chip's own fill is the chip; the icon sits after the text.
        let r = rects(&rec);
        assert!((r[0].width() - size.0).abs() < 1e-9, "{r:?}");
        let icon = r[1];
        assert!(
            (icon.x0 - (5.0 + advance + 2.0 + 4.0)).abs() < 1e-9,
            "{s}: {icon:?}"
        );
    }
}

#[test]
fn a_text_too_wide_for_its_box_is_cut_with_an_ellipsis() {
    let theme = theme();
    let long = "A very long track name indeed.wav";
    let rec = record(&theme, "name", (80.0, 32.0), &label(long));
    let r = runs(&rec);
    let (end, middle) = (&r[0], &r[1]);
    assert!(end.text.ends_with('…'), "{}", end.text);
    assert!(end.text.starts_with("A very"), "{}", end.text);
    assert!(middle.text.contains('…'), "{}", middle.text);
    assert!(
        middle.text.starts_with('A') && middle.text.ends_with(".wav"),
        "{}",
        middle.text
    );
    for run in &r {
        let w = theme.text_width(&run.text, 11.0, None);
        assert!(w <= 58.0 + 1e-9, "{} is {w} wide", run.text);
        // As much as fits: one more character would not.
        assert!(run.text.chars().count() > 4);
    }
    // Short enough: left whole.
    let rec = record(&theme, "name", (80.0, 32.0), &label("Kick"));
    assert!(runs(&rec).iter().all(|r| r.text == "Kick"));
}

#[test]
fn a_binding_measures_text_with_text_width() {
    let theme = theme();
    for s in ["A", "Verse 2"] {
        let rec = record(&theme, "tag", (100.0, 16.0), &label(s));
        let back = rects(&rec)[0];
        let want = theme.text_width(s, 9.0, Some(600.0)) + 10.0;
        assert!((back.width() - want).abs() < 1e-9, "{s}: {back:?}");
    }
    // A field with no value: no width to bind, the authored one stays.
    let rec = record(&theme, "tag", (100.0, 16.0), &[Value::Missing]);
    assert_eq!(rects(&rec)[0].width(), 10.0);
}

#[test]
fn hug_and_truncate_round_trip_through_the_markup() {
    let src = r#"<Document><Page name="p"><Text name="T" hug truncate="middle" w=10 h=10>hi</Text></Page></Document>"#;
    let scene = frame::document::text::parse(src, Default::default()).expect("parses");
    let printed = frame::document::text::print(&scene);
    assert!(printed.contains("hug"), "{printed}");
    assert!(printed.contains(r#"truncate="middle""#), "{printed}");
    let again = frame::document::text::parse(&printed, Default::default()).expect("reparses");
    assert_eq!(frame::document::text::print(&again), printed);
    // Off a text, `hug` still needs an auto-layout frame.
    let bad = r#"<Document><Page name="p"><Frame name="F" hug w=10 h=10 /></Page></Document>"#;
    assert!(frame::document::text::parse(bad, Default::default()).is_err());
}
