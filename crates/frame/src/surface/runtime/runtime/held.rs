//! The furthest reading of a feed, held and let fall
//! ([`Hold`](crate::surface::proto::Hold)).

use crate::document::proto::NodeId;
use crate::surface::proto::{Control, EntryId, Hold, StreamFrame};

use super::Runtime;

/// What a control holds.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Held {
    /// The furthest value, and when (ms) it was read.
    far: f64,
    at: f64,
    latest: f64,
    from: EntryId,
}

impl Hold {
    /// Whether `a` is as far as `b`, or further.
    fn beyond(&self, a: f64, b: f64) -> bool {
        if self.lowest { a <= b } else { a >= b }
    }
}

impl Held {
    /// What is left of the furthest value at `t`.
    fn fallen(&self, rule: &Hold, t: f64) -> f64 {
        let by = rule.fall * ((t - self.at - rule.hold_ms).max(0.0) / 1000.0);
        if rule.lowest {
            self.far + by
        } else {
            self.far - by
        }
    }

    /// The value shown at `t`: never short of what is read now.
    fn value(&self, rule: &Hold, t: f64) -> f64 {
        let fallen = self.fallen(rule, t);
        if rule.beyond(self.latest, fallen) {
            self.latest
        } else {
            fallen
        }
    }
}

impl Runtime {
    /// Take a frame in for the controls that hold on to it.
    pub(super) fn hold_frame(&mut self, frame: &StreamFrame, t: f64) {
        for id in self.index.fed(&frame.id) {
            let Some(control) = self.surface.controls.get(id) else {
                continue;
            };
            let Some(rule) = &control.hold else { continue };
            let tap = self.tap(control).filter(|tap| tap.stream == frame.id);
            let channel = |c: Option<u8>| usize::from(c.unwrap_or(0));
            let Some(v) = tap
                .and_then(|tap| frame.values.get(channel(tap.channel)).copied())
                .filter(|v| v.is_finite())
            else {
                continue;
            };
            let kept = self.held.get(id).filter(|h| h.from == frame.id);
            let far = kept.filter(|h| !rule.beyond(v, h.fallen(rule, t)));
            let new = Held {
                far: far.map_or(v, |h| h.far),
                at: far.map_or(t, |h| h.at),
                latest: v,
                from: frame.id.clone(),
            };
            self.held.insert(*id, new);
        }
    }

    /// What `id` holds of the feed it reads now.
    fn held_of(&self, id: NodeId, control: &Control) -> Option<&Held> {
        let held = self.held.get(&id)?;
        (self.tap(control)?.stream == held.from).then_some(held)
    }

    /// What `id` holds at `t`, in the feed's units.
    pub(super) fn held_value(&self, id: NodeId, control: &Control, t: f64) -> Option<f64> {
        let rule = control.hold.as_ref()?;
        Some(self.held_of(id, control)?.value(rule, t))
    }

    /// Start again from what is read next.
    pub(super) fn restart(&mut self, id: NodeId) {
        self.held.remove(&id);
    }

    /// Whether something held is on its way down.
    pub(super) fn held_falling(&self) -> bool {
        self.held.keys().any(|id| {
            let falling = |c: &Control| {
                let (rule, h) = (c.hold.as_ref()?, self.held_of(*id, c)?);
                Some(rule.fall > 0.0 && !rule.beyond(h.latest, h.fallen(rule, self.now())))
            };
            let control = self.surface.controls.get(id);
            control.and_then(falling).unwrap_or(false)
        })
    }
}
