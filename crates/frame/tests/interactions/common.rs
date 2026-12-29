//! A surface driven the way a person drives one: authored as markup (what a
//! package holds), run by the runtime, its edits echoed back as an engine
//! would, and read back from the frames it draws.

use std::fmt::Write as _;

use frame::document::proto::{Node, NodeId, Scene};
use frame::surface::kit::viz::catalog::{eq_params, eq_streams, eq_view_params};
use frame::surface::proto::*;
use frame::surface::runtime::{Bounds, EngineCall, Input, Key, Modifiers, Runtime, Surface};
use uuid::Uuid;

pub const fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

pub const PLOT: Uuid = id(11);
pub const BAND: Uuid = id(12);
pub const HANDLE: Uuid = id(13);
pub const PANEL: Uuid = id(20);
pub const GAIN_KNOB: Uuid = id(21);
pub const FREQ_KNOB: Uuid = id(22);

pub const W: f64 = 800.0;
pub const H: f64 = 300.0;
pub const BANDS: u32 = 4;

pub fn el(tag: &str, id: Uuid, attrs: &str, control: Option<&Control>, body: &str) -> String {
    let mut s = format!("<{tag} id=\"{id}\" {attrs}");
    if let Some(c) = control {
        let _ = write!(s, " control={{{}}}", serde_json::to_string(c).unwrap());
    }
    let _ = write!(s, ">{body}</{tag}>");
    s
}

pub fn page(body: &str) -> String {
    format!(
        "<Document id=\"{}\" name=\"t\"><Page id=\"{}\" name=\"p\">{body}</Page></Document>",
        id(1),
        id(2)
    )
}

pub fn hz() -> Axis {
    Axis::Log {
        f_min: 20.0,
        f_max: 20_000.0,
    }
}

pub fn db(span: f64) -> Axis {
    Axis::Linear {
        min: -span,
        max: span,
    }
}

pub fn zoom() -> Zoom {
    Zoom::new("eq/range", vec![3.0, 6.0, 12.0, 18.0, 24.0, 30.0])
}

pub fn handle() -> Control {
    let mut c = Control::new(ControlKind::Handle {
        x: Some(Binding::param("eq/b{n}_freq")),
        y: Some(Binding::param("eq/b{n}_gain")),
        wheel: None,
        x_map: HandleAxis::new(hz()),
        y_map: HandleAxis::new(db(12.0)),
    })
    .interacting(Interact {
        selectable: true,
        removable: true,
        ..Interact::default()
    });
    c.zoom = Some(zoom());
    c
}

pub fn canvas() -> Control {
    let mut c = Control::new(ControlKind::Canvas {
        x: hz(),
        y: db(12.0),
        add: Some(AddRule {
            repeat: BAND,
            x: Some(ParamAddr::new("eq/b{n}_freq")),
            y: Some(ParamAddr::new("eq/b{n}_gain")),
            set: vec![Assign::new("eq/b{n}_q", 1.0)],
            zones: Vec::new(),
        }),
    });
    c.zoom = Some(zoom());
    c
}

pub fn panel() -> Control {
    Control::new(ControlKind::Popover {
        anchor: Some(HANDLE),
        placement: Placement::DockBottom,
        gap: 0.0,
        show: Show::Active,
        context: Some(BAND),
    })
}

/// An EQ face: a plot (`extra` drawn first, over the canvas), the band
/// handles, and the panel following the active band.
pub fn eq_face(canvas: &Control, handle: &Control, panel: &Control, extra: &str) -> String {
    eq_face_with(canvas, handle, panel, extra, "")
}

