//! Faces worked at random, the same way on two runtimes: what a host does to
//! a surface, in any order, and what each of the two makes of it.
//!
//! `main.rs` compares a frame taken up from the last one with one made anew;
//! `against.rs` compares this commit with another (`scripts/check-against.sh`).

use std::fmt::Write as _;

use frame::surface::proto::*;

use crate::common::{canvas, el, eq_catalog, eq_face, handle, id, panel};

/// One thing a host does.
#[derive(Debug, Clone)]
pub enum Op {
    Set(String, f64),
    Feed(String, Vec<f64>),
    Move(f64, f64, u8),
    Down(f64, f64, u8),
    Up(f64, f64),
    Cancel,
    DoubleClick,
    Wheel(f64),
    Key(u8),
    Context(f64, f64),
    Time(f64),
    /// The host lays the surface out again.
    Boxes,
    /// Another of the faces takes its place.
    Swap(usize),
    Hit(f64, f64),
}

/// A param's gesture as the engine hears it: 0 begins, 1 changes, 2 ends.
pub type Edit = (String, u8, f64);

pub trait Side {
    fn start(faces: &[String], catalog: &str) -> Self;
    /// What it answers, word for word, and the edits in it.
    fn apply(&mut self, op: &Op) -> (String, Vec<Edit>);
    /// What a frame made anew paints, a line each.
    fn paint(&self) -> Vec<String>;
    fn animating(&self) -> bool;
}

