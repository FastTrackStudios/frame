//! What spectra leave behind: the levels of a feed, falling 60 dB in the
//! seconds each frequency is given, for the curves that show a tail
//! ([`CurveRegistry::register_ringing`](crate::surface::runtime::curves::CurveRegistry::register_ringing)).

use std::hash::Hasher as _;
use std::sync::Arc;

use crate::document::proto::ShaderInputSource;
use crate::surface::proto::{Axis, ControlKind, CurveInput, EntryId, InputSource};
use crate::surface::runtime::curves::{
    CurveInputs, FeedValues, Ringing, TAIL_FLOOR, decay_seconds, fallen, heard,
};

use super::{Runtime, hash_sources};

/// One feed's levels as one curve's inputs let them fall.
#[derive(Debug, Clone)]
pub(super) struct Tail {
    key: u64,
    inputs: Vec<CurveInput>,
    /// The levels at `at` (ms); empty until a frame came.
    levels: Arc<Vec<f64>>,
    at: f64,
}

fn key(inputs: &[CurveInput]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    hash_sources(inputs, &mut h);
    h.finish()
}

fn feed_of(inputs: &[CurveInput]) -> Option<&EntryId> {
    inputs.iter().find_map(|i| match &i.source {
        InputSource::Feed { id } if i.name == "spectrum" => Some(id),
        _ => None,
    })
}

/// The middle of bin `i` of `n` over `band`.
fn middle(band: (f64, f64), i: usize, n: usize) -> f64 {
    band.0 * (band.1 / band.0).powf((i as f64 + 0.5) / n as f64)
}

impl Runtime {
    /// Find the curves that show a tail: once, and again when the providers
    /// may have changed.
    pub(super) fn find_tails(&mut self) {
        let mut found: Vec<Tail> = Vec::new();
        let mut take = |provider: &str, inputs: &[CurveInput]| {
            let key = key(inputs);
            if self.curves.is_ringing(provider)
                && feed_of(inputs).is_some()
                && !found.iter().any(|t| t.key == key)
            {
                let was = self.tails.iter().flatten().find(|t| t.key == key);
                found.push(was.cloned().unwrap_or_else(|| Tail {
                    key,
                    inputs: inputs.to_vec(),
                    levels: Arc::default(),
                    at: 0.0,
                }));
            }
        };
        for c in self.surface.controls.values() {
            let ControlKind::Curve {
                provider, inputs, ..
            } = &c.kind
            else {
                continue;
            };
            take(provider, inputs);
            if let Some(b) = &c.between {
                let own = if b.inputs.is_empty() {
                    inputs
                } else {
                    &b.inputs
                };
                take(b.provider.as_deref().unwrap_or(provider), own);
            }
        }
        let nodes = self.surface.scene.nodes.values();
        for i in nodes
            .filter_map(|n| n.shader.as_ref())
            .flat_map(|s| &s.inputs)
        {
            if let ShaderInputSource::Curve {
                provider, inputs, ..
            } = &i.source
            {
                take(provider, inputs);
            }
        }
        self.tails = Some(found);
    }

    /// A frame of feed `id` came at `t`: what was there falls until now, and
    /// the new levels lift it where they are louder.
    pub(super) fn feed_tails(&mut self, id: &EntryId, t: f64) {
        if self.tails.is_none() {
            self.find_tails();
        }
        let Some(mut tails) = self.tails.take() else {
            return;
        };
        for tail in tails.iter_mut().filter(|x| feed_of(&x.inputs) == Some(id)) {
            let Some(new) = self.feed_values(id) else {
                continue;
            };
            let Some(band) = new.band.filter(|(a, b)| *a > 0.0 && b > a) else {
                continue;
            };
            let n = new.values.len();
            let args = self.tail_args(tail);
            let decay = decay_seconds(&args);
            let s = (t - tail.at).max(0.0) / 1000.0;
            let was = FeedValues {
                values: std::mem::take(&mut tail.levels),
                band: Some(band),
            };
            let same = was.values.len() == n;
            let levels = new.values.iter().enumerate().map(|(i, v)| {
                let v = heard(*v);
                let f = middle(band, i, n);
                let old = if same {
                    Some(was.values[i])
                } else {
                    was.level(f, f, f)
                };
                old.map_or(v, |l| v.max(fallen(l, s, decay.at(f))))
            });
            tail.levels = Arc::new(levels.collect());
            tail.at = t.max(tail.at);
        }
        self.tails = Some(tails);
    }

    fn tail(&self, inputs: &[CurveInput]) -> Option<&Tail> {
        let key = key(inputs);
        let tails = self.tails.as_ref()?;
        tails.iter().find(|t| t.key == key && !t.levels.is_empty())
    }

    fn tail_args(&self, tail: &Tail) -> CurveInputs {
        self.curve_args(&tail.inputs, &Axis::Linear { min: 0.0, max: 1.0 })
    }

    /// The tail `inputs` ask for, as old as it is now.
    pub(super) fn ringing(&self, inputs: &[CurveInput]) -> Option<Ringing> {
        let tail = self.tail(inputs)?;
        let band = self.feed_values(feed_of(inputs)?)?.band;
        Some(Ringing {
            levels: FeedValues {
                values: tail.levels.clone(),
                band,
            },
            age: (self.now() - tail.at).max(0.0) / 1000.0,
        })
    }

    /// Now, or when the tail `inputs` ask for came to rest: it looks the same
    /// from then on.
    pub(super) fn ringing_until_rest(&self, inputs: &[CurveInput]) -> f64 {
        self.tail(inputs)
            .map_or(0.0, |t| self.now().min(self.rest(t)))
    }

    /// Whether any tail still falls.
    pub(super) fn tails_falling(&self) -> bool {
        let now = self.now();
        let tails = self.tails.iter().flatten();
        tails
            .filter(|t| !t.levels.is_empty())
            .any(|t| now < self.rest(t))
    }

    /// When (ms) every level of `tail` is down at the live one, or at its floor.
    fn rest(&self, tail: &Tail) -> f64 {
        let live = feed_of(&tail.inputs).and_then(|id| self.feed_values(id));
        let Some((live, band)) = live.and_then(|l| l.band.map(|b| (l, b))) else {
            return tail.at;
        };
        let args = self.tail_args(tail);
        let decay = decay_seconds(&args);
        let floor = args.or("floor", TAIL_FLOOR);
        let n = tail.levels.len();
        let longest = tail
            .levels
            .iter()
            .zip(live.values.iter())
            .enumerate()
            .map(|(i, (level, live))| {
                let above = level - heard(*live).max(floor);
                if above > 0.0 {
                    above * decay.at(middle(band, i, n)) / 60.0
                } else {
                    0.0
                }
            })
            // One that never falls does not move.
            .filter(|s| s.is_finite())
            .fold(0.0, f64::max);
        tail.at + longest * 1000.0
    }
}
