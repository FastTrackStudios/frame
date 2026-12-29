//! What a control shows on the few of its nodes that are drawn is what it
//! shows on them when all of them are.

use std::collections::HashSet;
use std::sync::Arc;

use frame::document::proto::{NodeId, Op, Scene};
use frame::surface::proto::*;
use frame::surface::runtime::Interaction;
use frame::surface::runtime::plot::{Paths, Trace};
use frame::surface::runtime::visual::{ControlState, control_ops};

use crate::common::*;

const LAMPS: u128 = 6;

/// A meter with a ladder of lamps, a bar, a peak and a line over them, all
/// in one colour.
fn meter() -> (Scene, Control) {
    let mut control = Control::new(ControlKind::Meter {
        orientation: Orientation::Vertical,
    });
    let mut body = String::new();
    let mut add = |tag: &str, n: u128, role: SlotRole| {
        control
            .slots
            .extend([role, SlotRole::Tint].map(|role| Slot { role, node: id(n) }));
        let paint = match tag {
            "Vector" => "stroke=\"#ffffff\"",
            _ => "fill=\"#ffffff80\"",
        };
        let attrs = format!("name=\"part {n}\" y={n} w=10 h=40 {paint}");
        body += &el(tag, id(n), &attrs, None, "");
    };
    for n in 0..LAMPS {
        add("Rectangle", 40 + n, SlotRole::Led);
    }
    add("Rectangle", 60, SlotRole::Fill);
    add("Rectangle", 61, SlotRole::PeakHold);
    add("Vector", 62, SlotRole::Trace);
    add("Vector", 63, SlotRole::Area);
    // One that is no longer in the design has no number either.
    control = control.slot(SlotRole::Led, id(99));
    let markup = page(&el(
        "Frame",
        id(30),
        "name=\"meter\" w=40 h=80",
        None,
        &body,
    ));
    let scene = frame::document::text::parse(&markup, Default::default()).expect("the markup");
    (scene, control)
}

fn of(op: &Op) -> NodeId {
    match op {
        Op::Set { id, .. } => *id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn some_of_its_nodes_look_as_they_do_among_all_of_them() {
    let (scene, control) = meter();
    let nodes: Vec<NodeId> = (40..40 + LAMPS)
        .chain(60..64)
        .map(|n| NodeId(id(n)))
        .collect();
    for position in [0.0, 0.3, 0.5, 1.0] {
        let state = ControlState {
            position,
            peak: Some(0.7),
            trace: Some(Trace {
                points: Arc::new(vec![(0.0, 0.1), (0.5, position), (1.0, 0.4)]),
                style: PlotStyle::Line,
                other: None,
                baseline: 0.0,
                marker: None,
                drawn: Paths::default(),
            }),
            ui: Interaction {
                tint: Some(frame::document::proto::Color {
                    r: 1.0,
                    g: 0.5,
                    b: 0.0,
                    a: 1.0,
                }),
                ..Interaction::default()
            },
            ..ControlState::default()
        };
        let ops = |drawn: &dyn Fn(NodeId) -> bool| {
            control_ops(&scene, NodeId(id(30)), &control, &state, drawn)
        };
        let all = ops(&|_| true);
        assert!(nodes.iter().all(|n| all.iter().any(|op| of(op) == *n)));
        for which in 0..1_u32 << nodes.len() {
            let drawn: HashSet<NodeId> = (nodes.iter().enumerate())
                .filter(|(i, _)| which & (1 << i) != 0)
                .map(|(_, id)| *id)
                .collect();
            let these: Vec<&Op> = all.iter().filter(|op| drawn.contains(&of(op))).collect();
            let some = ops(&|id| drawn.contains(&id));
            assert_eq!(some.iter().collect::<Vec<_>>(), these, "{drawn:?}");
        }
    }
}
