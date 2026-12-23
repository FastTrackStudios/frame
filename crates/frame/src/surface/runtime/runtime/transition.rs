//! One part of a page going into another's place and back
//! ([`Transition`]): a panel shrinking into the chip that stands for it,
//! a card growing into a page, the rest fading around it.

use crate::document::proto::{NodeId, Prop, Transform};
use crate::surface::proto::{Control, ControlKind, Transition};

use super::Runtime;
use super::draw::set;
use super::ramp::Ramp;
use super::shown::Drawn;

impl Transition {
    /// How long all of it takes, ms.
    fn length(&self) -> f64 {
        self.fade
            .iter()
            .map(|f| f.delay_ms + f.ms)
            .fold(self.delay_ms + self.ms, f64::max)
    }
}

/// How far along something is that starts at `delay` and takes `ms`.
fn progress(at: f64, delay: f64, ms: f64) -> f64 {
    if at <= delay {
        // At the very start even a change without a time has not begun.
        0.0
    } else if ms <= 0.0 {
        1.0
    } else {
        ((at - delay) / ms).min(1.0)
    }
}

fn transition(c: &Control) -> Option<&Transition> {
    match &c.kind {
        ControlKind::Transition(t) => Some(t),
        _ => None,
    }
}

impl Runtime {
    /// The transitions of a surface.
    pub(super) fn transitions_of<'a>(
        controls: impl Iterator<Item = (&'a NodeId, &'a Control)>,
    ) -> Vec<NodeId> {
        controls
            .filter(|(_, c)| transition(c).is_some())
            .map(|(id, _)| *id)
            .collect()
    }

    fn each_transition(&self) -> impl Iterator<Item = (NodeId, &Transition)> {
        self.transitions
            .iter()
            .filter_map(|id| Some((*id, transition(self.surface.controls.get(id)?)?)))
    }

    /// Where a transition is on its time line: 0 = at home, its length =
    /// arrived (a hair past 0 when it takes no time at all).
    fn along(&self, id: NodeId, tr: &Transition) -> f64 {
        let len = tr.length();
        let k = self.ui.transitions.get(&id).map_or_else(
            || f64::from(u8::from(self.holds(&tr.when))),
            |r| r.at(self.now(), len),
        );
        k * len.max(f64::MIN_POSITIVE)
    }

    /// Note the ones whose condition changed. The first look is where they
    /// rest: a page opened on its other side does not travel there.
    pub(super) fn step_transitions(&mut self) {
        let now = self.now();
        for i in 0..self.transitions.len() {
            let id = self.transitions[i];
            let Some(tr) = self.surface.controls.get(&id).and_then(transition) else {
                continue;
            };
            let (on, len) = (self.holds(&tr.when), tr.length());
            self.ui
                .transitions
                .entry(id)
                .or_insert_with(|| Ramp::new(on))
                .turn(on, now, len);
        }
    }

    pub(super) fn transitions_moving(&self) -> bool {
        self.each_transition().any(|(id, tr)| {
            self.ui
                .transitions
                .get(&id)
                .is_some_and(|r| r.moving(self.now(), tr.length()))
        })
    }

    /// How far transition `id` has gone, 0..1 of its whole time.
    #[must_use]
    pub fn transition_progress(&self, id: NodeId) -> Option<f64> {
        let tr = transition(self.surface.controls.get(&id)?)?;
        let len = tr.length().max(f64::MIN_POSITIVE);
        Some(self.along(id, tr) / len)
    }

    /// Whether node `id` itself (not what holds it) is out of use: on its
    /// way into another's place, or faded out.
    pub(super) fn away(&self, id: NodeId) -> bool {
        self.each_transition().any(|(of, tr)| {
            let at = self.along(of, tr);
            (of == id && at > 0.0 && tr.into.is_some())
                || tr.fade.iter().any(|f| {
                    f.node == id.0
                        && f.from + (f.to - f.from) * progress(at, f.delay_ms, f.ms) <= 0.0
                })
        })
    }

    /// Whether node `id` or anything holding it is [`Self::away`].
    pub(super) fn away_within(&self, id: NodeId) -> bool {
        if self.transitions.is_empty() {
            return false;
        }
        let mut cur = Some(id);
        while let Some(c) = cur {
            if self.away(c) {
                return true;
            }
            cur = self.surface.scene.node(c).and_then(|n| n.parent);
        }
        false
    }

    /// Draw them where they are.
    pub(super) fn draw_transitions(&self, scene: &mut Drawn) {
        for (id, tr) in self.each_transition() {
            let at = self.along(id, tr);
            let k = tr.easing.at(progress(at, tr.delay_ms, tr.ms));
            if k != 0.0
                && let Some(t) = tr.into.and_then(|to| self.toward(id, NodeId(to), k, tr))
            {
                scene.transact([set(id, Prop::Transform(t))]);
            }
            for f in &tr.fade {
                let o = f.from + (f.to - f.from) * progress(at, f.delay_ms, f.ms);
                let node = NodeId(f.node);
                let Some(n) = scene.node(node).filter(|_| o < 1.0) else {
                    continue;
                };
                let op = if o <= 0.0 {
                    Prop::Visible(false)
                } else {
                    Prop::Opacity(n.opacity * o)
                };
                scene.transact([set(node, op)]);
            }
        }
    }

    /// Node `id`'s transform `k` of the way from its box to `to`'s.
    fn toward(&self, id: NodeId, to: NodeId, k: f64, tr: &Transition) -> Option<Transform> {
        let node = self.surface.scene.node(id)?;
        let (a, b) = (self.box_of(id)?, self.anchor_box(to)?);
        let (w, h) = (a.width.max(1e-6), a.height.max(1e-6));
        let (sx, sy) = (b.width / w, b.height / h);
        let (sx, sy) = if tr.stretch {
            (sx, sy)
        } else {
            let s = sx.min(sy);
            (s, s)
        };
        // Kept in proportion it sits in the middle of the other's place.
        let (x, y) = (
            b.x + (b.width - w * sx) / 2.0,
            b.y + (b.height - h * sy) / 2.0,
        );
        let mix = |from: f64, to: f64| from + (to - from) * k;
        let (sx, sy) = (mix(1.0, sx), mix(1.0, sy));
        let t = node.transform;
        Some(Transform {
            a: t.a * sx,
            b: t.b * sx,
            c: t.c * sy,
            d: t.d * sy,
            tx: t.tx + mix(0.0, x - a.x),
            ty: t.ty + mix(0.0, y - a.y),
        })
    }
}