/// A [`Side`] on one build of the crate.
#[macro_export]
macro_rules! side {
    ($name:ident, $frame:ident) => {
        pub mod $name {
            use $crate::random::{Edit, Op, Side as Driven};
            use $frame::document::proto::Scene;
            use $frame::surface::proto::*;
            use $frame::surface::runtime::*;

            pub struct Side {
                pub rt: Runtime,
                pub t: f64,
                faces: Vec<String>,
                at: (f64, f64),
            }

            fn mods(m: u8) -> Modifiers {
                Modifiers {
                    fine: m & 1 != 0,
                    option: m & 2 != 0,
                    ..Modifiers::default()
                }
            }

            fn surface(markup: &str) -> Surface {
                let scene = $frame::document::text::parse(markup, Default::default());
                Surface::from_scene(scene.expect("the markup"))
            }

            /// The lines a scene is painted with.
            pub fn painted(scene: &Scene) -> Vec<String> {
                $frame::render::build_scene_primitives(scene, scene.pages()[0])
                    .iter()
                    .map(|p| format!("{p:.3?}").replace("-0.000", "0.000"))
                    .collect()
            }

            impl Side {
                fn lay_out(&mut self) {
                    let scene = &self.rt.surface().scene;
                    let boxes = $frame::render::build_scene_layout_boxes(scene, scene.pages()[0]);
                    self.rt.set_boxes(boxes.iter().map(|(id, b)| {
                        let b = Bounds {
                            x: b.x,
                            y: b.y,
                            width: b.width,
                            height: b.height,
                        };
                        (*id, b)
                    }));
                }

                fn calls(&mut self, op: &Op) -> Vec<EngineCall> {
                    let t = self.t;
                    match op.clone() {
                        Op::Set(addr, value) => {
                            let addr = ParamAddr::new(addr);
                            self.rt.apply_values([ParamValue { addr, value }]);
                            Vec::new()
                        }
                        Op::Feed(id, values) => {
                            let id = EntryId::new(id);
                            self.rt.apply_frame(StreamFrame { id, values }, t);
                            Vec::new()
                        }
                        Op::Move(x, y, m) => {
                            self.at = (x, y);
                            let mods = mods(m);
                            self.rt.pointer(Input::Move { x, y, t, mods }, t)
                        }
                        Op::Down(x, y, m) => {
                            self.at = (x, y);
                            let mods = mods(m);
                            self.rt.pointer(Input::Down { x, y, t, mods }, t)
                        }
                        Op::Up(x, y) => self.rt.pointer(Input::Up { x, y, t }, t),
                        Op::Cancel => self.rt.pointer(Input::Cancel { t }, t),
                        Op::DoubleClick => self.rt.pointer(Input::DoubleClick, t),
                        Op::Wheel(notches) => {
                            let mods = Modifiers::default();
                            let on = self.rt.hit(self.at.0, self.at.1);
                            on.map_or_else(Vec::new, |id| {
                                self.rt.feed(id, Input::Wheel { notches, mods }, t)
                            })
                        }
                        Op::Key(k) => {
                            let key = match k {
                                0 => Key::Escape,
                                1 => Key::Delete,
                                2 => Key::Tab,
                                3 => Key::Up,
                                4 => Key::Space,
                                _ => Key::Enter,
                            };
                            let calls = self.rt.key(key, Modifiers::default(), t);
                            calls.unwrap_or_default()
                        }
                        Op::Context(x, y) => self.rt.context_click(x, y, t),
                        Op::Time(ms) => {
                            self.t += ms;
                            self.rt.set_clock(self.t / 1000.0);
                            self.rt.poll(self.t)
                        }
                        Op::Boxes => {
                            self.lay_out();
                            Vec::new()
                        }
                        Op::Swap(i) => {
                            let next = surface(&self.faces[i % self.faces.len()]);
                            self.rt.swap_surface(next);
                            self.lay_out();
                            self.rt.poll(t)
                        }
                        Op::Hit(..) => Vec::new(),
                    }
                }
            }

            impl Driven for Side {
                fn start(faces: &[String], catalog: &str) -> Self {
                    let catalog: Catalog = serde_json::from_str(catalog).expect("the catalog");
                    let mut side = Self {
                        rt: Runtime::new(surface(&faces[0]), catalog),
                        t: 0.0,
                        faces: faces.to_vec(),
                        at: (0.0, 0.0),
                    };
                    side.lay_out();
                    side
                }

                fn apply(&mut self, op: &Op) -> (String, Vec<Edit>) {
                    if let Op::Hit(x, y) = op {
                        return (format!("{:?}", self.rt.hit(*x, *y)), Vec::new());
                    }
                    let calls = self.calls(op);
                    let edits = calls.iter().filter_map(|c| match c {
                        EngineCall::SetParam { addr, value, phase } => {
                            let phase = match phase {
                                EditPhase::Begin => 0,
                                EditPhase::Change => 1,
                                EditPhase::End => 2,
                            };
                            Some((addr.0.clone(), phase, *value))
                        }
                        _ => None,
                    });
                    (format!("{calls:.6?}"), edits.collect())
                }

                fn paint(&self) -> Vec<String> {
                    painted(&self.rt.frame(self.t))
                }

                fn animating(&self) -> bool {
                    self.rt.is_animating()
                }
            }
        }
    };
}

/// The same numbers every time (xorshift*).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) % n as u64) as usize
    }

    pub fn unit(&mut self) -> f64 {
        self.below(1001) as f64 / 1000.0
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }
}

/// What there is to do on a face, and where the pointer is.
pub struct Hand {
    pub size: (f64, f64),
    /// Params set to anything, and those that are on or off.
    pub params: Vec<String>,
    pub switches: Vec<String>,
    /// Feeds, and how many values each sends.
    pub feeds: Vec<(String, usize)>,
    pub down: bool,
    pub at: (f64, f64),
}

