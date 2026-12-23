//! A large face of which nearly all is out of sight: what is hidden is not
//! made, worked out or painted, and what is seen is the same as ever.

use frame::document::proto::{NodeId, Scene};
use frame::render::PaintPrimitive;
use frame::surface::proto::*;
use frame::surface::runtime::{Bounds, Runtime, Surface};

#[path = "support/big_face.rs"]
mod big_face;

struct Face {
    rt: Runtime,
    t: f64,
}

impl Face {
    fn new(scene: Scene) -> Self {
        let mut rt = Runtime::new(Surface::from_scene(scene), big_face::catalog());
        let scene = &rt.surface().scene;
        let boxes = frame::render::build_scene_layout_boxes(scene, scene.pages()[0]);
        rt.set_boxes(boxes.iter().map(|(id, b)| {
            let b = Bounds {
                x: b.x,
                y: b.y,
                width: b.width,
                height: b.height,
            };
            (*id, b)
        }));
        let mut face = Self { rt, t: 0.0 };
        face.feed(0);
        face
    }

    fn feed(&mut self, i: u32) {
        let values = (0..128)
            .map(|k| -50.0 + f64::from((k * 7 + i * 3) % 29))
            .collect();
        let id = EntryId::new("big/spectrum");
        self.rt.apply_frame(StreamFrame { id, values }, self.t);
    }

    fn set(&mut self, addr: &str, value: f64) {
        let addr = ParamAddr::new(addr);
        self.rt.apply_values([ParamValue { addr, value }]);
    }

    /// `n` frames, 16 ms each; the last one.
    fn frames(&mut self, n: u32) -> Scene {
        let mut last = self.rt.frame(self.t);
        for _ in 0..n {
            self.t += 16.0;
            self.rt.set_clock(self.t / 1000.0);
            self.rt.poll(self.t);
            last = self.rt.frame(self.t);
        }
        last
    }

    fn paint(&mut self) -> Vec<PaintPrimitive> {
        let scene = self.frames(40);
        frame::render::build_scene_primitives(&scene, scene.pages()[0])
    }

    fn made(&self) -> usize {
        self.rt.surface().scene.nodes.len()
    }
}

#[test]
fn what_is_hidden_is_neither_made_nor_in_a_frame() {
    let (mut all, mut bare) = (Face::new(big_face::scene()), Face::new(big_face::bare()));
    // Of the hidden parts there are the templates and a root per item.
    let hidden = big_face::scene().nodes.len() - big_face::bare().nodes.len();
    let items = (big_face::SOURCES + 2 * big_face::SLOTS) as usize;
    assert_eq!(all.made(), bare.made() + hidden + items);
    let (seen, alone) = (all.frames(1).nodes.len(), bare.frames(1).nodes.len());
    assert!(
        seen < alone + 2 * items,
        "{seen} nodes in a frame, {alone} without the hidden parts"
    );
}

#[test]
fn a_face_with_hidden_parts_paints_what_one_without_them_does() {
    let (mut all, mut bare) = (Face::new(big_face::scene()), Face::new(big_face::bare()));
    let painted = all.paint();
    assert!(painted.len() > 200, "{} primitives", painted.len());
    assert_eq!(painted, bare.paint());
    for face in [&mut all, &mut bare] {
        face.set("big/b2_level", 0.9);
        face.set("big/b3_k4", 0.1);
        face.feed(3);
    }
    let moved = all.paint();
    assert_ne!(moved, painted);
    assert_eq!(moved, bare.paint());
}

#[test]
fn a_part_opened_later_is_the_part_opened_from_the_start() {
    let opened: &[&[&str]] = &[
        &["big/open_3"],
        &["big/slots"],
        &["big/slots", "big/pick_7"],
        &["big/open_1", "big/open_8", "big/pick_50"],
    ];
    for params in opened {
        let mut later = Face::new(big_face::scene());
        let shut = later.paint();
        later.set("big/s3_k5", 0.77);
        later.set("big/m7_to", 0.5);
        let before = later.made();
        for p in *params {
            later.set(p, 1.0);
        }
        assert!(later.made() > before, "{params:?}: nothing was made");
        let made = later.made();
        let open = later.paint();
        assert_ne!(open, shut, "{params:?}");

        let mut first = Face::new(big_face::scene());
        for p in *params {
            first.set(p, 1.0);
        }
        first.set("big/s3_k5", 0.77);
        first.set("big/m7_to", 0.5);
        assert_eq!(open, first.paint(), "{params:?}");

        // Shut again nothing of it is painted, and it is kept for next time.
        for p in *params {
            later.set(p, 0.0);
        }
        assert_eq!(later.paint(), shut, "{params:?}");
        for p in *params {
            later.set(p, 1.0);
        }
        assert_eq!(later.made(), made);
        assert_eq!(later.paint(), open, "{params:?}");
    }
}

