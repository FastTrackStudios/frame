//! This commit against another: worked the same, they answer and paint the
//! same. Built by `scripts/check-against.sh`, with the other as `frame_old`.

#![cfg(test)]

#[allow(dead_code)]
mod big_face;
#[allow(dead_code)]
mod common;
#[allow(dead_code)]
mod random;

use random::{Hand, Rng, Side, moving_catalog, moving_face, moving_hand, parted, report, seeds};

side!(new, frame);
side!(old, frame_old);

fn same(
    faces: &[String],
    catalog: &frame::surface::proto::Catalog,
    hand: impl Fn() -> Hand,
    seeds: std::ops::Range<u64>,
    steps: usize,
) {
    let catalog = serde_json::to_string(catalog).unwrap();
    for seed in seeds {
        let (mut r, mut hand, mut log) = (Rng::new(seed), hand(), Vec::new());
        let mut new = new::Side::start(faces, &catalog);
        let mut old = old::Side::start(faces, &catalog);
        for _ in 0..steps {
            let op = hand.next(&mut r);
            log.push(op.clone());
            let (a, b) = (new.apply(&op).0, old.apply(&op).0);
            assert_eq!(a, b, "{}", report(seed, &log, "answered apart"));
            if r.below(3) == 0 {
                continue;
            }
            if let Some(why) = parted(&new.paint(), &old.paint()) {
                panic!("{}", report(seed, &log, &why));
            }
        }
    }
}

#[test]
fn a_moving_face() {
    let faces: Vec<String> = (0..4).map(moving_face).collect();
    same(&faces, &moving_catalog(), moving_hand, seeds(1..301), 120);
}

#[test]
fn a_large_face() {
    let catalog = big_face::catalog();
    let hand = || Hand::of(&catalog, (big_face::W, big_face::H), &[], &[]);
    same(&[big_face::markup()], &catalog, hand, seeds(1..21), 80);
}
