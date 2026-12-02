//! A bound opacity fades what it is on: a leaf through its own paint, a
//! node with children as one layer.

use frame::render::canvas::Cmd;
use frame::theme::runtime::{Recording, Schema, Theme, Value};
use kurbo::Affine;
use peniko::Brush;

/// The page a host reported: a root and a frame in it, each fading when
/// the person is idle, and a frame at a fixed opacity.
const PAGE: &str = r##"<Document>
  <Page name="selection.time">
    <Frame name="Root" w=100 h=60 bind:w="w" bind:h="h" bind:opacity="person.active ? 1 : 0.45">
      <Frame name="Inner" w=100 h=60 bind:opacity="person.active ? 1 : 0.5"><Rectangle w=100 h=60 fill="#ff0000" /></Frame>
      <Frame name="Fixed" w=100 h=60 opacity=0.3><Rectangle w=100 h=60 fill="#00ff00" /></Frame>
    </Frame>
  </Page>
  <Page name="leaf">
    <Frame name="Root" w=100 h=60>
      <Rectangle name="Body" w=100 h=60 fill="#0000ff" bind:opacity="item.muted ? 0.25 : 1" />
    </Frame>
  </Page>
  <Page name="strip">
    <Frame name="Root" w=20 h=100 bind:opacity="item.muted ? 0.4 : 1">
      <Rectangle name="Ground" w=20 h=100 fill="#202020" />
      <Rectangle name="Level" w=20 h=100 fill="#00ff00" bind:h="ph * meter.level" />
    </Frame>
  </Page>
</Document>
"##;

fn theme() -> Theme {
    let schema = Schema::new()
        .field("person.active")
        .field("item.muted")
        .live("meter.level");
    Theme::from_markup(PAGE, schema, None).expect("compiles")
}

fn values(active: bool, muted: bool) -> Vec<Value> {
    vec![Value::Bool(active), Value::Bool(muted), Value::Num(0.5)]
}

fn record(role: &str, v: &[Value]) -> Recording {
    let mut rec = Recording::new();
    assert!(theme().record(role, (100.0, 60.0), &v.to_vec(), &mut rec, Affine::IDENTITY));
    rec
}

/// The layers a recording opens, as (alpha, how many layers are open
/// around it).
fn layers(rec: &Recording) -> Vec<(f32, usize)> {
    let mut depth = 0;
    let mut out = Vec::new();
    for c in &rec.cmds {
        match c {
            Cmd::PushOpacity { alpha, .. } => {
                out.push((*alpha, depth));
                depth += 1;
            }
            Cmd::PushClip { .. } | Cmd::PushClipRect { .. } => depth += 1,
            Cmd::Pop => depth -= 1,
            _ => {}
        }
    }
    assert_eq!(depth, 0, "every layer is closed");
    out
}

fn alphas(rec: &Recording) -> Vec<f32> {
    rec.cmds
        .iter()
        .filter_map(|c| match c {
            Cmd::FillRect {
                brush: Brush::Solid(c),
                ..
            } => Some(c.components[3]),
            _ => None,
        })
        .collect()
}

#[test]
fn a_bound_opacity_on_a_frame_fades_its_children_as_one_layer_at_the_root_too() {
    let idle = record("selection.time", &values(false, false));
    // The root's layer, and the inner frame's inside it.
    assert_eq!(layers(&idle), [(0.45, 0), (0.5, 1)], "{idle:#?}");
    // Both rectangles are drawn inside the root's layer, at their own
    // alpha: the red opaque (its frame's layer fades it), the green at the
    // fixed 0.3.
    assert_eq!(alphas(&idle), [1.0, 0.3]);
    let root_opens = idle
        .cmds
        .iter()
        .position(|c| matches!(c, Cmd::PushOpacity { .. }))
        .unwrap();
    let first_fill = idle
        .cmds
        .iter()
        .position(|c| matches!(c, Cmd::FillRect { .. }))
        .unwrap();
    assert!(root_opens < first_fill);
    assert!(matches!(idle.cmds.last(), Some(Cmd::Pop)));

    // Active: nothing fades, and no layer is paid for.
    let active = record("selection.time", &values(true, false));
    assert!(layers(&active).is_empty(), "{active:#?}");
    assert_eq!(alphas(&active), [1.0, 0.3]);
}

#[test]
fn a_bound_opacity_on_a_leaf_fades_its_own_paint_without_a_layer() {
    let muted = record("leaf", &values(true, true));
    assert!(layers(&muted).is_empty());
    assert_eq!(alphas(&muted), [0.25]);
    assert_eq!(alphas(&record("leaf", &values(true, false))), [1.0]);
}

#[test]
fn what_moves_every_frame_under_a_faded_frame_fades_with_it() {
    let theme = theme();
    let v = values(true, true);
    let mut rec = Recording::new();
    assert!(theme.record("strip", (20.0, 100.0), &v, &mut rec, Affine::IDENTITY));
    assert_eq!(layers(&rec), [(0.4, 0)], "{rec:#?}");
    let mut live = Recording::new();
    assert!(theme.live("strip", (20.0, 100.0), &v, &mut live, Affine::IDENTITY));
    assert_eq!(layers(&live), [(0.4, 0)], "{live:#?}");
    // Unmuted: the meter is painted bare.
    let mut bare = Recording::new();
    theme.live(
        "strip",
        (20.0, 100.0),
        &values(true, false),
        &mut bare,
        Affine::IDENTITY,
    );
    assert!(layers(&bare).is_empty());
    assert!(!bare.is_empty());
}