#[test]
fn a_control_of_a_part_just_opened_can_be_pressed() {
    let mut face = Face::new(big_face::scene());
    face.frames(2);
    // A knob in the middle of the third source's editor.
    let at = (200.0 + 6.0 + 32.0 * 5.0 + 14.0, 60.0 + 20.0 + 14.0);
    let bound = |f: &Face, id: NodeId| {
        let c = f.rt.surface().controls.get(&id)?;
        match &c.binding.as_ref()?.source {
            Source::Param { addr } => Some(addr.0.clone()),
            _ => None,
        }
    };
    let below = face.rt.hit(at.0, at.1).and_then(|id| bound(&face, id));
    assert_ne!(below.as_deref(), Some("big/s3_k5"));
    face.set("big/open_3", 1.0);
    let over = face.rt.hit(at.0, at.1).and_then(|id| bound(&face, id));
    assert_eq!(over.as_deref(), Some("big/s3_k5"));
}

#[test]
fn what_stands_still_is_not_worked_out_again() {
    let mut face = Face::new(big_face::scene());
    face.frames(60);
    assert_eq!(face.rt.motions_evaluated(), 0);
    // A change of what it reads wakes one up.
    face.set("big/open_3", 1.0);
    face.frames(60);
    assert_eq!(face.rt.motions_evaluated(), 0);
}

/// A panel per item that slides to where a value of the item says.
fn sliding() -> Scene {
    let control = Control::new(ControlKind::Repeat {
        first: 1,
        count: 2,
        used: Some(ParamAddr::new("big/open_{n}")),
    });
    let markup = format!(
        "<Document id=\"{}\" name=\"s\"><Page id=\"{}\" name=\"p\">\
         <Frame id=\"{}\" name=\"face\" w=800 h=540>\
         <Frame id=\"{}\" name=\"item {{n}}\" w=100 h=100 control={{{}}}>\
         <Frame id=\"{}\" name=\"panel {{n}}\" w=50 h=50 fill=\"#ffffff\" \
         motion={{{{\"target\":\"x\",\"input\":\"norm(big/open_{{n}})\",\
         \"dynamics\":{{\"spring\":{{\"stiffness\":170,\"damping\":26}}}},\"to\":200}}}} />\
         </Frame></Frame></Page></Document>",
        uuid::Uuid::from_u128(1),
        uuid::Uuid::from_u128(2),
        uuid::Uuid::from_u128(3),
        uuid::Uuid::from_u128(4),
        serde_json::to_string(&control).unwrap(),
        uuid::Uuid::from_u128(5),
    );
    frame::document::text::parse(&markup, Default::default()).expect("the markup")
}

#[test]
fn a_panel_slides_in_the_first_time_too() {
    let mut face = Face::new(sliding());
    face.frames(5);
    face.set("big/open_2", 1.0);
    let x = |s: &Scene| {
        let panel = s.nodes.values().find(|n| n.name == "panel 2");
        panel.expect("the panel").transform.tx
    };
    let first = x(&face.frames(1));
    assert!(first < 40.0, "it starts from where it was, not at {first}");
    let end = x(&face.frames(120));
    assert!((end - 200.0).abs() < 1.0, "it ends at {end}");
}

#[test]
fn a_frame_taken_up_from_the_last_one_is_a_frame_made_anew() {
    let mut face = Face::new(big_face::scene());
    let page = face.rt.surface().scene.pages()[0];
    let frames = |face: &mut Face, what: &str| {
        for _ in 0..12 {
            face.t += 16.0;
            face.rt.set_clock(face.t / 1000.0);
            face.rt.poll(face.t);
            let drawn = face.rt.draw(face.t, page, &[]);
            let anew = face.rt.frame(face.t);
            assert!(*drawn == anew, "{what}: {} ms", face.t);
            face.rt.keep(drawn);
        }
    };
    frames(&mut face, "at rest");
    for (i, (addr, v)) in [
        ("big/b2_level", 0.9),
        ("big/open_3", 1.0),
        ("big/s3_k5", 0.8),
        ("big/slots", 1.0),
        ("big/pick_7", 1.0),
        ("big/m7_to", 0.5),
        ("big/open_3", 0.0),
        ("big/pick_7", 0.0),
        ("big/slots", 0.0),
        ("big/b2_level", 0.2),
    ]
    .into_iter()
    .enumerate()
    {
        face.set(addr, v);
        face.feed(i as u32);
        frames(&mut face, addr);
    }
}
