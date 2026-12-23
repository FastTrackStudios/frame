//! A tint that goes through a gradient.

use crate::common::*;
use frame::document::proto::{Color, NodeId, PaintKind};
use frame::surface::proto::*;

fn stops(shades: bool) -> Vec<Color> {
    let mut c = Control::new(ControlKind::knob())
        .bound(Binding::param("eq/b1_on"))
        .slot(SlotRole::Tint, id(31))
        .slot(SlotRole::Needle, id(31));
    c.tint = vec!["#ff8000".into()];
    c.tint_shades = shades;
    let body = el(
        "Ellipse",
        id(31),
        concat!(
            "name=\"dot\" w=20 h=20 fill={[{\"kind\":{\"LinearGradient\":{\"stops\":[",
            "{\"position\":0,\"color\":\"#ffffff\"},{\"position\":0.5,\"color\":\"#808080\"},",
            "{\"position\":1,\"color\":\"#00000080\"}]}}}]}",
        ),
        None,
        "",
    );
    let markup = page(&el(
        "Frame",
        id(30),
        "name=\"face\" w=40 h=40",
        Some(&c),
        &body.replace("></Ellipse>", " />"),
    ));
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let ui = Ui::new(&markup, eq_catalog());
    let s = ui.frame();
    let fill = &s.node(NodeId(id(31))).unwrap().fills[0].kind;
    let PaintKind::LinearGradient { stops, .. } = fill else {
        panic!("{fill:?}");
    };
    stops.iter().map(|s| s.color).collect()
}

fn same(c: Color, r: f64, g: f64, b: f64, a: f64) {
    for (x, y) in [(c.r, r), (c.g, g), (c.b, b), (c.a, a)] {
        near(x, y, 0.005);
    }
}

#[test]
fn a_gradient_keeps_its_shades_in_the_tint() {
    let s = stops(true);
    same(s[0], 1.0, 0.502, 0.0, 1.0);
    same(s[1], 0.502, 0.252, 0.0, 1.0);
    same(s[2], 0.0, 0.0, 0.0, 0.502);
}

#[test]
fn without_it_a_gradient_stays_as_drawn() {
    let s = stops(false);
    same(s[0], 1.0, 1.0, 1.0, 1.0);
    same(s[1], 0.502, 0.502, 0.502, 1.0);
}
