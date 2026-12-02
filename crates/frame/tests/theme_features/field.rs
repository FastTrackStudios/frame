//! A text field: editing by event script, and a page drawing its caret and
//! selection where the glyphs are.

use frame::render::canvas::Cmd;
use frame::theme::runtime::{Edit, FieldKey, Recording, Schema, TextField, Theme, Value};
use kurbo::Affine;

#[test]
fn typing_moving_deleting_and_undo_in_runs() {
    let mut f = TextField::new("Kick");
    assert_eq!(f.selection(), 0..4, "opened to rename: all selected");
    assert_eq!(f.insert("Snare"), Edit::Changed);
    assert_eq!(f.text(), "Snare");
    f.insert(" ");
    f.insert("2");
    assert_eq!(f.key(FieldKey::Left, false), Edit::Moved);
    f.key(FieldKey::WordLeft, true);
    assert_eq!(f.selected(), "Snare ");
    f.key(FieldKey::Backspace, false);
    assert_eq!(f.text(), "2");
    f.key(FieldKey::Undo, false);
    assert_eq!(f.text(), "Snare 2");
    // The typed run "Snare", " ", "2" undoes as one, back to the name.
    f.key(FieldKey::Undo, false);
    assert_eq!(f.text(), "Kick");
    assert_eq!(f.key(FieldKey::Undo, false), Edit::None);
    f.key(FieldKey::Redo, false);
    assert_eq!(f.text(), "Snare 2");
    assert_eq!(
        f.key(FieldKey::Enter, false),
        Edit::Commit("Snare 2".into())
    );
    assert_eq!(f.key(FieldKey::Escape, false), Edit::Cancel);
}

#[test]
fn graphemes_are_never_split_and_lines_stay_one_line() {
    let mut f = TextField::new("");
    f.insert("e\u{301}👍🏽!");
    f.key(FieldKey::Left, false);
    f.key(FieldKey::Left, false);
    assert_eq!(f.caret(), "e\u{301}".len());
    f.key(FieldKey::Backspace, false);
    assert_eq!(f.text(), "👍🏽!");
    f.insert("a\nb");
    assert_eq!(f.text(), "a b👍🏽!", "a single line turns breaks to spaces");
    let mut m = TextField::new("").multiline();
    m.insert("a\nb");
    m.key(FieldKey::Home, false);
    assert_eq!(m.caret(), 2);
    m.key(FieldKey::Enter, false);
    assert_eq!(m.text(), "a\n\nb");
}

#[test]
fn clipboard_and_composition_go_through_the_host() {
    let mut f = TextField::new("Bass DI");
    f.key(FieldKey::SelectAll, false);
    assert_eq!(f.key(FieldKey::Copy, false), Edit::Copy("Bass DI".into()));
    f.key(FieldKey::End, false);
    f.key(FieldKey::WordLeft, true);
    assert_eq!(f.key(FieldKey::Cut, false), Edit::Copy("DI".into()));
    assert_eq!(f.text(), "Bass ");
    f.insert("Amp"); // a paste
    // An IME composes "にほ", then settles on "日本".
    f.compose("にほ", "にほ".len());
    assert!(f.is_composing());
    assert_eq!(f.shown(), "Bass Ampにほ");
    assert_eq!(
        f.key(FieldKey::Backspace, false),
        Edit::None,
        "the IME has the keys"
    );
    f.insert("日本");
    assert_eq!(f.text(), "Bass Amp日本");
    assert!(!f.is_composing());
}

const PAGE: &str = r##"<Document>
  <Page name="field.text">
    <Frame name="Field" w=160 h=22 fill="#111111" clip>
      <Rectangle name="Selection" x=6 y=4 w=1 h=14 fill="#3b82f680" bind:x="6 + field.sel_x" bind:w="field.sel_w" bind:visible="field.sel_w > 0" />
      <Text name="@text" x=5 y=4 w=150 h=14 size=11 bind:text="field.text" bind:visible="!field.empty">x</Text>
      <Text name="Placeholder" x=5 y=4 w=150 h=14 size=11 fill="#777777" bind:visible="field.empty">Search</Text>
      <Rectangle name="Caret" x=6 y=4 w=1 h=14 fill="#ffffff" bind:x="6 + field.caret_x" bind:visible="field.focused" />
    </Frame>
  </Page>
</Document>
"##;

#[test]
fn a_page_draws_the_caret_and_selection_where_the_glyphs_are() {
    let schema = [
        "field.text",
        "field.caret_x",
        "field.sel_x",
        "field.sel_w",
        "field.empty",
        "field.focused",
    ]
    .iter()
    .fold(Schema::new(), |s, f| s.field(f));
    let theme = Theme::from_markup(PAGE, schema, None).expect("compiles");
    let mut f = TextField::new("Lead vocal");
    f.click(4, false);
    f.key(FieldKey::WordRight, true);
    let v = f.view(&theme, 11.0, None);
    assert_eq!(v.text, "Lead vocal");
    assert!((v.sel_x - theme.text_width("Lead", 11.0, None)).abs() < 1e-9);
    assert!((v.caret_x - theme.text_width("Lead vocal", 11.0, None)).abs() < 1e-9);
    let values = vec![
        Value::text(&v.text),
        Value::Num(v.caret_x),
        Value::Num(v.sel_x),
        Value::Num(v.sel_w),
        Value::Bool(v.empty),
        Value::Bool(true),
    ];
    let mut rec = Recording::new();
    theme.record(
        "field.text",
        (160.0, 22.0),
        &values,
        &mut rec,
        Affine::IDENTITY,
    );
    let rects: Vec<kurbo::Rect> = rec
        .cmds
        .iter()
        .filter_map(|c| match c {
            Cmd::FillRect {
                transform, rect, ..
            } => Some(transform.transform_rect_bbox(rect.rect())),
            _ => None,
        })
        .collect();
    // Ground, selection, caret.
    assert_eq!(rects.len(), 3, "{rects:?}");
    assert!(
        (rects[1].x0 - (6.0 + v.sel_x)).abs() < 1e-9 && (rects[1].width() - v.sel_w).abs() < 1e-9
    );
    assert!((rects[2].x0 - (6.0 + v.caret_x)).abs() < 1e-9);
    // A press half-way into "vocal"'s "c" puts the caret before or after it.
    let at = f.index_at(
        &theme,
        11.0,
        None,
        theme.text_width("Lead vo", 11.0, None) + 0.4,
    );
    assert_eq!(at, "Lead vo".len());
    f.select_word(1);
    assert_eq!(f.selected(), "Lead");
}
