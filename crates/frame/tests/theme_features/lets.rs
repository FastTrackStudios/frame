//! `<Let>`: a sub-expression written once, read by name below; the page
//! draws exactly as with the expression written out at each use.

use frame::theme::runtime::{Recording, Schema, Theme, Value};
use kurbo::Affine;

const WITH: &str = r##"<Document>
  <Page name="components">
  <Component name="button" arg:on="false">
    <Let name="lit" value="arg.on ? #f59e0b : #3f3f46" />
    <Rectangle name="Face" w=20 h=20 radius=3 bind:fill="lit" bind:stroke="darken(lit, 0.3)" />
  </Component>
  </Page>
  <Page name="row">
    <Let name="band_h" value="h >= 58 ? 24 : min(24, max(h - 2, 1))" />
    <Let name="band_y" value="h >= 58 ? 6 : clamp((h - band_h) / 2, 1, 6)" />
    <Frame name="Row" w=300 h=70>
      <Let name="btn_h" value="min(band_h, 20)" />
      <Rectangle name="Band" w=300 h=24 fill="#222222" bind:y="band_y" bind:h="band_h" />
      <Instance name="Mute" of="button" w=20 h=20 bind:x="270" bind:y="band_y + (band_h - btn_h) / 2" bind:scale-y="btn_h / 20" arg:on="track.mute" />
      <Text name="Name" x=4 y=4 w=200 h=14 size=11 bind:y="band_y" bind:visible="band_h >= 12" bind:text="track.name">x</Text>
    </Frame>
  </Page>
</Document>
"##;

const WRITTEN_OUT: &str = r##"<Document>
  <Page name="components">
  <Component name="button" arg:on="false">
    <Rectangle name="Face" w=20 h=20 radius=3 bind:fill="arg.on ? #f59e0b : #3f3f46" bind:stroke="darken(arg.on ? #f59e0b : #3f3f46, 0.3)" />
  </Component>
  </Page>
  <Page name="row">
    <Frame name="Row" w=300 h=70>
      <Rectangle name="Band" w=300 h=24 fill="#222222" bind:y="h >= 58 ? 6 : clamp((h - (h >= 58 ? 24 : min(24, max(h - 2, 1)))) / 2, 1, 6)" bind:h="h >= 58 ? 24 : min(24, max(h - 2, 1))" />
      <Instance name="Mute" of="button" w=20 h=20 bind:x="270" bind:y="(h >= 58 ? 6 : clamp((h - (h >= 58 ? 24 : min(24, max(h - 2, 1)))) / 2, 1, 6)) + ((h >= 58 ? 24 : min(24, max(h - 2, 1))) - min(h >= 58 ? 24 : min(24, max(h - 2, 1)), 20)) / 2" bind:scale-y="min(h >= 58 ? 24 : min(24, max(h - 2, 1)), 20) / 20" arg:on="track.mute" />
      <Text name="Name" x=4 y=4 w=200 h=14 size=11 bind:y="h >= 58 ? 6 : clamp((h - (h >= 58 ? 24 : min(24, max(h - 2, 1)))) / 2, 1, 6)" bind:visible="(h >= 58 ? 24 : min(24, max(h - 2, 1))) >= 12" bind:text="track.name">x</Text>
    </Frame>
  </Page>
</Document>
"##;

fn schema() -> Schema {
    Schema::new().field("track.mute").field("track.name")
}

#[test]
fn a_page_with_lets_draws_as_the_page_written_out() {
    let with = Theme::from_markup(WITH, schema(), None).expect("compiles");
    let out = Theme::from_markup(WRITTEN_OUT, schema(), None).expect("compiles");
    for h in [8.0, 14.0, 24.0, 40.0, 58.0, 70.0] {
        for mute in [false, true] {
            let values = vec![Value::Bool(mute), Value::text("Vox")];
            let (mut a, mut b) = (Recording::new(), Recording::new());
            with.record("row", (300.0, h), &values, &mut a, Affine::IDENTITY);
            out.record("row", (300.0, h), &values, &mut b, Affine::IDENTITY);
            assert_eq!(a, b, "at height {h}, mute {mute}");
            assert!(!a.is_empty());
        }
    }
}

#[test]
fn a_let_cannot_take_a_fields_or_a_builtins_name_or_read_the_parents_box() {
    let page = |lets: &str| {
        format!(
            r#"<Document><Page name="p">{lets}<Frame name="F" w=10 h=10 bind:visible="x > 0" /></Page></Document>"#
        )
    };
    for (lets, says) in [
        (
            r#"<Let name="track.mute" value="1" /><Let name="x" value="1" />"#,
            "host field",
        ),
        (
            r#"<Let name="min" value="1" /><Let name="x" value="1" />"#,
            "built-in",
        ),
        (r#"<Let name="x" value="pw / 2" />"#, "pw"),
    ] {
        let err = Theme::from_markup(&page(lets), schema(), None).expect_err(lets);
        let all = err
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains(says), "{lets}: {all}");
    }
    // Out of scope: a let in one page is not in another.
    let src = r#"<Document><Page name="a"><Let name="x" value="1" /><Frame name="F" w=10 h=10 /></Page><Page name="b"><Frame name="G" w=10 h=10 bind:visible="x > 0" /></Page></Document>"#;
    let err = Theme::from_markup(src, schema(), None).expect_err("x is a's");
    assert!(
        err.iter().any(|d| d.to_string().contains("no field `x`")),
        "{err:?}"
    );
}

#[test]
fn lets_round_trip_through_the_markup_and_expressions_print_back() {
    let scene = frame::document::text::parse(WITH, Default::default()).expect("parses");
    let printed = frame::document::text::print(&scene);
    assert!(
        printed.contains(r#"<Let name="band_h" value="h >= 58 ? 24 : min(24, max(h - 2, 1))" />"#),
        "{printed}"
    );
    let again = frame::document::text::parse(&printed, Default::default()).expect("reparses");
    assert_eq!(frame::document::text::print(&again), printed);
    for src in [
        r#"a.b + -3 * (c - 2) / 4 % 5"#,
        r#"!x && y || z ? "say \"hi\"\n" : $tok"#,
        r#"mix(#ff000080, rgb(0, 1, 0), clamp(w / ph, 0, 1)) == #ff0000"#,
        r#"text_width("Am7", 9, 600) + missing"#,
    ] {
        let e = frame::theme::expr::parse(src).expect(src);
        let back = frame::theme::expr::parse(&e.to_string()).expect("prints parseable source");
        assert_eq!(back, e, "{src} → {e}");
    }
}
