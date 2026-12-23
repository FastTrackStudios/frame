//! The part of a horizontal axis that is shown ([`Window`]): every control
//! over it is drawn and dragged in that part, and a canvas's wheel and drag
//! change which part it is.

use crate::document::proto::NodeId;
use crate::surface::proto::{Axis, Control, ControlKind, EditPhase, Window};
use crate::surface::runtime::gesture::{Bounds, Input, Modifiers};

use super::ui::chord;
use super::{EngineCall, Runtime};

/// How much narrower a notch of the wheel makes the window.
const NOTCH: f64 = 0.8;
/// How far (px) up a drag makes it e times narrower.
const DRAG_PX: f64 = 120.0;

/// A drag of the window on a canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WindowDrag {
    pub canvas: NodeId,
    from: (f64, f64),
    /// The window when it began, as shares of the axis.
    at: (f64, f64),
    /// The window before the drag: where it goes back to.
    before: (f64, f64),
    /// The share of the axis that was under the pointer.
    hold: f64,
}

/// The values of an axis's ends, if a window can be put on it.
fn ends(axis: &Axis) -> Option<(f64, f64)> {
    match *axis {
        Axis::Linear { min, max } if max > min => Some((min, max)),
        Axis::Log { f_min, f_max } if f_min > 0.0 && f_max > f_min => Some((f_min, f_max)),
        _ => None,
    }
}

/// The unit points of a line cut to 0..1 across, on the edges themselves.
pub(super) fn cut(points: &mut Vec<(f64, f64)>) {
    if points.iter().all(|p| (0.0..=1.0).contains(&p.0)) {
        return;
    }
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for (i, b) in points.iter().enumerate() {
        if let Some(a) = i.checked_sub(1).map(|i| points[i]) {
            let on = |x: f64| (x, a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0));
            let crosses = |x: f64| (a.0 < x) != (b.0 < x) && a.0 != x && b.0 != x;
            let edges = if a.0 < b.0 { [0.0, 1.0] } else { [1.0, 0.0] };
            out.extend(edges.into_iter().filter(|x| crosses(*x)).map(on));
        }
        if (0.0..=1.0).contains(&b.0) {
            out.push(*b);
        }
    }
    *points = out;
}

impl Runtime {
    /// A control's horizontal axis, as far as its window shows it.
    pub(super) fn seen_axis(&self, control: &Control, axis: &Axis) -> Axis {
        let window = control.window.as_ref();
        let Some((lo, hi)) = window.and_then(|w| self.window_ends(w, axis)) else {
            return axis.clone();
        };
        match axis {
            Axis::Linear { .. } => Axis::Linear { min: lo, max: hi },
            Axis::Log { .. } => Axis::Log {
                f_min: lo,
                f_max: hi,
            },
            Axis::Time { .. } => axis.clone(),
        }
    }

    /// The values at the edges of a window on `axis`: inside it, and never
    /// the wrong way round.
    fn window_ends(&self, w: &Window, axis: &Axis) -> Option<(f64, f64)> {
        let (first, last) = ends(axis)?;
        let lo = self.real(&w.low)?.clamp(first, last);
        let hi = self.real(&w.high)?.clamp(first, last);
        (hi > lo).then_some((lo, hi))
    }

    /// The ends of a handle's whole axis, as unit places on the part shown.
    pub(super) fn beyond_window(&self, control: &Control) -> (f64, f64) {
        let ControlKind::Handle { x_map, .. } = &control.kind else {
            return (0.0, 1.0);
        };
        let window = control.window.as_ref();
        if window
            .and_then(|w| self.window_ends(w, &x_map.axis))
            .is_none()
        {
            return (0.0, 1.0);
        }
        let seen = self.seen_axis(control, &x_map.axis);
        ends(&x_map.axis).map_or((0.0, 1.0), |(first, last)| {
            (seen.to_unit(first).min(0.0), seen.to_unit(last).max(1.0))
        })
    }

