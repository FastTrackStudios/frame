//! Keys that are held, the feel of a drag, and menus a press opens.

use frame::surface::proto::*;
use frame::surface::runtime::{Input, Key, Modifiers};

use crate::common::*;

const MENU: uuid::Uuid = id(60);
const ROWS: [uuid::Uuid; 3] = [id(61), id(62), id(63)];
const DROP: uuid::Uuid = id(64);

fn listen() -> KeyRule {
    let set = |value| {
        vec![Command::Set {
            addr: ParamAddr::new("eq/b{n}_q"),
            value,
        }]
    };
    KeyRule {
        key: "b".into(),
        commands: set(10.0),
        release: set(1.0),
    }
}

fn eq_with(edit: impl Fn(&mut Interact)) -> Ui {
    let mut h = handle();
    edit(h.interact.as_mut().unwrap());
    let markup = eq_face(&canvas(), &h, &panel(), "");
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    ui.band(1, 632.0, 0.0);
    ui.set("eq/b1_q", 1.0);
    ui.wait(16.0);
    ui
}

fn up(ui: &mut Ui, key: Key) {
    let calls = ui.rt.key_up(key, ui.t);
    ui.echo(calls);
}

#[test]
fn a_held_key_is_undone_when_it_comes_up() {
    let mut ui = eq_with(|i| i.keys = vec![listen()]);
    ui.rt.set_key_ups(true);
    let (x, y) = ui.middle("handle 1");
    ui.click(x, y);
    assert!(ui.key(Key::Char('b')));
    near(ui.real("eq/b1_q"), 10.0, 1e-6);
    // It repeats while it is held.
    let sent = ui.calls.len();
    assert!(ui.key(Key::Char('b')));
    assert_eq!(ui.calls.len(), sent);
    // Shift went down in between; the band is no longer selected.
    ui.click(100.0, 20.0);
    up(&mut ui, Key::Char('B'));
    near(ui.real("eq/b1_q"), 1.0, 1e-6);
    // The window went away with the key down.
    ui.click(x, y);
    ui.key(Key::Char('b'));
    let calls = ui.rt.release_keys(ui.t);
    ui.echo(calls);
    near(ui.real("eq/b1_q"), 1.0, 1e-6);
}

#[test]
fn without_key_ups_nothing_is_left_on() {
    let mut ui = eq_with(|i| i.keys = vec![listen()]);
    let (x, y) = ui.middle("handle 1");
    ui.click(x, y);
    ui.key(Key::Char('b'));
    near(ui.real("eq/b1_q"), 1.0, 1e-6);
}

#[test]
fn a_fine_drag_by_its_own_keys() {
    let command = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    let shift = Modifiers {
        fine: true,
        ..Modifiers::default()
    };
    let travel = |fine: Option<Fine>, mods: Modifiers| {
        let mut ui = eq_with(|i| i.fine = fine);
        let (x, y) = ui.middle("handle 1");
        ui.mods = mods;
        ui.press(x, y);
        ui.drag_to(x + 100.0, y, 5);
        ui.release();
        ui.middle("handle 1").0 - x
    };
    let quarter = Some(Fine {
        chord: Chord::COMMAND,
        scale: 0.25,
    });
    near(travel(None, shift), 10.0, 0.5);
    near(travel(quarter, command), 25.0, 0.5);
    near(travel(quarter, shift), 100.0, 0.5);
}

#[test]
fn a_double_click_with_a_chord_adds_another_kind() {
    let mut c = canvas();
    c.interact = Some(Interact {
        add: vec![AddVariant {
            chord: Chord::OPTION,
            set: vec![Assign::new("eq/b{n}_q", 7.0)],
        }],
        ..Interact::default()
    });
    let mut ui = Ui::new(&eq_face(&c, &handle(), &panel(), ""), eq_catalog());
    let mut add = |x: f64, option: bool| {
        ui.mods = Modifiers {
            option,
            ..Modifiers::default()
        };
        ui.click(x, 100.0);
        ui.press(x, 100.0);
        ui.input(Input::DoubleClick);
        ui.release();
        ui.wait(400.0);
    };
    add(200.0, false);
    add(600.0, true);
    near(ui.real("eq/b1_q"), 1.0, 1e-6);
    near(ui.real("eq/b2_q"), 7.0, 1e-6);
}

