//! A face the size of a large plug-in's, made up: eight sources that open
//! into editors, fifty slots with a picker each, six bands, some twelve
//! hundred params, and nearly all of it out of sight at any time.

use std::fmt::Write as _;

use frame::document::proto::Scene;
use frame::surface::proto::*;
use uuid::Uuid;

pub const W: f64 = 800.0;
pub const H: f64 = 540.0;
pub const SOURCES: u32 = 8;
pub const SLOTS: u32 = 50;
pub const BANDS: u32 = 6;
/// Rows of a slot's picker, knobs of a source's editor and of a band.
const ROWS: u32 = 40;
const SOURCE_KNOBS: u32 = 48;
const BAND_KNOBS: u32 = 12;

/// Hands out node ids, the same ones every time.
struct Page(u128);

impl Page {
    fn id(&mut self) -> Uuid {
        self.0 += 1;
        Uuid::from_u128(self.0)
    }

    fn el(&mut self, attrs: &str, control: Option<&Control>, body: &str) -> String {
        let id = self.id();
        el("Frame", id, attrs, control, body)
    }

    fn knob(&mut self, (x, y): (f64, f64), addr: &str) -> String {
        let (needle, arc, value) = (self.id(), self.id(), self.id());
        let c = Control::new(ControlKind::knob())
            .bound(Binding::param(addr))
            .slot(SlotRole::Needle, needle)
            .slot(SlotRole::ValueArc, arc)
            .slot(SlotRole::Value, value);
        let pointer = self.el(
            "name=\"pointer\" x=13 y=2 w=2 h=9 fill=\"#f0e0d0\"",
            None,
            "",
        );
        let body = format!(
            "{}{}{}",
            el(
                "Ellipse",
                arc,
                "name=\"arc\" w=28 h=28 fill=\"#e08040\"",
                None,
                ""
            ),
            el(
                "Frame",
                needle,
                "name=\"needle\" w=28 h=28 \
                 motion={{\"target\":\"scale\",\"input\":\"1 + 0.1 * hover\",\
                 \"dynamics\":{\"spring\":{\"stiffness\":170,\"damping\":26,\"mass\":1}}}}",
                None,
                &pointer
            ),
            el(
                "Text",
                value,
                "name=\"value\" y=29 w=28 h=9 size=7 fill=\"#c0b0a0\"",
                None,
                "0"
            ),
        );
        self.el(
            &format!("name=\"knob\" x={x} y={y} w=28 h=38"),
            Some(&c),
            &body,
        )
    }
}

fn el(tag: &str, id: Uuid, attrs: &str, control: Option<&Control>, body: &str) -> String {
    let mut s = format!("<{tag} id=\"{id}\" {attrs}");
    if let Some(c) = control {
        let _ = write!(s, " control={{{}}}", serde_json::to_string(c).unwrap());
    }
    let _ = write!(s, ">{body}</{tag}>");
    s
}

fn hz() -> Axis {
    Axis::Log {
        f_min: 20.0,
        f_max: 20_000.0,
    }
}

fn repeat(count: u32, used: Option<&str>) -> Control {
    Control::new(ControlKind::Repeat {
        first: 1,
        count,
        used: used.map(ParamAddr::new),
    })
}

fn grid(i: u32, across: u32, (dx, dy): (f64, f64)) -> (f64, f64) {
    (
        6.0 + f64::from(i % across) * dx,
        20.0 + f64::from(i / across) * dy,
    )
}

/// The face as markup.
pub fn markup() -> String {
    face(true)
}

/// The face without what is out of sight until something is opened.
#[allow(dead_code)]
pub fn bare() -> Scene {
    parse(&face(false))
}

