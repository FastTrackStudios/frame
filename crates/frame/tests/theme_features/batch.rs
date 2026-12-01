//! One page over a host's rows: a `Batch` records an instance only when a
//! field it reads changed, culls what is outside the viewport, and draws
//! what `Theme::record` draws.

use frame::theme::runtime::{Batch, Change, Recording, Rgba, Schema, Theme, Value};
use kurbo::{Affine, Point, Rect};

const PAGE: &str = r##"<Document>
  <Page name="note">
    <Frame name="Note" w=20 h=10>
      <Rectangle name="Body" w=20 h=10 radius=2 bind:w="w" bind:fill="note.selected ? #ffffff : note.color" />
      <Rectangle name="Level" w=2 h=10 fill="#ff0000" bind:h="meter * 10" />
      <Frame name="@note" w=20 h=10 bind:w="w" />
    </Frame>
  </Page>
</Document>
"##;

fn theme() -> Theme {
    let schema = Schema::new()
        .field("note.selected")
        .field("note.color")
        .field("unused")
        .live("meter");
    Theme::from_markup(PAGE, schema, None).expect("compiles")
}

fn values(i: usize) -> Vec<Value> {
    vec![
        Value::Bool(i.is_multiple_of(3)),
        Value::Color(Rgba::from_rgba8((i % 255) as u8, 80, 120, 255)),
        Value::Num(0.0),
        Value::Num(0.5),
    ]
}

/// 1,000 notes in a row, 24 px apart.
fn notes(theme: &Theme) -> Batch {
    let mut b = theme.batch("note").expect("a role");
    for i in 0..1000 {
        b.push(
            (20.0, 10.0),
            Affine::translate((i as f64 * 24.0, 0.0)),
            values(i),
        );
    }
    b
}

const VIEW: Rect = Rect::new(0.0, 0.0, 239.0, 10.0);

#[test]
fn only_what_the_viewport_shows_is_recorded_and_only_once() {
    let theme = theme();
    let mut b = notes(&theme);
    let mut rec = Recording::new();
    assert_eq!(b.paint(&theme, &mut rec, VIEW), 10);
    assert_eq!(b.recorded(), 10);
    let first = rec.clone();
    rec.clear();
    assert_eq!(b.paint(&theme, &mut rec, VIEW), 10);
    assert_eq!(b.recorded(), 10, "nothing changed, nothing recorded");
    assert_eq!(rec, first);
    // Scrolled: the newly shown are recorded, the rest replayed.
    rec.clear();
    b.paint(&theme, &mut rec, VIEW + kurbo::Vec2::new(120.0, 0.0));
    assert_eq!(b.recorded(), 15);
}

#[test]
fn a_change_marks_one_instance_and_only_when_the_page_reads_it() {
    let theme = theme();
    let mut b = notes(&theme);
    let mut rec = Recording::new();
    b.paint(&theme, &mut rec, VIEW);
    let slot = |n| theme.schema().slot(n).unwrap();
    assert_eq!(b.set(4, slot("unused"), Value::Num(9.0)), Change::None);
    assert_eq!(
        b.set(4, slot("note.selected"), Value::Bool(false)),
        Change::None,
        "4 % 3 != 0: unchanged"
    );
    assert_eq!(b.set(4, slot("meter"), Value::Num(0.9)), Change::Live);
    assert_eq!(
        b.set(4, slot("note.selected"), Value::Bool(true)),
        Change::Record
    );
    b.paint(&theme, &mut rec, VIEW);
    assert_eq!(b.recorded(), 11);
    // Moving re-records nothing.
    b.place(4, Affine::translate((5.0, 0.0)));
    b.paint(&theme, &mut rec, VIEW);
    assert_eq!(b.recorded(), 11);
    // A new size does.
    b.resize(4, (30.0, 10.0));
    b.paint(&theme, &mut rec, VIEW);
    assert_eq!(b.recorded(), 12);
}

#[test]
fn a_batch_draws_what_record_and_live_draw() {
    let theme = theme();
    let mut b = notes(&theme);
    let slot = theme.schema().slot("note.selected").unwrap();
    b.paint(&theme, &mut Recording::new(), VIEW);
    b.set(2, slot, Value::Bool(true));
    let mut got = Recording::new();
    b.paint(&theme, &mut got, VIEW);
    b.live(&theme, &mut got, VIEW);
    let mut want = Recording::new();
    for i in 0..10 {
        let mut v = values(i);
        if i == 2 {
            v[0] = Value::Bool(true);
        }
        theme.record(
            "note",
            (20.0, 10.0),
            &v,
            &mut want,
            Affine::translate((i as f64 * 24.0, 0.0)),
        );
    }
    for i in 0..10 {
        theme.live(
            "note",
            (20.0, 10.0),
            &values(i),
            &mut want,
            Affine::translate((i as f64 * 24.0, 0.0)),
        );
    }
    assert_eq!(got, want);
}

#[test]
fn a_hit_names_the_instance_and_its_target() {
    let theme = theme();
    let b = notes(&theme);
    assert_eq!(
        b.hit(&theme, Point::new(24.0 * 7.0 + 3.0, 5.0)),
        Some((7, "note".into()))
    );
    assert_eq!(
        b.hit(&theme, Point::new(24.0 * 7.0 + 22.0, 5.0)),
        None,
        "the gap between two"
    );
    assert!(theme.batch("nope").is_none());
}