impl Hand {
    /// All of `catalog`: what is not a toggle or among `on_off` takes any
    /// value, the params in `often` more often than the rest.
    pub fn of(catalog: &Catalog, size: (f64, f64), often: &[&str], on_off: &[&str]) -> Self {
        let (switches, mut params): (Vec<_>, Vec<_>) = catalog
            .params
            .iter()
            .partition(|p| p.kind == ParamKind::Toggle || on_off.contains(&p.addr.0.as_str()));
        params.retain(|p| p.kind != ParamKind::Text);
        let name = |p: &ParamInfo| p.addr.0.clone();
        let mut params: Vec<String> = params.into_iter().map(name).collect();
        for _ in 0..10 {
            params.extend(often.iter().map(|a| (*a).to_owned()));
        }
        let feeds = catalog.streams.iter().filter_map(|s| match s.kind {
            StreamKind::GainReduction => Some((s.id.0.clone(), 1)),
            StreamKind::Spectrum { .. } => Some((s.id.0.clone(), 64)),
            _ => None,
        });
        Self {
            size,
            params,
            switches: switches.into_iter().map(name).collect(),
            feeds: feeds.collect(),
            down: false,
            at: (0.0, 0.0),
        }
    }

    pub fn next(&mut self, r: &mut Rng) -> Op {
        let p = (r.unit() * self.size.0, r.unit() * self.size.1);
        match r.below(30) {
            0..=5 => Op::Set(r.of(&self.params).clone(), r.unit()),
            6..=9 => Op::Set(r.of(&self.switches).clone(), r.below(2) as f64),
            10..=12 => {
                let (feed, n) = r.of(&self.feeds).clone();
                let deep = if n > 1 { 60.0 } else { 20.0 };
                Op::Feed(feed, (0..n).map(|_| -deep * r.unit()).collect())
            }
            13..=15 => {
                self.at = if self.down {
                    let by = (30.0 * (r.unit() - 0.5), 30.0 * (r.unit() - 0.5));
                    (self.at.0 + by.0, self.at.1 + by.1)
                } else {
                    p
                };
                Op::Move(self.at.0, self.at.1, r.below(4) as u8)
            }
            16..=17 if !self.down => {
                (self.down, self.at) = (true, p);
                Op::Down(p.0, p.1, r.below(3) as u8)
            }
            16..=18 if self.down => {
                self.down = false;
                if r.below(6) == 0 {
                    Op::Cancel
                } else {
                    Op::Up(self.at.0, self.at.1)
                }
            }
            19 if self.down => Op::DoubleClick,
            18 | 19 => Op::Hit(p.0, p.1),
            20 => Op::Wheel(r.unit() * 4.0 - 2.0),
            21 => Op::Key(r.below(6) as u8),
            22 if !self.down => Op::Context(p.0, p.1),
            23 if r.below(4) == 0 => Op::Swap(r.below(4)),
            22..=23 => Op::Boxes,
            _ => Op::Time(*r.of(&[0.0, 1.0, 8.0, 16.0, 33.0, 120.0, 700.0])),
        }
    }
}

/// `SEEDS=100..2000` runs others than the usual ones.
pub fn seeds(usual: std::ops::Range<u64>) -> std::ops::Range<u64> {
    let Ok(asked) = std::env::var("SEEDS") else {
        return usual;
    };
    let mut ends = asked
        .split("..")
        .map(|n| n.parse().expect("SEEDS=from..to"));
    ends.next().unwrap()..ends.next().unwrap()
}

/// What went wrong, with what led to it.
pub fn report(seed: u64, log: &[Op], why: &str) -> String {
    let mut out = format!("seed {seed}, step {}: {why}\n", log.len());
    for op in &log[log.len().saturating_sub(14)..] {
        let op: String = format!("{op:?}").chars().take(90).collect();
        writeln!(out, "    {op}").unwrap();
    }
    out
}

/// Whether two paintings are one; else where they part.
pub fn parted(a: &[String], b: &[String]) -> Option<String> {
    let at = a.iter().zip(b).position(|(a, b)| a != b);
    let at = at.or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))?;
    let line = |of: &[String]| {
        let line = of.get(at).map_or("", String::as_str);
        line.chars().take(500).collect::<String>()
    };
    Some(format!(
        "painted apart at {at}\n  {}\n  {}",
        line(a),
        line(b)
    ))
}