fn face(all: bool) -> String {
    let mut p = Page(100);

    // The bands: a dot on the display and a strip of knobs each.
    let handle = Control::new(ControlKind::Handle {
        x: Some(Binding::param("big/b{n}_freq")),
        y: Some(Binding::param("big/b{n}_level")),
        wheel: None,
        x_map: HandleAxis::new(hz()),
        y_map: HandleAxis::new(Axis::Linear {
            min: -24.0,
            max: 24.0,
        }),
    });
    let dot = p.el(
        "name=\"dot {n}\" w=14 h=14 radius=7 fill=\"#ffd0a0\"",
        Some(&handle),
        "",
    );
    let area = p.el(&format!("name=\"area {{n}}\" w={W} h=300"), None, &dot);
    let knobs: String = (0..BAND_KNOBS)
        .map(|k| p.knob(grid(k, 4, (31.0, 42.0)), &format!("big/b{{n}}_k{k}")))
        .collect();
    let strip = p.el(
        "name=\"strip {n}\" y=310 w=130 h=150 fill=\"#241a16\" radius=4 \
         motion={{\"target\":\"x\",\"input\":\"{n} * 133 - 133\"}}",
        None,
        &knobs,
    );
    let band = p.el(
        &format!("name=\"band {{n}}\" w={W} h={H}"),
        Some(&repeat(BANDS, None)),
        &format!("{area}{strip}"),
    );

    // The display behind them, fed by the sound.
    let (line, ground) = (p.id(), p.id());
    let plot = Control::new(ControlKind::Plot {
        style: PlotStyle::Line,
        x: hz(),
        y: PlotRange::linear(-90.0, 0.0),
    })
    .bound(Binding::stream("big/spectrum"))
    .slot(SlotRole::Trace, line)
    .slot(SlotRole::Area, ground);
    let display = p.el(
        &format!("name=\"display\" w={W} h=300 fill=\"#18100e\" clip=true"),
        Some(&plot),
        &format!(
            "{}{}",
            el(
                "Vector",
                ground,
                &format!("name=\"ground\" w={W} h=300 fill=\"#e0804030\""),
                None,
                ""
            ),
            el(
                "Vector",
                line,
                &format!("name=\"line\" w={W} h=300 stroke=\"#e08040\" stroke-weight=1.5"),
                None,
                ""
            ),
        ),
    );

    // A source's lamp, and its editor when that is open.
    let lamp = p.el(
        "name=\"lamp {n}\" y=466 w=40 h=14 radius=3 fill=\"#705040\" \
         motion={{\"target\":\"x\",\"input\":\"{n} * 46 - 40\"}}",
        Some(
            &Control::new(ControlKind::Button {
                mode: ButtonMode::Toggle,
            })
            .bound(Binding::param("big/open_{n}")),
        ),
        "",
    );
    let lamps = p.el(
        &format!("name=\"source {{n}}\" w={W} h={H}"),
        Some(&repeat(SOURCES, None)),
        &lamp,
    );
    let knobs: String = (0..SOURCE_KNOBS)
        .map(|k| p.knob(grid(k, 12, (32.0, 42.0)), &format!("big/s{{n}}_k{k}")))
        .collect();
    let title = p.el("name=\"bar\" w=396 h=14 fill=\"#503828\"", None, "");
    let editor = p.el(
        "name=\"editor {n}\" x=200 y=60 w=396 h=196 radius=6 fill=\"#302018\"",
        Some(&repeat(SOURCES, Some("big/open_{n}"))),
        &format!("{title}{knobs}"),
    );

    // The slots: a page of rows, and a picker each.
    let slot_knobs: String = (0..3)
        .map(|k| {
            p.knob(
                (4.0 + 32.0 * f64::from(k), 2.0),
                &format!("big/m{{n}}_k{k}"),
            )
        })
        .collect();
    let row = p.el(
        "name=\"slot {n}\" w=110 h=42 fill=\"#281c16\" \
         motion={[{\"target\":\"x\",\"input\":\"fract(({n} - 1) / 7) * 784\"},\
         {\"target\":\"y\",\"input\":\"floor(({n} - 1) / 7) * 44\"}]}",
        Some(&repeat(SLOTS, None)),
        &slot_knobs,
    );
    let mut slots_page = Control::new(ControlKind::Readout);
    slots_page.show_if = Some(Condition::on("big/slots"));
    let slots = p.el(
        &format!("name=\"slots\" w={W} h=460 fill=\"#1c1410\""),
        Some(&slots_page),
        &row,
    );
    let rows: String = (0..ROWS)
        .map(|k| {
            let lit = p.id();
            let mut pick = Control::new(ControlKind::Button {
                mode: ButtonMode::Select {
                    index: k,
                    count: ROWS,
                },
            })
            .bound(Binding::param("big/m{n}_to"));
            pick = pick.slot(SlotRole::On, lit);
            let (x, y) = grid(k, 2, (146.0, 14.0));
            let label = p.id();
            let body = format!(
                "{}{}",
                el(
                    "Frame",
                    lit,
                    "name=\"lit\" w=140 h=12 fill=\"#805030\"",
                    None,
                    ""
                ),
                el(
                    "Text",
                    label,
                    "name=\"label\" x=4 y=1 w=130 h=10 size=8 fill=\"#d0c0b0\"",
                    None,
                    &format!("Goal {k}")
                ),
            );
            p.el(
                &format!("name=\"row {k}\" x={x} y={y} w=140 h=12"),
                Some(&pick),
                &body,
            )
        })
        .collect();
    let picker = p.el(
        "name=\"picker {n}\" x=250 y=80 w=300 h=310 radius=6 fill=\"#302018\"",
        Some(&repeat(SLOTS, Some("big/pick_{n}"))),
        &rows,
    );

    let whole = el(
        "Frame",
        Uuid::from_u128(10),
        &format!("name=\"face\" w={W} h={H} fill=\"#100a08\" clip=true"),
        None,
        &if all {
            format!("{display}{band}{lamps}{slots}{editor}{picker}")
        } else {
            format!("{display}{band}{lamps}")
        },
    );
    format!(
        "<Document id=\"{}\" name=\"big\"><Page id=\"{}\" name=\"p\">{whole}</Page></Document>",
        Uuid::from_u128(1),
        Uuid::from_u128(2)
    )
}

