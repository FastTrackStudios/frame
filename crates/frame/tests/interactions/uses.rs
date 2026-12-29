//! Items of a repeat that are there by their values, without a switch.

use frame::surface::proto::*;
use frame::surface::runtime::{Input, Key};

use crate::common::*;

/// Bands that count once their gain is not 0, or they are a cut.
fn uses() -> Uses {
    Uses {
        when: vec![
            Condition::any_of("eq/b{n}_gain", &[0.0]).negated(),
            Condition::any_of("eq/b{n}_shape", &[3.0, 4.0]),
        ],
        make: vec![Assign::new("eq/b{n}_gain", 3.0)],
        clear: vec![
            Assign::new("eq/b{n}_gain", 0.0),
            Assign::new("eq/b{n}_shape", 0.0),
        ],
        none: false,
    }
}

fn markup(uses: Uses) -> String {
    let json = serde_json::to_string(&uses).unwrap();
    let old = "\"used\":\"eq/b{n}_used\"";
    let whole = eq_face(&canvas(), &handle(), &panel(), "");
    let at = whole.find(old).expect("the repeat");
    // The repeat's control, with `uses` in place of its `used`.
    let whole = whole.replacen(old, "\"used\":null", 1);
    let end = at + whole[at..].find("}}").expect("its end") + 2;
    format!("{},\"uses\":{json}{}", &whole[..end], &whole[end..])
}

fn face() -> Ui {
    let markup = markup(uses());
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    // Nothing of these faces reads the switch.
    for n in 1..=BANDS {
        ui.set(&format!("eq/b{n}_gain"), 0.0);
        ui.set(&format!("eq/b{n}_shape"), 0.0);
    }
    ui
}

fn there(ui: &Ui) -> Vec<u32> {
    let s = ui.frame();
    (1..=BANDS)
        .filter(|n| find(&s, &format!("band {n}")).is_some_and(|b| b.visible))
        .collect()
}

#[test]
fn an_item_is_there_while_one_of_its_conditions_holds() {
    let mut ui = face();
    assert_eq!(there(&ui), Vec::<u32>::new());
    ui.set("eq/b2_gain", -4.0);
    ui.set("eq/b4_shape", 3.0);
    assert_eq!(there(&ui), vec![2, 4]);
    // One that is there can be taken hold of, one that is not can't.
    let (x, y) = ui.middle("handle 2");
    ui.press(x, y);
    ui.drag_to(x, y - 20.0, 4);
    ui.release();
    assert!(ui.real("eq/b2_gain") > -4.0);
    ui.set("eq/b2_gain", 0.0);
    assert_eq!(there(&ui), vec![4]);
}

#[test]
fn a_double_click_takes_the_first_free_item_and_delete_frees_it() {
    let mut ui = face();
    ui.set("eq/b1_gain", 6.0);
    ui.set("eq/b2_q", 9.0);
    // On the 0 dB line the add gives it no gain of its own that would do.
    ui.click(300.0, 60.0);
    ui.press(300.0, 60.0);
    ui.input(Input::DoubleClick);
    ui.release();
    assert_eq!(there(&ui), vec![1, 2]);
    let (x, y) = ui.middle("handle 2");
    near(x, 300.0, 1.0);
    near(y, 60.0, 1.0);
    assert!(ui.real("eq/b2_q") < 9.0, "it starts from its defaults");
    assert!(ui.key(Key::Delete));
    assert_eq!(there(&ui), vec![1]);
    near(ui.real("eq/b2_gain"), 0.0, 1e-9);
}

#[test]
fn lint_wants_a_repeat_a_condition_and_a_way_out() {
    let all = |markup: &str| {
        let scene = frame::document::text::parse(markup, Default::default()).unwrap();
        let found = frame::design::lint::lint(&scene, &eq_catalog(), &Default::default());
        let found = found.into_iter().map(|i| i.message);
        found.collect::<Vec<_>>().join("\n")
    };
    assert!(
        !all(&markup(uses())).contains("used"),
        "{}",
        all(&markup(uses()))
    );
    let mut stuck = uses();
    stuck.clear.pop();
    assert!(all(&markup(stuck)).contains("may still be used"));
    let none = Uses {
        when: Vec::new(),
        ..uses()
    };
    assert!(
        errors(&markup(none), &eq_catalog())
            .join("\n")
            .contains("no condition")
    );
    let gone = Uses {
        when: vec![Condition::on("eq/b{n}_nothing")],
        ..uses()
    };
    assert!(
        errors(&markup(gone), &eq_catalog())
            .join("\n")
            .contains("eq/b1_nothing")
    );
    let mut misplaced = canvas();
    misplaced.uses = Some(uses());
    let face = eq_face(&misplaced, &handle(), &panel(), "");
    assert!(
        errors(&face, &eq_catalog())
            .join("\n")
            .contains("only a repeat")
    );
}

#[test]
fn a_choice_picks_the_one_that_shows() {
    let one = Uses {
        when: vec![Condition::place("eq/range")],
        ..Uses::default()
    };
    let markup = markup(one);
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    for place in [0, 2, 1] {
        ui.set("eq/range", f64::from(place));
        assert_eq!(there(&ui), vec![place + 1]);
    }
}

#[test]
fn one_stands_in_while_none_holds() {
    let still = Uses {
        none: true,
        ..Uses {
            when: uses().when,
            ..Uses::default()
        }
    };
    let markup = markup(still);
    assert_eq!(errors(&markup, &eq_catalog()), Vec::<String>::new());
    let mut ui = Ui::new(&markup, eq_catalog());
    for n in 1..=BANDS {
        ui.set(&format!("eq/b{n}_gain"), 0.0);
        ui.set(&format!("eq/b{n}_shape"), 0.0);
    }
    let all = (1..=BANDS).collect::<Vec<_>>();
    assert_eq!(there(&ui), all);
    ui.set("eq/b2_gain", 3.0);
    assert_eq!(
        there(&ui),
        all.into_iter().filter(|n| *n != 2).collect::<Vec<_>>()
    );
}