fn toggle(addr: &str) -> ParamInfo {
    ParamInfo {
        kind: ParamKind::Toggle,
        ..ParamInfo::new(addr, addr, Range::default())
    }
}

fn small_catalog() -> Catalog {
    Catalog {
        id: "test.small".into(),
        version: 1,
        params: vec![
            ParamInfo::new("fx/drive", "Drive", Range::default()),
            ParamInfo {
                kind: ParamKind::Choice {
                    options: vec!["Tube".into(), "Tape".into(), "Fold".into()],
                },
                range: Range {
                    steps: Some(3),
                    ..Range::default()
                },
                ..ParamInfo::new("fx/mode", "Mode", Range::default())
            },
            toggle("fx/hold"),
            toggle("fx/more"),
        ],
        ..Catalog::default()
    }
}

/// A knob, a momentary button, and a mode chooser at (20, `drop_y`) with a
/// menu of three 100 × 20 rows, the last off until `fx/more`.
fn small(sweep: Option<Sweep>, drop_y: f64) -> String {
    let knob = Control::new(ControlKind::knob())
        .bound(Binding::param("fx/drive"))
        .slot(SlotRole::Needle, id(71))
        .interacting(Interact {
            sweep,
            ..Interact::default()
        });
    let hold = Control::new(ControlKind::Button {
        mode: ButtonMode::Momentary,
    })
    .bound(Binding::param("fx/hold"));
    let drop = Control::new(ControlKind::Button {
        mode: ButtonMode::Cycle,
    })
    .bound(Binding::param("fx/mode"))
    .interacting(Interact {
        opens: Some(MENU),
        ..Interact::default()
    });
    let row = |i: usize| {
        MenuItem::action(
            ROWS[i],
            vec![Command::Set {
                addr: ParamAddr::new("fx/mode"),
                value: i as f64,
            }],
        )
    };
    let menu = Control::new(ControlKind::Menu {
        items: vec![
            row(0),
            row(1),
            MenuItem {
                enabled: Some(Condition::on("fx/more")),
                ..row(2)
            },
        ],
        context: None,
    });
    let rows: String = (0..3)
        .map(|i| {
            el(
                "Frame",
                ROWS[i],
                &format!("name=\"row {i}\" x=0 y={} w=100 h=20", i * 20),
                None,
                "",
            )
        })
        .collect();
    let needle = el("Frame", id(71), "name=\"needle\" w=40 h=40", None, "");
    page(&el(
        "Frame",
        id(10),
        "name=\"face\" w=400 h=300",
        None,
        &[
            el(
                "Frame",
                id(70),
                "name=\"knob\" x=200 y=100 w=40 h=40",
                Some(&knob),
                &needle,
            ),
            el(
                "Frame",
                id(72),
                "name=\"hold\" x=300 y=100 w=40 h=40",
                Some(&hold),
                "",
            ),
            el(
                "Frame",
                DROP,
                &format!("name=\"mode\" x=20 y={drop_y} w=100 h=30"),
                Some(&drop),
                "",
            ),
            el(
                "Frame",
                MENU,
                "name=\"menu\" x=0 y=0 w=100 h=60 fill=\"#303030\"",
                Some(&menu),
                &rows,
            ),
        ]
        .concat(),
    ))
}

