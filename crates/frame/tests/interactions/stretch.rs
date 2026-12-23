//! A stretch is drawn: on a node with nothing in it as on a container.

use frame::document::proto::NodeId;
use frame::render::{PaintPrimitive, build_scene_primitives};
use frame::surface::proto::*;

use crate::common::*;

const BAR: uuid::Uuid = id(80);

/// The bar's drawn top and bottom, under every group it is in.
fn drawn(ui: &Ui) -> (f64, f64) {
    let scene = ui.frame();
    let mut groups = vec![(1.0, 0.0)];
    for p in build_scene_primitives(&scene, scene.pages()[0]) {
        let (d, ty) = *groups.last().unwrap();
        match p {
            PaintPrimitive::GroupStart { transform: t, .. } => {
                groups.push((d * t.d, d * t.ty + ty));
            }
            PaintPrimitive::GroupEnd { .. } => {
                groups.pop();
            }
            PaintPrimitive::Rect {
                node_id, y, height, ..
            } if node_id == NodeId(BAR) => {
                return (d * y + ty, d * (y + height) + ty);
            }
            _ => {}
        }
    }
    panic!("the bar is not drawn");
}

#[test]
fn a_bar_stretches_from_its_foot() {
    let bar = format!(
        "<Rectangle id=\"{BAR}\" name=\"bar\" x=10 y=20 w=20 h=100 fill=\"#ffffff\" \
         motion={{{{\"target\":\"stretch_y\",\"input\":\"norm(fx/level)\",\"from\":0,\"to\":1,\
         \"pivot\":{{\"x\":0.5,\"y\":1}}}}}} />"
    );
    let face = page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=100 h=200",
        None,
        &bar,
    ));
    let catalog = Catalog {
        id: "test.bar".into(),
        version: 1,
        params: vec![ParamInfo::new("fx/level", "Level", Range::default())],
        ..Catalog::default()
    };
    let mut ui = Ui::new(&face, catalog);
    ui.set("fx/level", 0.25);
    ui.wait(16.0);
    let (top, bottom) = drawn(&ui);
    near(top, 95.0, 1e-6);
    near(bottom, 120.0, 1e-6);
    ui.set("fx/level", 1.0);
    ui.wait(16.0);
    let (top, bottom) = drawn(&ui);
    near(top, 20.0, 1e-6);
    near(bottom, 120.0, 1e-6);
}
