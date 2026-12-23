//! Params that go along with a control as it is dragged or turned
//! ([`Link`](crate::surface::proto::Link)): each from where it stood, by a
//! share of how far the control's own value has gone.

use crate::document::proto::NodeId;
use crate::surface::proto::{Binding, Chord, Control, ControlKind, EditPhase, ParamAddr, Source};

use super::{EngineCall, Runtime};

/// One link, from the start of what moves it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Linked {
    /// The control in the hand (or turned) that it goes along with.
    hand: NodeId,
    leads: ParamAddr,
    from: f64,
    follows: ParamAddr,
    start: f64,
    by: f64,
    /// The leading value it was last set for.
    at: f64,
    begun: bool,
}

/// The params a hand on `control` moves.
fn moved_by(control: &Control) -> impl Iterator<Item = &ParamAddr> {
    let handle = match &control.kind {
        ControlKind::Handle { x, y, wheel, .. } => [x.as_ref(), y.as_ref(), wheel.as_ref()],
        _ => [None; 3],
    };
    let own = [control.binding.as_ref(), control.y_binding.as_ref()];
    let all = own.into_iter().chain(handle).flatten();
    all.filter_map(|b| match &b.source {
        Source::Param { addr } => Some(addr),
        _ => None,
    })
}

impl Runtime {
    /// Whether anything goes along with `id` now.
    pub(super) fn leads(&self, id: NodeId) -> bool {
        self.ui.linked.iter().any(|l| l.hand == id)
    }

    /// Take up the links of `id`, and of what is dragged with it, beside
    /// those of other controls that are held (a footswitch, a key).
    pub(super) fn link(&mut self, id: NodeId, held: Chord) {
        let mut ids = vec![id];
        if let Some((_, starts)) = &self.ui.group {
            ids.extend(starts.keys().filter(|k| **k != id));
        }
        let controls = || ids.iter().filter_map(|i| self.surface.controls.get(i));
        let leads: Vec<&ParamAddr> = controls().filter_map(|c| c.leading_param()).collect();
        let others = &self.ui.linked;
        let mut out: Vec<Linked> = Vec::new();
        for c in controls() {
            let (Some(i), Some(own)) = (&c.interact, c.leading_param()) else {
                continue;
            };
            for l in &i.links {
                // One that is itself in a hand goes with that hand.
                if l.chord.is_some_and(|k| k != held)
                    || l.when.as_ref().is_some_and(|w| !self.holds(w))
                    || leads.contains(&&l.target)
                    || self.coalescer.open().contains(&l.target)
                    || out.iter().any(|o| o.follows == l.target)
                    || others
                        .iter()
                        .any(|o| o.follows == l.target || o.leads == l.target)
                {
                    continue;
                }
                if let (Some(from), Some(start)) = (self.real(own), self.real(&l.target)) {
                    out.push(Linked {
                        hand: id,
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
        self.ui.linked.extend(out);
    }

    /// Bring what goes along with `id` to where the leading values are now.
    pub(super) fn follow_links(&mut self, id: NodeId, t: f64, calls: &mut Vec<EngineCall>) {
        let mut linked = std::mem::take(&mut self.ui.linked);
        for l in linked.iter_mut().filter(|l| l.hand == id) {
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

    /// Let go of what goes along with `id`, where it is.
    pub(super) fn unlink(&mut self, id: NodeId, t: f64) -> Vec<EngineCall> {
        self.let_go_of(|l| l.hand == id, t)
    }

    /// `id` is pressed: what it moves goes along with nothing else any more.
    pub(super) fn take_over(&mut self, id: NodeId, t: f64) -> Vec<EngineCall> {
        if self.ui.linked.is_empty() {
            return Vec::new();
        }
        let mut ids = vec![id];
        if let Some((_, starts)) = self.ui.group.as_ref().filter(|(g, _)| *g == id) {
            ids.extend(starts.keys());
        }
        let controls = ids.iter().filter_map(|i| self.surface.controls.get(i));
        let moves: Vec<ParamAddr> = controls.flat_map(moved_by).cloned().collect();
        self.let_go_of(|l| l.hand != id && moves.contains(&l.follows), t)
    }

    fn let_go_of(&mut self, which: impl Fn(&Linked) -> bool, t: f64) -> Vec<EngineCall> {
        let mut calls = Vec::new();
        let linked = std::mem::take(&mut self.ui.linked);
        let (over, rest): (Vec<_>, Vec<_>) = linked.into_iter().partition(which);
        self.ui.linked = rest;
        for l in over {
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