fn small_ui(sweep: Option<Sweep>, drop_y: f64) -> Ui {
    let markup = small(sweep, drop_y);
    assert_eq!(errors(&markup, &small_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, small_catalog());
    ui.wait(16.0);
    ui
}

#[test]
fn a_knob_turns_further_the_faster_it_is_dragged() {
    // 40 px up, a pixel or eight a frame.
    let turned = |sweep, steps: u32| {
        let mut ui = small_ui(sweep, 20.0);
        ui.press(220.0, 120.0);
        ui.drag_to(220.0, 80.0, steps);
        ui.release();
        ui.real("fx/drive")
    };
    near(turned(None, 5), 0.2, 1e-9);
    near(turned(None, 200), 0.2, 1e-9);
    let sweep = Some(Sweep {
        slow_px: 2000.0,
        fast_px: 200.0,
        slow: 0.05,
        fast: 0.9,
    });
    let (slow, fast) = (turned(sweep, 200), turned(sweep, 5));
    // 0.025 px a ms is slow: 40 / 2000.
    near(slow, 0.02, 1e-3);
    assert!(fast > slow * 3.0 && fast < 0.2, "{slow} {fast}");
}

#[test]
fn space_holds_a_momentary_button() {
    let mut ui = small_ui(None, 20.0);
    ui.click(320.0, 120.0);
    near(ui.real("fx/hold"), 0.0, 1e-9);
    // A host without key-ups: not at all.
    ui.key(Key::Space);
    near(ui.real("fx/hold"), 0.0, 1e-9);
    ui.rt.set_key_ups(true);
    ui.key(Key::Space);
    ui.wait(50.0);
    ui.key(Key::Space);
    near(ui.real("fx/hold"), 1.0, 1e-9);
    up(&mut ui, Key::Space);
    near(ui.real("fx/hold"), 0.0, 1e-9);
}

#[test]
fn a_menu_by_press_drag_release_or_by_two_clicks() {
    let mut ui = small_ui(None, 20.0);
    assert_eq!(ui.shown(MENU), None);
    // Press, drag onto the second row, let go.
    ui.press(70.0, 35.0);
    let (x, y, _) = ui.shown(MENU).expect("open on the press");
    assert_eq!((x, y), (20.0, 50.0));
    ui.drag_to(70.0, 80.0, 30);
    ui.release();
    near(ui.real("fx/mode"), 1.0, 1e-9);
    assert_eq!(ui.shown(MENU), None);

    // Click: it stays; click a row.
    ui.click(70.0, 35.0);
    assert!(ui.shown(MENU).is_some());
    ui.wait(400.0);
    ui.click(70.0, 60.0);
    near(ui.real("fx/mode"), 0.0, 1e-9);
    assert_eq!(ui.shown(MENU), None);

    // Dragged off everything and let go: closed, nothing picked.
    ui.press(70.0, 35.0);
    ui.drag_to(350.0, 250.0, 30);
    ui.release();
    assert_eq!(ui.shown(MENU), None);
    near(ui.real("fx/mode"), 0.0, 1e-9);

    // By keyboard, from the control last used.
    assert!(ui.key(Key::Enter));
    ui.key(Key::Down);
    ui.key(Key::Down);
    ui.key(Key::Enter);
    near(ui.real("fx/mode"), 1.0, 1e-9);
}

#[test]
fn a_row_that_is_off_is_dim_and_not_picked() {
    let mut ui = small_ui(None, 20.0);
    ui.click(70.0, 35.0);
    near(ui.shown(ROWS[2]).unwrap().2, 0.4, 1e-9);
    near(ui.shown(ROWS[1]).unwrap().2, 1.0, 1e-9);
    ui.wait(300.0);
    ui.click(70.0, 100.0);
    near(ui.real("fx/mode"), 0.0, 1e-9);
    ui.set("fx/more", 1.0);
    if ui.shown(MENU).is_none() {
        ui.click(70.0, 35.0);
    }
    near(ui.shown(ROWS[2]).unwrap().2, 1.0, 1e-9);
    ui.wait(300.0);
    ui.click(70.0, 100.0);
    near(ui.real("fx/mode"), 2.0, 1e-9);
}

#[test]
fn a_menu_opens_upwards_where_there_is_no_room() {
    let mut ui = small_ui(None, 260.0);
    ui.click(70.0, 275.0);
    let (_, y, _) = ui.shown(MENU).unwrap();
    near(y, 200.0, 1e-9);
}

#[test]
fn lint_finds_a_menu_that_is_not_one_and_a_drag_without_travel() {
    let markup = small(None, 20.0);
    let not_a_menu = markup.replace(
        &format!("\"opens\":\"{MENU}\""),
        &format!("\"opens\":\"{DROP}\""),
    );
    assert_ne!(markup, not_a_menu);
    assert_eq!(errors(&not_a_menu, &small_catalog()).len(), 1);
    let stuck = Sweep {
        slow_px: 0.0,
        fast_px: 200.0,
        slow: 0.05,
        fast: 1.0,
    };
    let found = errors(&small(Some(stuck), 20.0), &small_catalog());
    assert_eq!(found.len(), 1, "{found:?}");
}

/// An embedded strip: the host's own words for the same things.
#[cfg(feature = "embed")]
mod embedded {
    use super::*;
    use frame::embed::{Button, DocumentView, Embed, EmbedHost, Pointer};
    use frame::surface::runtime::Surface;

    fn embed(markup: &str, catalog: Catalog) -> Embed {
        let scene = frame::document::text::parse(markup, Default::default()).unwrap();
        let host = EmbedHost::Strip;
        Embed::new(
            DocumentView::new(Surface::from_scene(scene), catalog, host),
            host,
        )
    }

    fn real(e: &Embed, addr: &str) -> f64 {
        e.runtime().real(&ParamAddr::new(addr)).unwrap()
    }

    /// Where page point (`x`, `y`) of a `w` wide page is in the strip.
    fn at(e: &Embed, w: f64, x: f64, y: f64) -> (f64, f64) {
        let k = e.size().0 / w;
        (x * k, y * k)
    }

    #[test]
    fn a_double_click_adds_a_band_and_keeps_it_in_the_hand() {
        let mut e = embed(&eq_face(&canvas(), &handle(), &panel(), ""), eq_catalog());
        let off = (1..=BANDS).map(|n| ParamValue {
            addr: ParamAddr::new(format!("eq/b{n}_used")),
            value: 0.0,
        });
        e.apply_values(off);
        let (x, y) = at(&e, W, 400.0, 150.0);
        let button = Button::Left;
        let mods = Modifiers::default();
        e.pointer(Pointer::Down { x, y, button, mods }, 0.0);
        e.pointer(Pointer::Up { x, y, button }, 40.0);
        let done = e.pointer(Pointer::DoubleClick { x, y, button }, 120.0);
        assert!(done.handled && done.redraw);
        near(real(&e, "eq/b1_used"), 1.0, 1e-9);
        let before = real(&e, "eq/b1_freq");
        let (x, y) = at(&e, W, 500.0, 150.0);
        e.pointer(Pointer::Move { x, y }, 140.0);
        e.pointer(Pointer::Up { x, y, button }, 160.0);
        assert!(real(&e, "eq/b1_freq") > before * 2.0);
    }

    #[test]
    fn keys_and_modifiers_reach_it() {
        let mut e = embed(&small(None, 20.0), small_catalog());
        e.set_key_ups(true);
        let button = Button::Left;
        let mods = Modifiers::default();
        let (x, y) = at(&e, 400.0, 320.0, 120.0);
        e.pointer(Pointer::Down { x, y, button, mods }, 0.0);
        e.pointer(Pointer::Up { x, y, button }, 10.0);
        assert!(e.key(Key::Space, mods, 20.0).handled);
        near(real(&e, "fx/hold"), 1.0, 1e-9);
        e.key_up(Key::Space, 60.0);
        near(real(&e, "fx/hold"), 0.0, 1e-9);

        // Fine half-way through a drag, as the host says.
        let k = e.size().0 / 400.0;
        let (x, y) = at(&e, 400.0, 220.0, 120.0);
        e.pointer(Pointer::Down { x, y, button, mods }, 100.0);
        e.pointer(Pointer::Move { x, y: y - 40.0 * k }, 110.0);
        near(real(&e, "fx/drive"), 0.2, 1e-6);
        e.set_modifiers(Modifiers { fine: true, ..mods });
        e.pointer(Pointer::Move { x, y: y - 80.0 * k }, 120.0);
        near(real(&e, "fx/drive"), 0.22, 1e-6);
        e.pointer(Pointer::Up { x, y, button }, 130.0);
    }
}
