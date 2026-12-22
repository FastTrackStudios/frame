//! Popovers over time ([`Presence`]): they fade in and out, wait before
//! they come and before they go, and hold still while one of their own
//! controls is used, then ease back to their anchor.
//!
//! What happened is recorded when it happens (input, new values, a poll);
//! what is drawn is worked out from the records and the time asked for, so
//! a frame at any time is right whatever the host's pace.

use crate::document::proto::NodeId;
use crate::surface::proto::{ControlKind, Placement, Presence};

use super::Runtime;

/// One popover's record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shown {
    up: bool,
    /// When it last went up or down.
    since: f64,
    /// How visible it was then.
    from: f64,
    /// Where it was last drawn while up.
    at: (f64, f64),
    /// The item it last showed.
    item: Option<(NodeId, u32)>,
    hold: Option<Hold>,
}

/// A popover kept where it is while it is being used.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Hold {
    at: (f64, f64),
    /// When it lets go; `None` while one of its controls is dragged.
    until: Option<f64>,
}

impl Shown {
    fn opacity(&self, p: &Presence, now: f64) -> f64 {
        let ramp = |elapsed: f64, wait: f64, full: f64, part: f64| {
            let (t, len) = (elapsed - wait, full * part);
            if t < 0.0 {
                0.0
            } else if len <= 0.0 {
                1.0
            } else {
                p.easing.at(t / len)
            }
        };
        let elapsed = now - self.since;
        if self.up {
            // Caught on its way out, it comes back at once.
            let wait = if self.from > 0.0 {
                0.0
            } else {
                p.enter_delay_ms
            };
            let rest = 1.0 - self.from;
            self.from + rest * ramp(elapsed, wait, p.fade_in_ms, rest)
        } else {
            self.from * (1.0 - ramp(elapsed, p.leave_delay_ms, p.fade_out_ms, self.from))
        }
    }

    /// When nothing about its visibility changes any more.
    fn settled_at(&self, p: &Presence) -> f64 {
        self.since
            + if self.up {
                p.enter_delay_ms + p.fade_in_ms
            } else {
                p.leave_delay_ms + p.fade_out_ms
            }
    }
}

impl Hold {
    fn place(&self, p: &Presence, target: (f64, f64), docked: bool, now: f64) -> (f64, f64) {
        let k = match self.until {
            None => 0.0,
            Some(until) if now < until => 0.0,
            Some(_) if p.ease_ms <= 0.0 => 1.0,
            Some(until) => p.easing.at((now - until) / p.ease_ms),
        };
        let x = self.at.0 + (target.0 - self.at.0) * k;
        // A docked popover's y is its dock's.
        let y = if docked {
            target.1
        } else {
            self.at.1 + (target.1 - self.at.1) * k
        };
        (x, y)
    }
}

