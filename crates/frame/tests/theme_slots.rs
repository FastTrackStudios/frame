//! Host slots' arguments, the fields a role reads, and `luminance`.

use std::collections::BTreeMap;

use frame::theme::expr::parse;
use frame::theme::runtime::{Recording, Rgba, Schema, Theme, Value};
use kurbo::Affine;

const ITEM: &str = r##"<Document>
  <Variables>
    <Var name="item.ink" value="#102030" />
  </Variables>
  <Page name="arr.item">
    <Frame name="Item" w=200 h=40 fill="#202020">
      <Frame name="%wave" x=4 y=4 w=192 h=32 bind:w="w - 8" fill="#000000"
             arg:ink="item.selected ? #ffffff : $item.ink"
             arg:style="\"bars\""
             arg:gain="item.gain * 2"
             arg:peak="item.peak" />
      <Frame name="%plain" x=0 y=0 w=10 h=10 bind:visible="item.selected" />
    </Frame>
  </Page>
  <Page name="arr.lane">
    <Frame name="Lane" w=200 h=40 bind:fill="lane.tint" />
  </Page>
</Document>
"##;

fn schema() -> Schema {
    Schema::new()
        .field("item.selected")
        .field("item.gain")
        .field("item.peak")
        .field("lane.tint")
        .field("never.read")
}

fn fields(selected: bool) -> Vec<Value> {
    vec![
        Value::Bool(selected),
        Value::Num(0.25),
        // The host has no peak yet.
        Value::Missing,
        Value::Color(Rgba::BLACK),
        Value::Missing,
    ]
}

#[test]
fn a_slot_hands_the_host_its_arguments_evaluated_for_the_instance() {
    let theme = Theme::from_markup(ITEM, schema(), None).expect("compiles");
    let slots = theme.slot_list("arr.item", (300.0, 40.0), &fields(false));
    // `%plain` is hidden for an unselected item.
    assert_eq!(slots.len(), 1);
    let wave = &slots[0];
    assert_eq!(wave.name, "wave");
    assert_eq!(wave.rect, kurbo::Rect::new(4.0, 4.0, 296.0, 36.0));
    assert_eq!(wave.color("ink"), Rgba::from_hex("#102030"));
    assert_eq!(wave.arg("style"), Some(&Value::text("bars")));
    assert_eq!(wave.num("gain"), Some(0.5));
    // Missing for this instance: left out, in the order written otherwise.
    assert_eq!(wave.arg("peak"), None);
    let names: Vec<&str> = wave.args.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["ink", "style", "gain"]);

    let selected = theme.slot_list("arr.item", (300.0, 40.0), &fields(true));
    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0].color("ink"), Some(Rgba::WHITE));
    assert!(selected[1].args.is_empty());
}

#[test]
fn record_slots_calls_the_host_at_each_shown_slot_in_paint_order() {
    let theme = Theme::from_markup(ITEM, schema(), None).expect("compiles");
    let mut seen = Vec::new();
    let mut rec = Recording::new();
    let drawn = theme.record_slots(
        "arr.item",
        (200.0, 40.0),
        &fields(true),
        &mut rec,
        Affine::IDENTITY,
        &mut |_, slot| seen.push((slot.name.clone(), slot.color("ink"))),
    );
    assert!(drawn);
    assert_eq!(
        seen,
        [
            ("wave".to_owned(), Some(Rgba::WHITE)),
            ("plain".to_owned(), None)
        ]
    );
    // The same picture `record_with` paints: arguments are data only.
    let mut plain = Recording::new();
    theme.record_with(
        "arr.item",
        (200.0, 40.0),
        &fields(true),
        &mut plain,
        Affine::IDENTITY,
        &mut |_, _, _| {},
    );
    assert_eq!(rec.len(), plain.len());
}

#[test]
fn a_slot_in_a_component_reads_the_components_arguments() {
    let src = r##"<Document>
  <Page name="components">
    <Component name="lamp" w=20 h=20 arg:on="false">
      <Frame name="%glow" w=20 h=20 arg:ink="arg.on ? #ff0000 : #330000" />
    </Component>
  </Page>
  <Page name="row">
    <Frame name="Row" w=100 h=20>
      <Instance name="Lamp" of="lamp" x=10 arg:on="track.mute" />
    </Frame>
  </Page>
</Document>
"##;
    let theme = Theme::from_markup(src, Schema::new().field("track.mute"), None).expect("compiles");
    let ink =
        |on: bool| theme.slot_list("row", (100.0, 20.0), &vec![Value::Bool(on)])[0].color("ink");
    assert_eq!(ink(true), Rgba::from_hex("#ff0000"));
    assert_eq!(ink(false), Rgba::from_hex("#330000"));
}

#[test]
fn a_slot_argument_that_cannot_be_read_fails_the_theme_and_says_where() {
    let src = ITEM.replace("item.gain * 2", "item.nope * 2");
    let errs = Theme::from_markup(&src, schema(), None).expect_err("no such field");
    let all: Vec<String> = errs.iter().map(ToString::to_string).collect();
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(
        all[0].starts_with("arr.item › %wave: arg:gain: the host has no field `item.nope`"),
        "{all:?}"
    );
}

#[test]
fn only_a_slot_a_component_or_an_instance_takes_arguments() {
    let src = ITEM.replace("name=\"%plain\"", "name=\"plain\" arg:ink=\"#fff\"");
    let err = frame::document::text::parse(&src, BTreeMap::new()).expect_err("not a slot");
    assert!(err.to_string().contains("or a host slot"), "{err}");
}

#[test]
fn a_role_says_which_fields_it_reads() {
    let s = schema();
    let theme = Theme::from_markup(ITEM, s.clone(), None).expect("compiles");
    let slot = |n: &str| s.slot(n).unwrap();
    // The bindings' and the slots' arguments', never `never.read`.
    assert_eq!(
        theme.fields_read("arr.item"),
        [slot("item.selected"), slot("item.gain"), slot("item.peak")]
    );
    assert_eq!(theme.fields_read("arr.lane"), [slot("lane.tint")]);
    assert!(theme.fields_read("nope").is_empty());
}

#[test]
fn luminance_is_linear_where_luma_is_not() {
    let eval = |src: &str| {
        let e = parse(src).expect("parses").fold();
        e.constant().and_then(Value::num).expect("a number")
    };
    // Mid-grey: half by luma, a fifth by WCAG's relative luminance.
    assert!((eval("luma(#808080)") - 0.502).abs() < 1e-3);
    assert!((eval("luminance(#808080)") - 0.2159).abs() < 1e-3);
    assert!((eval("luminance(#ffffff)") - 1.0).abs() < 1e-9);
    assert!(eval("luminance(#000000)").abs() < 1e-9);
    // The WCAG habit that tripped a pack: 0.179 is a luminance threshold.
    assert!(eval("luminance(#777777)") > 0.179);
    assert!(eval("luminance(#747474)") < 0.179);
}