/// The same with `more` in the panel, beside its knobs.
pub fn eq_face_with(
    canvas: &Control,
    handle: &Control,
    panel: &Control,
    extra: &str,
    more: &str,
) -> String {
    let repeat = Control::new(ControlKind::Repeat {
        first: 1,
        count: BANDS,
        used: Some(ParamAddr::new("eq/b{n}_used")),
    });
    let knob = |i: Uuid, x: f64, a: &str, needle: Uuid| {
        let c = Control::new(ControlKind::knob())
            .bound(Binding::param(a))
            .slot(SlotRole::Needle, needle);
        let needle = el("Frame", needle, "name=\"needle\" w=40 h=40", None, "");
        el(
            "Frame",
            i,
            &format!("name=\"knob\" x={x} y=10 w=40 h=40"),
            Some(&c),
            &needle,
        )
    };
    let band = el(
        "Frame",
        BAND,
        &format!("name=\"band {{n}}\" w={W} h={H}"),
        Some(&repeat),
        &el(
            "Frame",
            HANDLE,
            "name=\"handle {n}\" w=30 h=30",
            Some(handle),
            "",
        ),
    );
    let plot = el(
        "Frame",
        PLOT,
        &format!("name=\"plot\" w={W} h={H} fill=\"#101010\""),
        Some(canvas),
        &format!("{extra}{band}"),
    );
    let pop = el(
        "Frame",
        PANEL,
        "name=\"panel\" w=200 h=60 fill=\"#303030\"",
        Some(panel),
        &format!(
            "{}{}{more}",
            knob(GAIN_KNOB, 10.0, "eq/b{n}_gain", id(23)),
            knob(FREQ_KNOB, 60.0, "eq/b{n}_freq", id(24)),
        ),
    );
    page(&el(
        "Frame",
        id(10),
        &format!("name=\"face\" w={W} h={}", H + 100.0),
        None,
        &format!("{plot}{pop}"),
    ))
}

pub fn eq_catalog() -> Catalog {
    let mut params = eq_params("eq", BANDS as usize);
    params.extend(eq_view_params("eq"));
    Catalog {
        id: "test.eq".into(),
        version: 1,
        params,
        streams: eq_streams("eq", 64),
        ..Catalog::default()
    }
}

pub struct Ui {
    pub rt: Runtime,
    pub t: f64,
    pub calls: Vec<EngineCall>,
    pub at: (f64, f64),
    pub mods: Modifiers,
}

impl Ui {
    pub fn new(markup: &str, catalog: Catalog) -> Self {
        let scene = frame::document::text::parse(markup, Default::default()).expect("the markup");
        // What is written down is what was authored.
        let printed = frame::document::text::print(&scene);
        let again = frame::document::text::parse(&printed, Default::default()).expect("printed");
        assert_eq!(
            Surface::from_scene(again).controls,
            Surface::from_scene(scene.clone()).controls
        );
        let mut rt = Runtime::new(Surface::from_scene(scene), catalog);
        let scene = &rt.surface().scene;
        let boxes = frame::render::build_scene_layout_boxes(scene, scene.pages()[0]);
        rt.set_boxes(boxes.iter().map(|(id, b)| {
            (
                *id,
                Bounds {
                    x: b.x,
                    y: b.y,
                    width: b.width,
                    height: b.height,
                },
            )
        }));
        let mut ui = Self {
            rt,
            t: 0.0,
            calls: Vec::new(),
            at: (0.0, 0.0),
            mods: Modifiers::default(),
        };
        // Every band off, everything else at its default.
        for n in 1..=BANDS {
            ui.set(&format!("eq/b{n}_used"), 0.0);
        }
        ui
    }

    /// The engine: it takes every edit and says so.
    pub fn echo(&mut self, calls: Vec<EngineCall>) {
        let values: Vec<ParamValue> = calls
            .iter()
            .filter_map(|c| match c {
                EngineCall::SetParam { addr, value, .. } => Some(ParamValue {
                    addr: addr.clone(),
                    value: *value,
                }),
                _ => None,
            })
            .collect();
        self.rt.apply_values(values);
        self.calls.extend(calls);
    }

    pub fn set(&mut self, addr: &str, real: f64) {
        let a = ParamAddr::new(addr);
        let Some(p) = self.rt.catalog().param(&a) else {
            return;
        };
        let value = match &p.kind {
            ParamKind::Choice { options } => real / (options.len() - 1) as f64,
            ParamKind::Toggle => real,
            _ => p.range.to_normalized(real),
        };
        self.rt.apply_values([ParamValue { addr: a, value }]);
    }

    pub fn real(&self, addr: &str) -> f64 {
        self.rt.real(&ParamAddr::new(addr)).unwrap()
    }

    /// Band `n` on at `freq`, `gain`.
    pub fn band(&mut self, n: u32, freq: f64, gain: f64) {
        self.set(&format!("eq/b{n}_freq"), freq);
        self.set(&format!("eq/b{n}_gain"), gain);
        self.set(&format!("eq/b{n}_used"), 1.0);
    }

    pub fn input(&mut self, input: Input) {
        let calls = self.rt.pointer(input, self.t);
        self.echo(calls);
    }

    pub fn hover(&mut self, x: f64, y: f64) {
        self.at = (x, y);
        let (t, mods) = (self.t, self.mods);
        self.input(Input::Move { x, y, t, mods });
    }

    pub fn press(&mut self, x: f64, y: f64) {
        self.hover(x, y);
        let (t, mods) = (self.t, self.mods);
        self.input(Input::Down { x, y, t, mods });
    }

