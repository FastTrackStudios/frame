//! A virtualised list: rows placed by a prefix-sum layout, sticky
//! headers, selection by click and key, only the rows in view painted.

use frame::theme::runtime::{
    List, ListKey, ListLayout, Recording, Row, Schema, Selection, Theme, Value,
};
use kurbo::Rect;
use proptest::prelude::*;

fn naive_visible(h: &[f64], scroll: f64, height: f64) -> std::ops::Range<usize> {
    let mut top = 0.0;
    let mut out: Vec<usize> = Vec::new();
    for (i, &hi) in h.iter().enumerate() {
        if hi > 0.0 && top + hi > scroll.max(0.0) && top < scroll.max(0.0) + height {
            out.push(i);
        }
        top += hi;
    }
    match (out.first(), out.last()) {
        (Some(a), Some(b)) => *a..b + 1,
        _ => 0..0,
    }
}

proptest! {
    #[test]
    fn the_rows_in_view_are_exactly_those_meeting_it(
        h in proptest::collection::vec(prop_oneof![Just(0.0), 1.0f64..60.0], 1..300),
        scroll in 0.0f64..5000.0,
        height in 1.0f64..800.0,
        change in (0usize..300, 0.0f64..80.0),
    ) {
        let mut h = h;
        let mut l = ListLayout::new(h.iter().copied());
        let (i, to) = change;
        if i < h.len() {
            h[i] = to;
            l.set_height(i, to);
        }
        let total: f64 = h.iter().sum();
        prop_assert!((l.total() - total).abs() < 1e-6);
        let want = naive_visible(&h, scroll, height);
        let got = l.visible(scroll, height);
        // Zero-height rows at either end may be counted in; every row that
        // shows is in, and none past them.
        prop_assert!(got.start <= want.start || want.is_empty(), "{got:?} {want:?}");
        prop_assert!(got.end >= want.end, "{got:?} {want:?}");
        for r in got.clone() {
            let top = l.top(r);
            prop_assert!(h[r] == 0.0 || (top + h[r] > scroll && top < scroll + height), "{r} {got:?} {want:?}");
        }
        if let Some(r) = l.row_at(scroll) {
            prop_assert!(l.top(r) <= scroll && scroll < l.top(r) + h[r]);
        }
    }
}

#[test]
fn a_sticky_header_is_pinned_then_pushed_up_by_the_next() {
    // Headers 20 tall at 0 and 5; rows 10 tall.
    let mut l = ListLayout::new([20.0, 10.0, 10.0, 10.0, 10.0, 20.0, 10.0, 10.0]);
    l.set_headers(vec![5, 0]);
    assert_eq!(l.sticky(0.0), None, "in place");
    assert_eq!(l.sticky(15.0), Some((0, 0.0)));
    // The next header (top 60) reaches the pinned one's bottom at 40.
    assert_eq!(l.sticky(50.0), Some((0, -10.0)));
    assert_eq!(l.sticky(65.0), Some((5, 0.0)));
    l.insert(1, [10.0]);
    assert_eq!(l.sticky(75.0), Some((6, 0.0)), "headers move with inserts");
}

#[test]
fn keys_move_the_focus_and_shift_extends_from_the_anchor() {
    let l = ListLayout::uniform(100, 20.0);
    let mut s = Selection::new();
    assert_eq!(
        s.key(ListKey::Down, &l, 200.0, false, false),
        Some(0),
        "first key focuses the first row"
    );
    s.key(ListKey::Down, &l, 200.0, false, false);
    s.key(ListKey::Down, &l, 200.0, true, false);
    s.key(ListKey::Down, &l, 200.0, true, false);
    assert_eq!(s.selected().collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(s.key(ListKey::PageDown, &l, 200.0, false, false), Some(13));
    assert_eq!(s.selected().collect::<Vec<_>>(), vec![13]);
    s.click(20, false, true);
    assert_eq!(s.selected().collect::<Vec<_>>(), vec![13, 20]);
    s.key(ListKey::End, &l, 200.0, false, true);
    assert_eq!(s.focus(), Some(99));
    assert_eq!(
        s.selected().collect::<Vec<_>>(),
        vec![13, 20],
        "ctrl moves focus only"
    );
    s.remove(10..15);
    assert_eq!(s.selected().collect::<Vec<_>>(), vec![15]);
    s.insert(0, 2);
    assert_eq!(s.selected().collect::<Vec<_>>(), vec![17]);
    // The focus kept in view.
    assert_eq!(l.reveal(50, 0.0, 200.0), 820.0);
    assert_eq!(l.reveal(50, 900.0, 200.0), 900.0);
    assert_eq!(l.reveal(50, 1100.0, 200.0), 1000.0);
}

const PAGES: &str = r##"<Document>
  <Page name="row">
    <Frame name="Row" w=200 h=20 bind:fill="row.selected ? #334455 : #111111">
      <Text name="Name" x=4 y=3 w=180 h=14 size=11 truncate="end" bind:w="w - 8" bind:text="row.name">x</Text>
    </Frame>
  </Page>
</Document>
"##;

#[test]
fn only_rows_in_view_are_asked_for_and_a_steady_frame_records_nothing() {
    let theme = Theme::from_markup(
        PAGES,
        Schema::new().field("row.name").field("row.selected"),
        None,
    )
    .expect("compiles");
    let n = 100_000;
    let names: Vec<Value> = (0..n)
        .map(|i| Value::text(&format!("File {i}.wav")))
        .collect();
    let layout = ListLayout::uniform(n, 20.0);
    let mut list = List::new();
    let view = Rect::new(0.0, 0.0, 200.0, 400.0);
    let mut asked = Vec::new();
    for frame in 0..3 {
        let scroll = 10_000.0 + if frame == 2 { 20.0 } else { 0.0 };
        let mut rec = Recording::new();
        let shown = list.paint(&theme, &mut rec, &layout, scroll, view, |i| {
            asked.push(i);
            Row {
                key: i as u64,
                role: "row",
                values: std::slice::from_ref(&names[i]),
            }
        });
        assert_eq!(
            shown,
            (scroll / 20.0) as usize..(scroll / 20.0) as usize + 20
        );
    }
    assert_eq!(asked.len(), 60);
    // Frame 1 recorded 20, frame 2 none, frame 3 the one row scrolled in.
    assert_eq!(list.recorded(), 21);
}