fn parse(markup: &str) -> Scene {
    frame::document::text::parse(markup, Default::default()).expect("the markup")
}

pub fn scene() -> Scene {
    parse(&markup())
}

pub fn catalog() -> Catalog {
    let mut params = Vec::new();
    let mut add = |addr: String, range: Range, default: f64| {
        let mut p = ParamInfo::new(addr.clone(), addr, range);
        p.default = default;
        params.push(p);
    };
    let unit = || Range::linear(0.0, 1.0, Unit::None);
    for n in 1..=BANDS {
        let at = f64::from(n) / f64::from(BANDS + 1);
        add(
            format!("big/b{n}_freq"),
            Range::log(20.0, 20_000.0, Unit::Hz),
            at,
        );
        add(
            format!("big/b{n}_level"),
            Range::linear(-24.0, 24.0, Unit::Db),
            1.0 - at,
        );
        for k in 0..BAND_KNOBS {
            add(format!("big/b{n}_k{k}"), unit(), f64::from(k) / 12.0);
        }
    }
    for n in 1..=SOURCES {
        for k in 0..SOURCE_KNOBS {
            add(format!("big/s{n}_k{k}"), unit(), f64::from(k) / 48.0);
        }
    }
    for n in 1..=SLOTS {
        for k in 0..3 {
            add(format!("big/m{n}_k{k}"), unit(), f64::from(n) / 50.0);
        }
        add(
            format!("big/m{n}_to"),
            Range::linear(0.0, f64::from(ROWS - 1), Unit::None),
            f64::from(n % ROWS) / f64::from(ROWS - 1),
        );
        // Values of the slots nothing on the face shows.
        for k in 0..8 {
            add(format!("big/m{n}_x{k}"), unit(), 0.0);
        }
    }
    let mut toggle = |addr: String| {
        let mut p = ParamInfo::new(addr.clone(), addr, unit());
        p.kind = ParamKind::Toggle;
        params.push(p);
    };
    for n in 1..=SOURCES {
        toggle(format!("big/open_{n}"));
    }
    for n in 1..=SLOTS {
        toggle(format!("big/pick_{n}"));
    }
    toggle("big/slots".into());
    Catalog {
        id: "test.big".into(),
        version: 1,
        params,
        streams: frame::surface::kit::viz::catalog::eq_streams("big", 128),
        ..Catalog::default()
    }
}