    /// The part of a handle's axis that is shown, and the whole of it, where
    /// they are not the same.
    fn parts(&self, control: &Control) -> Option<(Axis, Axis)> {
        let ControlKind::Handle { x_map, .. } = &control.kind else {
            return None;
        };
        self.window_ends(control.window.as_ref()?, &x_map.axis)?;
        Some((self.seen_axis(control, &x_map.axis), x_map.axis.clone()))
    }

    /// A handle's unit place on the part shown as a share of its whole axis.
    pub(super) fn on_the_whole(&self, control: &Control, u: f64) -> f64 {
        self.parts(control)
            .map_or(u, |(seen, whole)| whole.to_unit(seen.from_unit(u)))
    }

    /// The other way: a share of the whole axis on the part shown.
    pub(super) fn on_the_part(&self, control: &Control, share: f64) -> f64 {
        self.parts(control)
            .map_or(share, |(seen, whole)| seen.to_unit(whole.from_unit(share)))
    }

    /// Whether a handle stands outside the part of its axis that is shown.
    /// One in the hand stays at the edge.
    pub(super) fn out_of_window(&self, id: NodeId, control: &Control) -> bool {
        let ControlKind::Handle { x, x_map, .. } = &control.kind else {
            return false;
        };
        if control.window.is_none() || self.captured == Some(id) {
            return false;
        }
        let axis = self.seen_axis(control, &x_map.axis);
        self.handle_place(x.as_ref(), x_map, &axis)
            .is_some_and(|u| !(-1e-9..=1.0 + 1e-9).contains(&u))
    }

    /// A handle that only marks a place (a line of a grid) is not in the way
    /// of what is under it.
    pub(super) fn only_marks(control: &Control) -> bool {
        control.window.is_some()
            && control.interact.is_none()
            && matches!(
                &control.kind,
                ControlKind::Handle {
                    x: None,
                    y: None,
                    wheel: None,
                    ..
                }
            )
    }

    /// The window of a canvas, its whole axis, and the shares of it shown.
    fn window_of(&self, canvas: NodeId) -> Option<(&Window, &Axis, (f64, f64))> {
        let control = self.surface.controls.get(&canvas)?;
        let w = control.window.as_ref()?;
        let ControlKind::Canvas { x, .. } = &control.kind else {
            return None;
        };
        ends(x)?;
        let at = self
            .window_ends(w, x)
            .map_or((0.0, 1.0), |(lo, hi)| (x.to_unit(lo), x.to_unit(hi)));
        Some((w, x, at))
    }

    /// Show the shares `from`..`to` of a canvas's axis, moved inside it.
    fn set_window(
        &mut self,
        canvas: NodeId,
        (from, to): (f64, f64),
        phase: EditPhase,
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) {
        let Some((w, x, _)) = self.window_of(canvas) else {
            return;
        };
        let width = (to - from).clamp(w.least.min(1.0), 1.0);
        let from = from.clamp(0.0, 1.0 - width);
        let set = [
            (w.low.clone(), x.from_unit(from)),
            (w.high.clone(), x.from_unit(from + width)),
        ];
        for (addr, value) in set {
            self.send_real(&addr, value, phase, t, calls);
        }
    }

    /// The wheel over a canvas: narrower or wider about the pointer, or along
    /// the axis. `None` when it does neither.
    pub(super) fn wheel_window(
        &mut self,
        canvas: NodeId,
        notches: f64,
        mods: Modifiers,
        t: f64,
    ) -> Option<Vec<EngineCall>> {
        let (w, _, (a, b)) = self.window_of(canvas)?;
        let held = chord(mods);
        let to = if w.wheel == Some(held) {
            let u = self.ui.pointer.map_or(0.5, |p| self.across(canvas, p));
            let width = ((b - a) * NOTCH.powf(notches)).clamp(w.least.min(1.0), 1.0);
            let from = a + (b - a - width) * u;
            (from, from + width)
        } else if w.pan == Some(held) {
            let by = -notches * (b - a) * 0.1;
            (a + by, b + by)
        } else {
            return None;
        };
        let mut calls = Vec::new();
        self.set_window(canvas, to, EditPhase::End, t, &mut calls);
        // A drag of the same window goes on from here.
        let dragged = self
            .ui
            .window
            .filter(|d| self.same_window(d.canvas, canvas));
        if let Some(d) = dragged
            && let Some((_, _, at)) = self.window_of(d.canvas)
        {
            let from = self.ui.pointer.unwrap_or(d.from);
            let u = self.across(d.canvas, from);
            self.ui.window = Some(WindowDrag {
                from,
                at,
                hold: at.0 + (at.1 - at.0) * u,
                ..d
            });
        }
        Some(calls)
    }

