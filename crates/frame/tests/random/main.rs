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

use random::{
    Hand, Rng, Side as _, moving_catalog, moving_face, moving_hand, parted, report, seeds,
};

side!(this, frame);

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
        for _ in 0..steps {
            let op = hand.next(&mut r);
            log.push(op.clone());
            let (a, b) = (anew.apply(&op).0, kept.apply(&op).0);
            assert_eq!(a, b, "{}", report(seed, &log, "answered apart"));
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
