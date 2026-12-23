//! Faces worked at random: a frame taken up from the last one is a frame made
//! anew, whatever happened in between.

#[path = "../support/big_face.rs"]
#[allow(dead_code)]
mod big_face;
#[path = "../interactions/common.rs"]
#[allow(dead_code)]
mod common;
#[allow(dead_code)]
#[path = "mod.rs"]
mod random;

use std::collections::BTreeSet;

use random::{
    Edit, Hand, Op, Rng, Side as _, busy_catalog, busy_face, busy_hand, moving_catalog,
    moving_face, moving_hand, parted, report, seeds,
};

side!(this, frame);

/// The gestures the engine was told of and not yet the end of. Each begins
/// once, changes only while it is open, and says numbers.
fn follow(open: &mut BTreeSet<String>, edits: Vec<Edit>) -> Option<String> {
    let mut why = None;
    for (addr, phase, value) in edits {
        let fits = match phase {
            0 => open.insert(addr.clone()),
            1 => open.contains(&addr),
            _ => {
                open.remove(&addr);
                true
            }
        };
        if !fits || !value.is_finite() {
            why = Some(format!("{addr}: phase {phase} at {value}, open: {open:?}"));
        }
    }
    why
}

/// Two runtimes given the same: one makes every frame anew, the other goes on
/// from its last.
fn kept(
    faces: &[String],
    catalog: &frame::surface::proto::Catalog,
    hand: impl Fn() -> Hand,
    seeds: std::ops::Range<u64>,
    steps: usize,
) {
    let catalog = serde_json::to_string(catalog).unwrap();
    for seed in seeds {
        let (mut r, mut hand, mut log) = (Rng::new(seed), hand(), Vec::new());
        let mut anew = this::Side::start(faces, &catalog);
        let mut kept = this::Side::start(faces, &catalog);
        let mut open = BTreeSet::new();
        for step in 0..steps + 2 {
            // At last all is let go, and what is coalesced comes out.
            let op = match step.checked_sub(steps) {
                None => hand.next(&mut r),
                Some(0) => Op::Up(hand.at.0, hand.at.1),
                Some(_) => Op::Time(900.0),
            };
            log.push(op.clone());
            let ((a, edits), (b, _)) = (anew.apply(&op), kept.apply(&op));
            assert_eq!(a, b, "{}", report(seed, &log, "answered apart"));
            if let Some(why) = follow(&mut open, edits) {
                panic!("{}", report(seed, &log, &why));
            }
            if r.below(3) == 0 {
                continue;
            }
            let a = anew.rt.frame(anew.t);
            let page = kept.rt.surface().scene.pages()[0];
            let b = kept.rt.draw(kept.t, page, &[]);
            let mut why = parted(&this::painted(&a), &this::painted(&b));
            if a != *b {
                why.get_or_insert_with(|| "the frames differ".into());
            }
            if anew.animating() != kept.animating() {
                why.get_or_insert_with(|| "only one is moving".into());
            }
            kept.rt.keep(b);
            if let Some(why) = why {
                panic!("{}", report(seed, &log, &why));
            }
        }
        let why = format!("left open: {open:?}");
        assert!(open.is_empty(), "{}", report(seed, &log, &why));
    }
}

#[test]
fn a_moving_face_is_the_same_kept_or_made_anew() {
    let faces: Vec<String> = (0..4).map(moving_face).collect();
    kept(&faces, &moving_catalog(), moving_hand, seeds(1..41), 120);
}

#[test]
fn so_is_a_large_one() {
    let catalog = big_face::catalog();
    let hand = || Hand::of(&catalog, (big_face::W, big_face::H), &[], &[]);
    kept(&[big_face::markup()], &catalog, hand, seeds(1..5), 80);
}

#[test]
fn so_is_one_that_is_dragged_every_way_there_is() {
    let faces: Vec<String> = (0..4).map(busy_face).collect();
    kept(&faces, &busy_catalog(), busy_hand, seeds(1..81), 160);
}