    /// Whether two canvases show the same window.
    fn same_window(&self, a: NodeId, b: NodeId) -> bool {
        let of = |id| self.window_of(id).map(|(w, _, _)| (&w.low, &w.high));
        a == b || of(a).is_some_and(|w| of(b) == Some(w))
    }

    /// The unit place across `canvas` of a point on the page.
    fn across(&self, canvas: NodeId, (x, y): (f64, f64)) -> f64 {
        let b: Bounds = self.box_of(canvas).unwrap_or_default();
        let (lx, _) = self.local(canvas, x, y);
        ((lx - b.x) / b.width.max(1.0)).clamp(0.0, 1.0)
    }

    /// A press that takes hold of the axis. Returns whether it did.
    pub(super) fn grab_window(
        &mut self,
        canvas: NodeId,
        (x, y): (f64, f64),
        mods: Modifiers,
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) -> bool {
        let Some((w, _, at)) = self.window_of(canvas) else {
            return false;
        };
        if w.drag != Some(chord(mods)) {
            return false;
        }
        let u = self.across(canvas, (x, y));
        self.ui.window = Some(WindowDrag {
            canvas,
            from: (x, y),
            at,
            before: at,
            hold: at.0 + (at.1 - at.0) * u,
        });
        self.set_window(canvas, at, EditPhase::Begin, t, calls);
        true
    }

    /// Along with the pointer: what was pressed stays under it, and up is
    /// closer. `None` when no axis is held.
    pub(super) fn drag_window(&mut self, x: f64, y: f64, t: f64) -> Option<Vec<EngineCall>> {
        let d = self.ui.window?;
        let least = self.window_of(d.canvas)?.0.least.min(1.0);
        let b = self.box_of(d.canvas)?;
        let (lx, ly) = self.local(d.canvas, x, y);
        let (_, fy) = self.local(d.canvas, d.from.0, d.from.1);
        let width = ((d.at.1 - d.at.0) * ((ly - fy) / DRAG_PX).exp()).clamp(least, 1.0);
        let u = (lx - b.x) / b.width.max(1.0);
        let from = d.hold - width * u;
        let mut calls = Vec::new();
        self.set_window(
            d.canvas,
            (from, from + width),
            EditPhase::Change,
            t,
            &mut calls,
        );
        Some(calls)
    }

    /// Let go of the axis where it is; a cancelled drag puts it back.
    pub(super) fn drop_window(&mut self, input: Input, t: f64) -> Option<Vec<EngineCall>> {
        let d = self.ui.window.take()?;
        let mut calls = Vec::new();
        let now = self.window_of(d.canvas).map(|(_, _, at)| at);
        let to = match input {
            Input::Cancel { .. } => d.before,
            _ => now.unwrap_or(d.at),
        };
        self.set_window(d.canvas, to, EditPhase::End, t, &mut calls);
        Some(calls)
    }

    /// A double-click on an axis that is dragged shows all of it again.
    pub(super) fn whole_window(&mut self, canvas: NodeId, t: f64) -> Option<Vec<EngineCall>> {
        self.ui.window.filter(|d| d.canvas == canvas)?;
        let mut calls = Vec::new();
        self.set_window(canvas, (0.0, 1.0), EditPhase::Change, t, &mut calls);
        calls.extend(self.drop_window(Input::DoubleClick, t)?);
        Some(calls)
    }
}