fn moved(target: &str, input: &str, to: f64, dynamics: &str) -> String {
    let dynamics = if dynamics.is_empty() {
        String::new()
    } else {
        format!(",\"dynamics\":{dynamics}")
    };
    format!("{{\"target\":\"{target}\",\"input\":\"{input}\",\"to\":{to}{dynamics}}}")
}

const SPRING: &str = "{\"spring\":{\"stiffness\":170,\"damping\":26}}";
const LFO: &str = "{\"lfo\":{\"rate\":1.5}}";

/// An EQ face with every kind of motion on it, seen and hidden, a repeat, and
/// a meter in the panel that goes from band to band. Four variants of it.
pub fn moving_face(variant: usize) -> String {
    let part = |i: u128, look: &str, motion: &str, body: &str, control: Option<&Control>| {
        let look = format!("{look} fill=\"#80a0c0\" motion={{[{motion}]}}");
        el("Frame", id(i), &look, control, body)
    };
    let button = |addr: &str| {
        Control::new(ControlKind::Button {
            mode: ButtonMode::Toggle,
        })
        .bound(Binding::param(addr))
    };
    let meter = |feed: &str, fill: u128| {
        Control::new(ControlKind::Meter {
            orientation: Orientation::Vertical,
        })
        .bound(Binding::stream(feed))
        .slot(SlotRole::Fill, id(fill))
    };
    let mut gate = Control::new(ControlKind::Readout);
    gate.show_if = Some(Condition::on("z/show"));
    let slow = "{\"ballistic\":{\"attack\":0.01,\"release\":0.3}}";
    let spin = moved("rotate", "norm(z/a)", 360.0, "\"spin\"");
    let gated = [
        part(305, "name=\"spin\" x=5 y=5 w=20 h=20", &spin, "", None),
        part(
            306,
            "name=\"lfo\" x=40 y=5 w=20 h=20",
            &moved("y", "norm(z/b)", 30.0, LFO),
            "",
            None,
        ),
    ]
    .concat();
    let lit = moved("opacity", "0.3 + 0.5 * hover + 0.2 * press", 1.0, SPRING);
    let lit = part(311, "name=\"lit\" w=30 h=30", &lit, "", None);
    let fill = part(340, "name=\"fill\" w=10 h=80", "", "", None);
    let mut extra = [
        part(
            299,
            "name=\"runs\" x=380 y=10 w=10 h=10",
            &moved("y", "1", 30.0, LFO),
            "",
            None,
        ),
        part(
            300,
            "name=\"spring\" x=10 y=10 w=20 h=20",
            &moved("y", "norm(z/a)", 80.0, SPRING),
            "",
            None,
        ),
        part(
            301,
            "name=\"follows\" x=40 y=10 w=20 h=20",
            &moved("y", "norm(z/b)", 80.0, ""),
            "",
            None,
        ),
        part(
            302,
            "name=\"reads\" x=70 y=10 w=20 h=20",
            &moved("y", "gr(m/gr)", 80.0, ""),
            "",
            None,
        ),
        part(
            303,
            "name=\"falls\" x=100 y=10 w=20 h=20",
            &moved("y", "gr(m/gr)", 80.0, slow),
            "",
            None,
        ),
        part(
            304,
            "name=\"gate\" x=130 y=10 w=120 h=100",
            "",
            &gated,
            Some(&gate),
        ),
        part(
            310,
            "name=\"hovers\" x=270 y=10 w=30 h=30",
            "",
            &lit,
            Some(&button("z/show")),
        ),
        part(
            312,
            "name=\"switch\" x=310 y=10 w=30 h=30",
            "",
            "",
            Some(&button("z/u1")),
        ),
        part(
            341,
            "name=\"meter\" x=350 y=10 w=10 h=80",
            "",
            &fill,
            Some(&meter("m/gr", 340)),
        ),
    ]
    .concat();
    let items = Control::new(ControlKind::Repeat {
        first: 1,
        count: 3,
        used: Some(ParamAddr::new("z/u{n}")),
    });
    let fades = moved("opacity", "0.3 + 0.7 * norm(z/a)", 1.0, "");
    let sways = moved(
        "x",
        "{n} * 50 + norm(z/b) * 20",
        1.0,
        "{\"lfo\":{\"rate\":0.7}}",
    );
    let item = [
        part(
            321,
            "name=\"in {n}\" y=5 w=20 h=20",
            &fades,
            "",
            Some(&button("eq/b{n}_on")),
        ),
        part(322, "name=\"sway {n}\" y=40 w=20 h=20", &sways, "", None),
    ]
    .concat();
    extra += &part(
        320,
        "name=\"item {n}\" y=120 w=400 h=80",
        "",
        &item,
        Some(&items),
    );
    let mut panel = panel();
    if variant % 2 == 1 {
        panel.presence = Some(Presence {
            fade_in_ms: 100.0,
            fade_out_ms: 150.0,
            leave_delay_ms: 60.0,
            hold_ms: 100.0,
            ease_ms: 80.0,
            ..Presence::default()
        });
    }
    let face = eq_face(&canvas(), &handle(), &panel, &extra);
    let own = part(331, "name=\"own fill\" w=10 h=50", "", "", None);
    let own = part(
        330,
        "name=\"own\" x=120 y=5 w=10 h=50",
        "",
        &own,
        Some(&meter("g/{n}", 331)),
    );
    let at = face.find("name=\"panel\"").unwrap();
    let body = at + face[at..].find("><").unwrap() + 1;
    let face = format!("{}{own}{}", &face[..body], &face[body..]);
    if variant >= 2 {
        face.replace("w=120 h=100", "w=140 h=90")
    } else {
        face
    }
}