    pub fn release(&mut self) {
        let ((x, y), t) = (self.at, self.t);
        self.input(Input::Up { x, y, t });
    }

    pub fn click(&mut self, x: f64, y: f64) {
        self.press(x, y);
        self.release();
    }

    /// Drag on to (`x`, `y`) in `steps`, 8 ms each.
    pub fn drag_to(&mut self, x: f64, y: f64, steps: u32) {
        let (x0, y0) = self.at;
        for i in 1..=steps {
            let k = f64::from(i) / f64::from(steps);
            self.wait(8.0);
            self.hover(x0 + (x - x0) * k, y0 + (y - y0) * k);
        }
    }

    pub fn key(&mut self, key: Key) -> bool {
        let calls = self.rt.key(key, self.mods, self.t);
        let taken = calls.is_some();
        self.echo(calls.unwrap_or_default());
        taken
    }

    /// `ms` pass, a frame every 8.
    pub fn wait(&mut self, ms: f64) {
        let end = self.t + ms;
        while self.t < end {
            self.t = (self.t + 8.0).min(end);
            let calls = self.rt.poll(self.t);
            self.echo(calls);
        }
    }

    /// What is drawn now, which is the same made anew or from the last one.
    pub fn frame(&self) -> Scene {
        let page = self.rt.surface().scene.pages()[0];
        let drawn = self.rt.draw(self.t, page, &[]);
        let anew = self.rt.frame(self.t);
        assert!(*drawn == anew, "a frame depends on the one before it");
        self.rt.keep(drawn);
        anew
    }

    /// Band `n`'s copy of a node of its template.
    pub fn instance(&self, name: &str) -> NodeId {
        find(&self.frame(), name)
            .unwrap_or_else(|| panic!("no node `{name}`"))
            .id
    }

    /// The middle of the drawn node called `name`, on the page.
    pub fn middle(&self, name: &str) -> (f64, f64) {
        let s = self.frame();
        let n = find(&s, name).unwrap_or_else(|| panic!("no node `{name}`"));
        let (x, y) = origin(&s, n.id);
        (x + n.size.width / 2.0, y + n.size.height / 2.0)
    }

    /// Where the panel is drawn and how opaque; `None` while it is not.
    pub fn panel(&self) -> Option<(f64, f64, f64)> {
        self.shown(PANEL)
    }

    pub fn shown(&self, node: Uuid) -> Option<(f64, f64, f64)> {
        let s = self.frame();
        let n = s.node(NodeId(node))?;
        if !n.visible {
            return None;
        }
        let (x, y) = origin(&s, n.id);
        Some((x, y, n.opacity))
    }
}

pub fn find<'a>(s: &'a Scene, name: &str) -> Option<&'a Node> {
    s.walk(s.root)
        .into_iter()
        .filter_map(|i| s.node(i))
        .find(|n| n.name == name)
}

/// A node's top-left on the page (no rotations in these faces).
pub fn origin(s: &Scene, id: NodeId) -> (f64, f64) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut at = Some(id);
    while let Some(n) = at.and_then(|i| s.node(i)) {
        x += n.transform.tx;
        y += n.transform.ty;
        at = n.parent;
    }
    (x, y)
}

/// The params a gesture has begun and not ended, by what the host was told:
/// `Change` comes only in between.
pub fn open_gestures(calls: &[EngineCall]) -> Vec<String> {
    let mut open: Vec<String> = Vec::new();
    for c in calls {
        let EngineCall::SetParam { addr, phase, .. } = c else {
            continue;
        };
        let at = open.iter().position(|a| *a == addr.0);
        match (phase, at) {
            (EditPhase::Begin, None) => open.push(addr.0.clone()),
            (EditPhase::Begin, Some(_)) => panic!("{} begins twice", addr.0),
            (EditPhase::Change, None) => panic!("{} changes outside a gesture", addr.0),
            (EditPhase::End, Some(i)) => {
                open.remove(i);
            }
            _ => {}
        }
    }
    open
}

pub fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} is not {b} (± {tol})");
}

/// What design-lint calls wrong with a face's controls.
pub fn errors(markup: &str, catalog: &Catalog) -> Vec<String> {
    let scene = frame::document::text::parse(markup, Default::default()).expect("the markup");
    frame::design::lint::lint(&scene, catalog, &Default::default())
        .into_iter()
        .filter(|i| i.severity == frame::design::lint::Severity::Error)
        .map(|i| i.message)
        .collect()
}
