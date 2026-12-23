//! A vertical range over time ([`Zoom`]): eased from one span to the next,
//! and grown by a handle dragged past its edge ([`Grow`]) — the pointer
//! keeps the handle, so its value follows the range while it moves.

use crate::document::proto::NodeId;
use crate::surface::proto::{
    Axis, Control, ControlKind, DragMode, EditPhase, Grow, ParamAddr, Zoom,
};
use crate::surface::runtime::gesture::{Bounds, Input, Output};

use super::{EngineCall, Runtime};

/// A span on its way to the one its param picks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Span {
    from: f64,
    to: f64,
    since: f64,
}

impl Span {
    fn at(&self, z: &Zoom, now: f64) -> f64 {
        if self.moving(z, now) {
            self.from + (self.to - self.from) * z.easing.at((now - self.since) / z.ease_ms)
        } else {
            self.to
        }
    }

    fn moving(&self, z: &Zoom, now: f64) -> bool {
        self.from != self.to && now < self.since + z.ease_ms
    }
}

/// A handle's drag on a range that grows: where the pointer holds it,
/// beyond the edges too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reach {
    last_y: f64,
    /// Unit height, not clamped.
    v: f64,
    /// The span when the drag began (a group's starts are in it).
    span: f64,
    /// The span its value was last set in.
    set_in: f64,
    /// How far out it must be before the range grows again.
    next: f64,
    /// It grew; `next` is set once the range is still.
    grew: bool,
}

/// How far unit height `v` is past the edges of a range that grows.
fn beyond(g: &Grow, v: f64) -> f64 {
    (v - 1.0 + g.top).max(g.bottom - v)
}

impl Runtime {
    /// The span a control's zoom shows now.
    pub(super) fn zoom_span(&self, control: &Control) -> Option<f64> {
        let z = control.zoom.as_ref()?;
        match self.spans.get(&z.param) {
            Some(s) if z.ease_ms > 0.0 => Some(s.at(z, self.now())),
            _ => z.span(self.real(&z.param)?),
        }
    }

    /// Note the ranges that changed.
    pub(super) fn step_zooms(&mut self) {
        let now = self.now();
        for i in 0..self.eased.len() {
            let z = &self.eased[i];
            let Some(to) = self.real(&z.param).and_then(|v| z.span(v)) else {
                continue;
            };
            let next = match self.spans.get(&z.param) {
                Some(s) if s.to == to => continue,
                Some(s) => Span {
                    from: s.at(z, now),
                    to,
                    since: now,
                },
                None => Span {
                    from: to,
                    to,
                    since: now,
                },
            };
            let param = z.param.clone();
            self.spans.insert(param, next);
        }
    }

    pub(super) fn zooms_moving(&self) -> bool {
        let now = self.now();
        self.eased
            .iter()
            .any(|z| self.spans.get(&z.param).is_some_and(|s| s.moving(z, now)))
    }

    /// The zoom a control's drag can grow, on a linear axis.
    fn growing<'a>(&self, control: &'a Control) -> Option<(&'a Zoom, &'a Grow)> {
        let z = control.zoom.as_ref()?;
        let ControlKind::Handle {
            y: Some(_), y_map, ..
        } = &control.kind
        else {
            return None;
        };
        matches!(y_map.axis, Axis::Linear { .. }).then_some((z, z.grow.as_ref()?))
    }

    /// The option with the next wider span, if there is one.
    fn wider(&self, z: &Zoom) -> Option<usize> {
        let now = z.span(self.real(&z.param)?)?;
        z.spans
            .iter()
            .enumerate()
            .filter(|(_, s)| **s > now)
            .min_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
    }

    /// Whether the pointer at `y`, off the top or bottom of `area`, still
    /// holds the handle: its range can widen, or just has.
    pub(super) fn within_reach(&self, control: &Control, area: Bounds, y: f64) -> bool {
        let (Some((z, grow)), Some(r)) = (self.growing(control), self.ui.reach) else {
            return false;
        };
        let v = 1.0 - (y - area.y) / area.height.max(1.0);
        let out = beyond(grow, v);
        r.grew || out <= r.next || self.wider(z).is_some()
    }

    /// Follow the pointer with a handle whose range grows. Returns the
    /// height it is held at (unit, not clamped); `None` for any other drag,
    /// and for a mode that leaves the height alone.
    pub(super) fn reach(
        &mut self,
        control: &Control,
        (input, began): (Input, bool),
        v: f64,
        (area, mode): (Bounds, DragMode),
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) -> Option<f64> {
        let (z, grow) = self.growing(control)?;
        let span = self.zoom_span(control)?;
        let lifts = matches!(mode, DragMode::Free | DragMode::YOnly);
        match input {
            // A press that resets, or does nothing, holds nothing.
            Input::Down { .. } if !began => self.ui.reach = None,
            Input::DoubleClick => self.ui.reach = None,
            Input::Down { y, .. } => {
                self.ui.reach = Some(Reach {
                    last_y: y,
                    v,
                    span,
                    set_in: span,
                    next: grow.margin,
                    grew: false,
                });
            }
            Input::Move { y, mods, .. } => {
                let r = self.ui.reach.as_mut()?;
                let k = super::ui::fine_scale(control, mods);
                if lifts {
                    r.v -= (y - r.last_y) / area.height.max(1.0) * k;
                } else {
                    r.v = v;
                }
                r.last_y = y;
            }
            _ => {}
        }
        let mut r = self.ui.reach?;
        let moving = self.zooms_moving();
        let out = beyond(grow, r.v);
        if out <= 0.0 {
            r.next = grow.margin;
            r.grew = false;
        } else if r.grew && !moving {
            r.next = out + grow.margin;
            r.grew = false;
        } else if !r.grew
            && lifts
            && out > r.next
            && matches!(input, Input::Move { .. })
            && let Some(i) = self.wider(z)
        {
            let param: ParamAddr = z.param.clone();
            self.set_real(&param, i as f64, t, calls);
            self.step_zooms();
            r.grew = true;
        }
        r.set_in = self.zoom_span(control).unwrap_or(span);
        self.ui.reach = Some(r);
        lifts.then_some(r.v)
    }

    /// The range moved under a held handle: its value follows.
    pub(super) fn follow_zoom(&self, control: &Control) -> Option<Output> {
        let r = self.ui.reach?;
        self.growing(control)?;
        let span = self.zoom_span(control)?;
        if span == r.set_in {
            return None;
        }
        let (u, _) = self.handle_uv(control)?;
        Some(Output::SetXy {
            x: u.unwrap_or(0.5),
            y: r.v,
            phase: EditPhase::Change,
        })
    }

    /// A unit height another handle of the group had when the drag began,
    /// moved by the travel (in value) of the grabbed one from `from` to `to`.
    pub(super) fn group_height(&self, control: &Control, v: f64, from: f64, to: f64) -> f64 {
        match (self.ui.reach, self.zoom_span(control)) {
            (Some(r), Some(span)) if span > 0.0 => {
                let k = r.span / span;
                0.5 + (v - 0.5) * k + (to - 0.5) - (from - 0.5) * k
            }
            _ => v + to - from,
        }
    }

    /// The ranges that ease, one per param.
    pub(super) fn eased_zooms<'a>(
        controls: impl Iterator<Item = (&'a NodeId, &'a Control)>,
    ) -> Vec<Zoom> {
        let mut out: Vec<Zoom> = Vec::new();
        for z in controls.filter_map(|(_, c)| c.zoom.as_ref()) {
            if z.ease_ms > 0.0 && !out.iter().any(|o| o.param == z.param) {
                out.push(z.clone());
            }
        }
        out
    }
}