/// The params and feeds of [`moving_face`].
pub fn moving_catalog() -> Catalog {
    let mut c = eq_catalog();
    for a in ["z/a", "z/b", "z/show", "z/u1", "z/u2", "z/u3"] {
        let unit = Range::linear(0.0, 1.0, Unit::None);
        c.params
            .push(ParamInfo::new(a, a, unit).with_default_real(0.0));
    }
    let reduction = |id: String| FeedInfo::new(id, "Reduction", FeedKind::GainReduction);
    c.streams.push(reduction("m/gr".into()));
    c.streams
        .extend((1..=4).map(|n| reduction(format!("g/{n}"))));
    c
}

pub fn moving_hand() -> Hand {
    let on_off = ["z/show", "z/u1", "z/u2", "z/u3"];
    Hand::of(&moving_catalog(), (800.0, 400.0), &["z/a", "z/b"], &on_off)
}

/// An EQ face whose axis is a window, whose handles take others along and
/// scale together, with a source to drag onto a knob that moves, items that
/// are there by their values, and a meter that holds. Four variants of it.
pub fn busy_face(variant: usize) -> String {
    let link = |target: &str, by: f64| Link {
        target: ParamAddr::new(target),
        by,
        chord: None,
        when: None,
    };
    let (mut canvas, mut handle) = (canvas(), handle());
    let window = Window::new("ui/low", "ui/high");
    canvas.window = Some(Window {
        drag: Some(Chord::OPTION),
        wheel: Some(Chord::NONE),
        ..window.clone()
    });
    handle.window = Some(window);
    let rules = handle.interact.as_mut().unwrap();
    if variant.is_multiple_of(2) {
        rules.group = GroupMode::Scale;
    }
    rules.links = vec![
        link("eq/b{n}_q", -0.3),
        link("eq/b1_gain", 1.0),
        link("eq/b2_gain", -1.0),
    ];
    let part = |i: u128, look: &str| {
        let look = format!("{look} fill=\"#80a0c0\"");
        el("Frame", id(i), &look, None, "")
    };
    let source = Control::new(ControlKind::knob())
        .bound(Binding::param("z/a"))
        .slot(SlotRole::Needle, id(401))
        .slot(SlotRole::CarryLine, id(402))
        .interacting(Interact {
            carries: Some(Carry {
                kind: "source".into(),
                value: "3".into(),
            }),
            links: vec![link("z/b", 1.0)],
            // (One of them only.)
            double_click: match variant {
                1 => vec![Command::Cycle {
                    addr: ParamAddr::new("z/v3"),
                }],
                _ => Vec::new(),
            },
            ..Interact::default()
        });
    let knob = Control::new(ControlKind::knob())
        .bound(Binding::param("z/b"))
        .slot(SlotRole::Needle, id(404))
        .interacting(Interact {
            takes: vec![TakeRule {
                kind: "source".into(),
                repeat: Some(id(410)),
                set: vec![Give {
                    addr: ParamAddr::new("z/v{item}"),
                    value: Some(1.0),
                }],
                then: Vec::new(),
                when: None,
            }],
            links: vec![link("z/a", 1.0)],
            ..Interact::default()
        });
    let mut items = Control::new(ControlKind::Repeat {
        first: 1,
        count: 3,
        used: None,
    });
    items.uses = Some(Uses {
        when: vec![Condition::on("z/v{n}")],
        make: vec![Assign::new("z/v{n}", 1.0)],
        clear: vec![Assign::new("z/v{n}", 0.0)],
        none: false,
    });
    let mut meter = Control::new(ControlKind::Meter {
        orientation: Orientation::Vertical,
    })
    .bound(Binding::stream("m/gr"))
    .slot(SlotRole::Fill, id(421))
    .slot(SlotRole::PeakHold, id(422));
    meter.hold = Some(Hold {
        hold_ms: 50.0,
        fall: 10.0,
        lowest: true,
    });
    let line = "name=\"line\" w=60 h=60 stroke=\"#ffffff\"";
    let of_source = part(401, "name=\"turn\" w=2 h=6") + &part(402, line);
    let sinks = moved("y", "norm(z/b)", 60.0, "");
    let turns = moved("rotate", "norm(z/a)", 90.0, "");
    let of_meter = part(421, "name=\"bar\" w=10 h=100") + &part(422, "name=\"top\" w=10 h=2");
    let extra = [
        el(
            "Frame",
            id(400),
            "name=\"source\" x=20 y=20 w=60 h=60",
            Some(&source),
            &of_source,
        ),
        el(
            "Frame",
            id(403),
            &format!("name=\"knob\" x=120 y=20 w=60 h=60 motion={{[{sinks},{turns}]}}"),
            Some(&knob),
            &part(404, "name=\"needle\" w=2 h=6"),
        ),
        el(
            "Frame",
            id(420),
            "name=\"meter\" x=200 w=10 h=100",
            Some(&meter),
            &of_meter,
        ),
        el(
            "Frame",
            id(410),
            "name=\"slot {n}\" x=300 w=60 h=60",
            Some(&items),
            "",
        ),
    ]
    .concat();
    let face = eq_face(&canvas, &handle, &panel(), &extra);
    if variant >= 2 {
        face.replace("x=300 w=60", "x=330 w=60")
    } else {
        face
    }
}

/// The params and feeds of [`busy_face`].
pub fn busy_catalog() -> Catalog {
    let mut c = moving_catalog();
    for a in ["z/v1", "z/v2", "z/v3"] {
        let unit = Range::linear(0.0, 1.0, Unit::None);
        c.params
            .push(ParamInfo::new(a, a, unit).with_default_real(0.0));
    }
    for (a, at) in [("ui/low", 20.0), ("ui/high", 20_000.0)] {
        let hz = Range::log(20.0, 20_000.0, Unit::Hz);
        c.params
            .push(ParamInfo::new(a, a, hz).with_default_real(at));
    }
    c
}

pub fn busy_hand() -> Hand {
    let on_off = ["z/v1", "z/v2", "z/v3"];
    let often = ["z/a", "z/b", "ui/low", "ui/high"];
    Hand::of(&busy_catalog(), (800.0, 400.0), &often, &on_off)
}