impl Runtime {
    /// The latest time the runtime was told (ms); it never runs backwards.
    pub(crate) fn now(&self) -> f64 {
        f64::from_bits(self.now.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub(crate) fn set_now(&self, t: f64) {
        if t > self.now() {
            self.now
                .store(t.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn presence_of(&self, id: NodeId) -> Option<Presence> {
        let c = self.surface.controls.get(&id)?;
        matches!(c.kind, ControlKind::Popover { .. })
            .then_some(c.presence)
            .flatten()
    }

    /// Where popover `id` (with a [`Presence`]) is drawn now, `None` when
    /// it can't be seen. `target` is where its anchor puts it, while it has
    /// a reason to be up.
    pub(super) fn presence_origin(
        &self,
        id: NodeId,
        p: &Presence,
        target: Option<(f64, f64)>,
        placement: Placement,
    ) -> Option<(f64, f64)> {
        let now = self.now();
        let Some(s) = self.ui.shown.get(&id) else {
            // Up from the start: nothing to fade.
            return target;
        };
        if s.opacity(p, now) <= 0.0 {
            return None;
        }
        match (target, s.up) {
            (Some(target), true) => {
                let docked = matches!(placement, Placement::DockBottom | Placement::DockTop);
                Some(match s.hold {
                    Some(h) if s.item == self.ui.active => h.place(p, target, docked, now),
                    _ => target,
                })
            }
            _ => Some(s.at),
        }
    }

    /// How visible popover `id` is now, 0..1 (1 without a [`Presence`]).
    #[must_use]
    pub fn popover_opacity(&self, id: NodeId) -> f64 {
        match (self.presence_of(id), self.ui.shown.get(&id)) {
            (Some(p), Some(s)) => s.opacity(&p, self.now()),
            _ => 1.0,
        }
    }

    /// Whether popover `id` is on its way out (its reason to be up is gone,
    /// and it can still be seen).
    pub(super) fn popover_leaving(&self, id: NodeId) -> bool {
        self.presence_of(id).is_some()
            && self.ui.shown.get(&id).is_some_and(|s| !s.up)
            && self.popover_opacity(id) > 0.0
    }

    /// Note what popovers do now: those that came or went, where they are,
    /// and which are being used.
    pub(super) fn step_presence(&mut self) {
        if self.presences.is_empty() {
            return;
        }
        let now = self.now();
        let using = self
            .captured
            .and_then(|c| self.floating_root(c))
            .or_else(|| self.menu_holder());
        for i in 0..self.presences.len() {
            let id = self.presences[i];
            let Some(p) = self.presence_of(id) else {
                continue;
            };
            let target = self.popover_target(id);
            let Some(mut s) = self.ui.shown.get(&id).copied() else {
                self.ui.shown.insert(
                    id,
                    Shown {
                        up: target.is_some(),
                        since: f64::NEG_INFINITY,
                        from: f64::from(u8::from(target.is_some())),
                        at: target.unwrap_or_default(),
                        item: self.ui.active,
                        hold: None,
                    },
                );
                continue;
            };
            if s.up != target.is_some() {
                s.from = s.opacity(&p, now);
                s.since = now;
                s.up = target.is_some();
                // Caught on its way out, it eases from where it was.
                s.hold = (s.up && s.from > 0.0).then_some(Hold {
                    at: s.at,
                    until: Some(now),
                });
            }
            if target.is_some() {
                if s.item != self.ui.active {
                    s.hold = None;
                    s.item = self.ui.active;
                }
                self.ui.shown.insert(id, s);
                if let Some(at) = self.popover_origin(id) {
                    s.at = at;
                }
                s.hold = match s.hold {
                    // One of its own controls is in the hand.
                    h if using == Some(id) => Some(Hold {
                        at: h.filter(|h| h.until.is_none()).map_or(s.at, |h| h.at),
                        until: None,
                    }),
                    Some(Hold { at, until: None }) => Some(Hold {
                        at,
                        until: Some(now + p.hold_ms),
                    }),
                    Some(Hold { until: Some(u), .. }) if now >= u + p.ease_ms => None,
                    h => h,
                };
            }
            self.ui.shown.insert(id, s);
        }
    }

    /// Control `id` is being turned without a drag (the wheel, a key): the
    /// popover it is on holds still from now.
    pub(super) fn touch_popover(&mut self, id: NodeId, t: f64) {
        if self.presences.is_empty() {
            return;
        }
        let Some(root) = self.floating_root(id) else {
            return;
        };
        let Some(p) = self.presence_of(root) else {
            return;
        };
        self.set_now(t);
        let (Some(at), now) = (self.popover_origin(root), self.now()) else {
            return;
        };
        if let Some(s) = self.ui.shown.get_mut(&root).filter(|s| s.up) {
            s.hold = Some(Hold {
                at,
                until: Some(now + p.hold_ms),
            });
        }
    }

    /// Whether a popover is fading, waiting, holding or easing.
    pub(super) fn presence_moving(&self) -> bool {
        let now = self.now();
        self.presences.iter().any(|id| {
            let (Some(p), Some(s)) = (self.presence_of(*id), self.ui.shown.get(id)) else {
                return false;
            };
            (now < s.settled_at(&p) && (s.up || s.from > 0.0))
                || s.hold
                    .is_some_and(|h| h.until.is_some_and(|u| now < u + p.ease_ms))
        })
    }
}
