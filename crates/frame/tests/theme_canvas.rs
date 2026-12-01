//! What a theme's record pass asks of a canvas: rectangles as rectangles,
//! and a page's own clip opened once.

use frame::render::canvas::{Canvas, Cmd, TextRun};
use frame::theme::runtime::{Recording, Schema, Theme, Value};
use kurbo::{Affine, BezPath, RoundedRect, Stroke};
use peniko::{Brush, Fill};

/// An item: a clipping root, a rounded body bound to a colour, a slot, a
/// bound title, and a triangle (a path, never a rectangle).
const ITEM: &str = r##"<Document>
  <Page name="item">
    <Frame name="Item" w=120 h=40 clip>
      <Rectangle name="Ground" w=120 h=40 fill="#101010" />
      <Rectangle name="Body" w=120 h=40 radius=3 bind:w="w" bind:fill="item.color" />
      <Frame name="%wave" x=0 y=14 w=120 h=26 bind:w="w" />
      <Rectangle name="Title" w=120 h=14 bind:w="w" bind:fill="darken(item.color, 0.3)" />
      <Vector name="Fade" w=120 h=40 geometry="M0,0 L20,0 L0,40 Z" bind:fill="item.selected ? #ffffff80 : #00000080" />
      <Rectangle name="Edge" w=120 h=40 radius=3 bind:w="w" stroke="#ffffff" stroke-weight=1 bind:visible="item.selected" />
    </Frame>
  </Page>
</Document>
"##;

fn theme() -> Theme {
    let schema = Schema::new().field("item.color").field("item.selected");
    Theme::from_markup(ITEM, schema, None).expect("compiles")
}

fn values() -> Vec<Value> {
    vec![
        Value::Color(frame::theme::runtime::Rgba::from_hex("#3b82f6").unwrap()),
        Value::Bool(true),
    ]
}

#[test]
fn rectangles_reach_the_canvas_as_rectangles_and_the_roots_clip_opens_once() {
    let theme = theme();
    let mut rec = Recording::new();
    let mut slots = Vec::new();
    theme.record_with(
        "item",
        (90.0, 40.0),
        &values(),
        &mut rec,
        Affine::translate((10.0, 20.0)),
        &mut |canvas: &mut Recording, name, rect| slots.push((name.to_owned(), rect, canvas.len())),
    );
    let count = |pick: fn(&Cmd) -> bool| rec.cmds.iter().filter(|c| pick(c)).count();
    // Ground, body, title: filled rectangles. The edge: a stroked one.
    assert_eq!(count(|c| matches!(c, Cmd::FillRect { .. })), 3, "{rec:#?}");
    assert_eq!(count(|c| matches!(c, Cmd::StrokeRect { .. })), 1);
    // The fade is a path.
    assert_eq!(count(|c| matches!(c, Cmd::Fill { .. })), 1);
    assert_eq!(count(|c| matches!(c, Cmd::Stroke { .. })), 0);
    // The body keeps its corners, at the instance's width.
    let body = rec
        .cmds
        .iter()
        .filter_map(|c| match c {
            Cmd::FillRect { rect, .. } => Some(*rect),
            _ => None,
        })
        .nth(1)
        .expect("the body");
    assert_eq!(body.rect(), kurbo::Rect::new(0.0, 0.0, 90.0, 40.0));
    assert!((body.radii().top_left - 3.0).abs() < 1e-9);

    // One clip around what comes before the slot, one around what comes
    // after: never one a piece. Every push has its pop.
    let pushes = count(|c| matches!(c, Cmd::PushClipRect { .. }));
    assert_eq!(count(|c| matches!(c, Cmd::PushClip { .. })), 0);
    assert_eq!(pushes, 2, "{rec:#?}");
    assert_eq!(count(|c| matches!(c, Cmd::Pop)), pushes);

    // The host draws its slot with nothing of the theme's left open.
    assert_eq!(slots.len(), 1);
    let (name, rect, at) = &slots[0];
    assert_eq!(name, "wave");
    assert_eq!(*rect, kurbo::Rect::new(0.0, 14.0, 90.0, 40.0));
    let before = &rec.cmds[..*at];
    let open = before
        .iter()
        .filter(|c| matches!(c, Cmd::PushClipRect { .. }))
        .count();
    let closed = before.iter().filter(|c| matches!(c, Cmd::Pop)).count();
    assert_eq!(open, closed, "a clip is open around the slot");
}

#[test]
fn without_a_slot_the_whole_page_is_inside_one_clip() {
    let theme = theme();
    let mut rec = Recording::new();
    assert!(theme.record("item", (90.0, 40.0), &values(), &mut rec, Affine::IDENTITY));
    assert!(matches!(rec.cmds.first(), Some(Cmd::PushClipRect { .. })));
    assert!(matches!(rec.cmds.last(), Some(Cmd::Pop)));
    let pushes = rec
        .cmds
        .iter()
        .filter(|c| matches!(c, Cmd::PushClipRect { .. }))
        .count();
    assert_eq!(pushes, 1, "{rec:#?}");
}

/// A canvas that knows only paths, as every canvas written before the
/// rectangle calls does.
#[derive(Default)]
struct PathsOnly {
    fills: Vec<BezPath>,
    strokes: usize,
    clips: Vec<BezPath>,
    depth: i32,
}

impl Canvas for PathsOnly {
    fn fill(&mut self, _: Affine, _: Fill, _: &Brush, _: Option<Affine>, shape: &BezPath) {
        self.fills.push(shape.clone());
    }
    fn stroke(&mut self, _: Affine, _: &Stroke, _: &Brush, _: &BezPath) {
        self.strokes += 1;
    }
    fn push_clip(&mut self, _: Affine, shape: &BezPath) {
        self.clips.push(shape.clone());
        self.depth += 1;
    }
    fn push_opacity(&mut self, _: Affine, _: f32, _: &BezPath) {
        self.depth += 1;
    }
    fn pop(&mut self) {
        self.depth -= 1;
    }
    fn text(&mut self, _: Affine, _: &TextRun) -> bool {
        false
    }
}

#[test]
fn a_canvas_that_knows_only_paths_is_given_the_same_paths_as_before() {
    use kurbo::Shape as _;
    let theme = theme();
    let mut canvas = PathsOnly::default();
    assert!(theme.record(
        "item",
        (90.0, 40.0),
        &values(),
        &mut canvas,
        Affine::IDENTITY
    ));
    assert_eq!(canvas.depth, 0);
    assert_eq!(
        (canvas.fills.len(), canvas.strokes, canvas.clips.len()),
        (4, 1, 1)
    );
    // The rounded body, flattened as it always was.
    let body = RoundedRect::new(0.0, 0.0, 90.0, 40.0, 3.0).to_path(0.05);
    assert_eq!(canvas.fills[1], body);
    assert_eq!(
        canvas.clips[0],
        kurbo::Rect::new(0.0, 0.0, 90.0, 40.0).to_path(0.05)
    );
}
