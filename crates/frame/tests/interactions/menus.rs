//! Rows of a context menu that run for all that is selected.

use crate::common::*;
use frame::surface::proto::*;
use frame::surface::runtime::EngineCall;
use uuid::Uuid;

const MENU: Uuid = id(70);

fn row(i: u128) -> Uuid {
    id(71 + i)
}

/// A menu on the handles: on/off, a type, up for negative, back to 0, delete.
fn face(each: bool) -> Ui {
    let addr = |p: &str| ParamAddr::new(format!("eq/b{{n}}_{p}"));
    let rows = [
        Command::Toggle { addr: addr("on") },
        Command::Cycle {
            addr: addr("shape"),
        },
        Command::Invert { addr: addr("gain") },
        Command::Remove,
    ];
    let items = rows
        .into_iter()
        .enumerate()
        .map(|(i, c)| MenuItem {
            each,
            ..MenuItem::action(row(i as u128), vec![c])
        })
        .collect();
    let menu = Control::new(ControlKind::Menu {
        items,
        context: Some(BAND),
    });
    let body: String = (0..4)
        .map(|i| {
            let at = format!("name=\"row {i}\" x=0 y={} w=100 h=20", i * 20);
            el("Frame", row(i), &at, None, "")
        })
        .collect();
    let menu = el(
        "Frame",
        MENU,
        "name=\"menu\" w=100 h=80 fill=\"#222222\"",
        Some(&menu),
        &body,
    );
    let mut h = handle();
    h.interact.as_mut().unwrap().menu = Some(MENU);
    let markup = eq_face(&canvas(), &h, &panel(), &menu);
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    for (n, gain) in [(1, 3.0), (2, -6.0), (3, 1.0)] {
        ui.band(n, 200.0 * 5f64.powi(n as i32 - 1), gain);
        ui.set(&format!("eq/b{n}_shape"), f64::from(n));
        ui.set(&format!("eq/b{n}_on"), f64::from(u8::from(n != 2)));
    }
    ui.wait(16.0);
    ui
}

/// Right-click band `n` and pick row `i`.
fn pick(ui: &mut Ui, n: u32, i: u32) {
    let (x, y) = ui.middle(&format!("handle {n}"));
    let calls = ui.rt.context_click(x, y, ui.t);
    ui.echo(calls);
    assert_eq!(ui.rt.open_menus().len(), 1);
    let (x, y) = ui.middle(&format!("row {i}"));
    ui.click(x, y);
    assert!(ui.rt.open_menus().is_empty());
}

fn select(ui: &mut Ui, bands: &[u32]) {
    let ids: Vec<_> = bands
        .iter()
        .map(|n| ui.instance(&format!("handle {n}")))
        .collect();
    ui.rt.select(&ids);
}

fn all(ui: &Ui, param: &str) -> [f64; 3] {
    [1, 2, 3].map(|n| ui.real(&format!("eq/b{n}_{param}")))
}

#[test]
fn a_row_runs_for_the_one_it_was_opened_on() {
    let mut ui = face(false);
    select(&mut ui, &[1, 2]);
    pick(&mut ui, 1, 0);
    assert_eq!(all(&ui, "on"), [0.0, 0.0, 1.0]);
    pick(&mut ui, 1, 3);
    assert_eq!(all(&ui, "used"), [0.0, 1.0, 1.0]);
}

#[test]
fn each_runs_for_all_that_is_selected() {
    let mut ui = face(true);
    select(&mut ui, &[1, 2]);
    // One was on and one off: both go where the first goes.
    pick(&mut ui, 1, 0);
    assert_eq!(all(&ui, "on"), [0.0, 0.0, 1.0]);
    pick(&mut ui, 1, 0);
    assert_eq!(all(&ui, "on"), [1.0, 1.0, 1.0]);
    pick(&mut ui, 2, 1);
    assert_eq!(all(&ui, "shape"), [3.0, 3.0, 3.0]);
    // Each upside down by itself.
    pick(&mut ui, 1, 2);
    let gains = all(&ui, "gain");
    near(gains[0], -3.0, 1e-6);
    near(gains[1], 6.0, 1e-6);
    near(gains[2], 1.0, 1e-6);
    ui.calls.clear();
    pick(&mut ui, 1, 3);
    assert_eq!(all(&ui, "used"), [0.0, 0.0, 1.0]);
    assert!(ui.rt.selection().is_empty());
    let sent = ui.calls.iter().filter(|c| match c {
        EngineCall::SetParam { addr, .. } => addr.0.ends_with("_used"),
        _ => false,
    });
    assert_eq!(sent.count(), 2);
}

#[test]
fn opened_on_one_that_is_not_selected_it_is_for_that_one() {
    let mut ui = face(true);
    select(&mut ui, &[1, 2]);
    pick(&mut ui, 3, 0);
    assert_eq!(all(&ui, "on"), [1.0, 0.0, 0.0]);
}
