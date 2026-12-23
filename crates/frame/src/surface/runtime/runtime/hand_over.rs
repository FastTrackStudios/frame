//! What is in the hand when the surface under it is replaced: a drag that
//! can't go on ends, and what the engine must hear of it waits for the next
//! call that returns something.

use crate::document::proto::NodeId;
use crate::surface::runtime::gesture::Input;

use super::{EngineCall, Runtime};

impl Runtime {
    /// The control in the hand is let go as if capture were lost: everything
    /// it began (the rest of its group too) ends.
    pub(super) fn end_drag(&mut self, t: f64) -> Vec<EngineCall> {
        let Some(id) = self.captured else {
            return Vec::new();
        };
        let calls = match self.drop_window(Input::Up { x: 0.0, y: 0.0, t }, t) {
            Some(calls) => calls,
            None => self.feed(id, Input::Cancel { t }, t),
        };
        self.captured = None;
        self.ui.group = None;
        self.ui.carry = None;
        self.ui.wheel_drag = None;
        self.ui.outside = None;
        self.ui.marquee = None;
        self.ui.grab = None;
        self.ui.reach = None;
        self.ui.press = None;
        calls
    }

    /// Whether `next` has control `id` just as it is here.
    fn same_in(&self, next: &Self, id: &NodeId) -> bool {
        let of = |rt: &Self| {
            let c = rt.surface.controls.get(id)?;
            let bound = (c.binding.clone(), c.y_binding.clone());
            Some((c.kind.clone(), bound, c.window.clone()))
        };
        of(self).is_some_and(|c| of(next) == Some(c))
    }

    /// Before `next` takes over: end what can't go on in it (a drag, unless
    /// `drags` and all of its controls are the same there; a button held by a
    /// key), and leave it the keys that are down and the calls nobody has had.
    pub(super) fn settle_into(&mut self, next: &mut Self, drags: bool) {
        next.fill_like(self);
        let t = self.now();
        let mut calls = std::mem::take(&mut self.owed);
        let goes_on = drags
            && self.captured.is_some_and(|id| self.same_in(next, &id))
            && self
                .ui
                .group
                .iter()
                .flat_map(|(_, starts)| starts.keys())
                .all(|id| self.same_in(next, id));
        if !goes_on {
            calls.extend(self.end_drag(t));
        }
        for h in std::mem::take(&mut self.ui.held_keys) {
            if h.presses {
                if !self.same_in(next, &h.node) {
                    let (x, y) = self.centre(h.node);
                    calls.extend(self.feed(h.node, Input::Up { x, y, t }, t));
                    continue;
                }
                if let Some(g) = self.gestures.get(&h.node) {
                    next.gestures.insert(h.node, g.clone());
                }
            }
            next.ui.held_keys.push(h);
        }
        next.ui.loose_keys = std::mem::take(&mut self.ui.loose_keys);
        next.owed = calls;
        next.key_ups = self.key_ups;
        next.set_now(t);
    }

    /// Give way to `next`, another build of what is shown here: a drag ends,
    /// keys that are down stay down, and what the engine must hear of it comes
    /// with `next`'s next [`Self::poll`] (or the next input).
    pub fn hand_over(&mut self, next: &mut Self) {
        self.settle_into(next, false);
    }

    /// `calls`, after those left from before.
    pub(super) fn with_owed(&mut self, calls: Vec<EngineCall>) -> Vec<EngineCall> {
        if self.owed.is_empty() {
            return calls;
        }
        let mut all = std::mem::take(&mut self.owed);
        all.extend(calls);
        all
    }
}
