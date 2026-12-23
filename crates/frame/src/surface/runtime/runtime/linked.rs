//! Params that go along with a control as it is dragged or turned
//! ([`Link`](crate::surface::proto::Link)): each from where it stood, by a
//! share of how far the control's own value has gone.

use crate::document::proto::NodeId;
use crate::surface::proto::{Binding, Chord, EditPhase, ParamAddr};

use super::{EngineCall, Runtime};

/// One link, from the start of what moves it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Linked {
    leads: ParamAddr,
    from: f64,
    follows: ParamAddr,
    start: f64,
    by: f64,
    /// The leading value it was last set for.
    at: f64,
    begun: bool,
}

impl Runtime {
    /// Take up the links of `id`, and of what is dragged with it.
    pub(super) fn link(&mut self, id: NodeId, held: Chord) {
        self.ui.linked.clear();
        let mut ids = vec![id];
        if let Some((_, starts)) = &self.ui.group {
            ids.extend(starts.keys().filter(|k| **k != id));
        }
        let controls = || ids.iter().filter_map(|i| self.surface.controls.get(i));
        let leads: Vec<&ParamAddr> = controls().filter_map(|c| c.leading_param()).collect();
        let mut out: Vec<Linked> = Vec::new();
        for c in controls() {
            let (Some(i), Some(own)) = (&c.interact, c.leading_param()) else {
                continue;
            };
            for l in &i.links {
                // One that is itself in the hand goes with the hand.
                if l.chord.is_some_and(|k| k != held)
                    || l.when.as_ref().is_some_and(|w| !self.holds(w))
                    || leads.contains(&&l.target)
                    || out.iter().any(|o| o.follows == l.target)
                {
                    continue;
                }
                if let (Some(from), Some(start)) = (self.real(own), self.real(&l.target)) {
                    out.push(Linked {
                        leads: own.clone(),
                        from,
                        follows: l.target.clone(),
                        start,
                        by: l.by,
                        at: from,
                        begun: false,
                    });
                }
            }
        }
        self.ui.linked = out;
    }

    /// Bring what is linked to where the leading values are now.
    pub(super) fn follow_links(&mut self, t: f64, calls: &mut Vec<EngineCall>) {
        let mut linked = std::mem::take(&mut self.ui.linked);
        for l in &mut linked {
            let Some(now) = self.real(&l.leads).filter(|v| *v != l.at) else {
                continue;
            };
            l.at = now;
            if !l.begun {
                l.begun = true;
                self.send_real(&l.follows, l.start, EditPhase::Begin, t, calls);
            }
            let to = l.start + (now - l.from) * l.by;
            self.send_real(&l.follows, to, EditPhase::Change, t, calls);
        }
        self.ui.linked = linked;
    }

    /// Let go of what is linked, where it is.
    pub(super) fn unlink(&mut self, t: f64) -> Vec<EngineCall> {
        let mut calls = Vec::new();
        for l in std::mem::take(&mut self.ui.linked) {
            if l.begun
                && let Some(now) = self.real(&l.follows)
            {
                self.send_real(&l.follows, now, EditPhase::End, t, &mut calls);
            }
        }
        calls
    }

    /// Set a param to `real` engineering units, as part of a gesture.
    pub(super) fn send_real(
        &mut self,
        addr: &ParamAddr,
        real: f64,
        phase: EditPhase,
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) {
        if let Some(n) = self.normalized(addr, real) {
            self.send(&Binding::param(addr.0.clone()), n, phase, t, calls);
        }
    }
}
