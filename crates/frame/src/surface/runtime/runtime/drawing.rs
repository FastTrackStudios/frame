//! Freehand drawing on a canvas ([`DrawRule`]): the pointer's path is kept
//! and drawn while it is made, other parts dim, and the finished path goes
//! out as one edit — to the engine as it is, or through a fitter into items.

use std::collections::HashMap;

use crate::document::proto::{NodeId, Prop};
use crate::surface::proto::{
    Assign, Axis, Binding, Control, ControlKind, DrawMode, DrawRule, EditPhase, FitRule,
    InputSource, ParamAddr, ParamKind, PathPoint, PlotStyle, substitute,
};
use crate::surface::runtime::fit::{FitInputs, FitItem};
use crate::surface::runtime::gesture::{Input, Modifiers};
use crate::surface::runtime::plot::Trace;

use super::ramp::Ramp;
use super::repeat::Template;
use super::shown::Drawn;
use super::ui::chord;
use super::{EngineCall, Runtime};

/// A path being drawn, in the canvas's unit space (`v` up).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drawing {
    pub canvas: NodeId,
    points: Vec<(f64, f64)>,
    /// A function's direction (left to right, right to left); 0 until known.
    way: f64,
}

/// Points closer than this (px) to the last one move it instead.
const STEP_PX: f64 = 1.0;

impl Drawing {
    fn new(canvas: NodeId, at: (f64, f64)) -> Self {
        Self {
            canvas,
            points: vec![at],
            way: 0.0,
        }
    }

    /// The pointer went on to `p`; `step` is a pixel in unit space.
    fn extend(&mut self, p: (f64, f64), mode: DrawMode, step: (f64, f64), max: usize) {
        match mode {
            DrawMode::Function => {
                let first = self.points[0].0;
                let last = self.points[self.points.len() - 1].0;
                if self.way == 0.0 || (p.0 - first) * self.way < 0.0 {
                    // Back past where it began: it goes the other way now.
                    self.points.truncate(1);
                    self.way = if (p.0 - first).abs() < step.0 {
                        0.0
                    } else {
                        (p.0 - first).signum()
                    };
                } else if (p.0 - last) * self.way < 0.0 {
                    // Drawing back takes back what is past the pointer.
                    let way = self.way;
                    let keep = self.points.partition_point(|q| (q.0 - p.0) * way < 0.0);
                    self.points.truncate(keep.max(1));
                }
                let n = self.points.len();
                if (self.points[n - 1].0 - p.0).abs() < step.0 * STEP_PX {
                    self.points[n - 1] = (self.points[n - 1].0, p.1);
                } else {
                    self.points.push(p);
                }
            }
            DrawMode::Free => {
                let (x, y) = self.points[self.points.len() - 1];
                if ((p.0 - x) / step.0).hypot((p.1 - y) / step.1) >= STEP_PX {
                    self.points.push(p);
                }
            }
        }
        // Full: every other point goes, the ends stay.
        if self.points.len() > max {
            let last = self.points.len() - 1;
            let mut i = 0;
            self.points.retain(|_| {
                i += 1;
                (i - 1) % 2 == 0 || i - 1 == last
            });
        }
    }

    /// Its points, a function's left to right.
    fn path(&self) -> Vec<(f64, f64)> {
        let mut out = self.points.clone();
        if self.way < 0.0 {
            out.reverse();
        }
        out
    }
}

impl Runtime {
    fn draw_rule(&self, canvas: NodeId) -> Option<(&Control, &DrawRule)> {
        let c = self.surface.controls.get(&canvas)?;
        matches!(c.kind, ControlKind::Canvas { .. }).then_some(())?;
        Some((c, c.draw.as_ref()?))
    }

    fn draw_armed(&self, rule: &DrawRule) -> bool {
        rule.when.as_ref().is_some_and(|w| self.holds(w))
    }

    /// The canvas a press at (`x`, `y`) draws on: one whose rule is armed,
    /// under whatever part of it was hit, or one pressed with its chord.
    pub(super) fn draws_at(
        &self,
        hit: Option<NodeId>,
        (x, y): (f64, f64),
        mods: Modifiers,
    ) -> Option<NodeId> {
        if self.drawers.is_empty() || hit.is_some_and(|h| self.floating_root(h).is_some()) {
            return None;
        }
        self.drawers.iter().copied().find(|id| {
            let Some((_, rule)) = self.draw_rule(*id) else {
                return false;
            };
            if hit == Some(*id) && rule.chord.is_some_and(|c| c == chord(mods)) {
                return true;
            }
            self.draw_armed(rule) && self.is_shown(*id) && {
                let (lx, ly) = self.local(*id, x, y);
                self.box_of(*id)
                    .is_some_and(|b| super::ui::inside(&b, lx, ly))
            }
        })
    }

    /// (`x`, `y`) on `canvas`, unit space (`v` up, clamped), and a pixel
    /// there.
    fn canvas_point(&self, canvas: NodeId, x: f64, y: f64) -> Option<((f64, f64), (f64, f64))> {
        let b = self.box_of(canvas)?;
        let (lx, ly) = self.local(canvas, x, y);
        let (w, h) = (b.width.max(1.0), b.height.max(1.0));
        Some((
            (
                ((lx - b.x) / w).clamp(0.0, 1.0),
                (1.0 - (ly - b.y) / h).clamp(0.0, 1.0),
            ),
            (1.0 / w, 1.0 / h),
        ))
    }

    pub(super) fn begin_drawing(&mut self, canvas: NodeId, x: f64, y: f64) {
        if let Some((at, _)) = self.canvas_point(canvas, x, y) {
            self.ui.drawing = Some(Drawing::new(canvas, at));
        }
    }

    /// Carry the path on to the pointer. False when nothing is drawn.
    pub(super) fn go_on_drawing(&mut self, x: f64, y: f64) -> bool {
        let Some(canvas) = self.ui.drawing.as_ref().map(|d| d.canvas) else {
            return false;
        };
        let rule = self.draw_rule(canvas).map(|(_, r)| (r.mode, r.max_points));
        if let (Some((mode, max)), Some((at, step))) = (rule, self.canvas_point(canvas, x, y))
            && let Some(d) = &mut self.ui.drawing
        {
            let max = if max == 0 { 1024 } else { max.max(8) };
            d.extend(at, mode, step, max as usize);
        }
        true
    }

    /// The pointer let go: the path goes out. `Cancel` drops it.
    pub(super) fn end_drawing(&mut self, input: Input, t: f64) -> Vec<EngineCall> {
        let Some(d) = self.ui.drawing.take() else {
            return Vec::new();
        };
        if !matches!(input, Input::Up { .. }) || d.points.len() < 2 {
            return Vec::new();
        }
        let Some((control, rule)) = self.draw_rule(d.canvas) else {
            return Vec::new();
        };
        let ControlKind::Canvas { x, y, .. } = &control.kind else {
            return Vec::new();
        };
        let (x, y, rule) = (
            self.seen_axis(control, x),
            self.zoomed_axis(control, y),
            rule.clone(),
        );
        let path: Vec<PathPoint> = d
            .path()
            .into_iter()
            .map(|(u, v)| PathPoint {
                x: x.from_unit(u),
                y: y.from_unit(v),
            })
            .collect();
        let mut calls = Vec::new();
        if let Some(fit) = &rule.fit {
            self.fit_path(fit, &path, (&x, &y), t, &mut calls);
        }
        if let Some(action) = rule.action {
            calls.push(EngineCall::Draw { action, path });
        }
        calls.extend(self.run(&rule.then, None, Some(d.canvas), t));
        calls
    }

    /// Drop the path being drawn (Escape).
    pub(super) fn drop_drawing(&mut self) -> bool {
        self.ui.drawing.take().is_some()
    }

    /// Turn a path into items of a repeat, through the rule's fitter.
    fn fit_path(
        &mut self,
        rule: &FitRule,
        path: &[PathPoint],
        (x, y): (&Axis, &Axis),
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) {
        let template = NodeId(rule.repeat);
        let Some(tpl) = self.expansion.templates.get(&template).cloned() else {
            return;
        };
        let used: Vec<(NodeId, u32)> = (tpl.first..tpl.first.saturating_add(tpl.count))
            .filter(|n| self.item_used(template, *n))
            .map(|n| (template, n))
            .collect();
        let taken = if rule.replace { 0 } else { used.len() as u32 };
        let free = tpl.count - taken.min(tpl.count);
        let max = if rule.max == 0 {
            free
        } else {
            free.min(rule.max)
        };
        let values: HashMap<String, f64> = rule
            .inputs
            .iter()
            .filter_map(|i| {
                let v = match &i.source {
                    InputSource::Param { addr } => self.real(addr),
                    InputSource::Stream { id, channel } => self.stream_value(id, *channel),
                    InputSource::Const { value } => Some(*value),
                    InputSource::Feed { .. } => None,
                }?;
                Some((i.name.clone(), v))
            })
            .collect();
        let Some(items) = self.fits.fit(
            &rule.provider,
            &FitInputs {
                path,
                x,
                y,
                max: max as usize,
                values: &values,
            },
        ) else {
            return;
        };
        if items.is_empty() {
            return;
        }
        if rule.replace {
            calls.extend(self.remove_items(&used, t));
        }
        for item in items.iter().take(max as usize) {
            let Some(n) = self.take_item(template, t, calls) else {
                break;
            };
            self.fill_item(rule, item, n, t, calls);
            self.switch_on(&tpl, n, t, calls);
        }
        self.update_active();
    }

    fn fill_item(
        &mut self,
        rule: &FitRule,
        item: &FitItem,
        n: u32,
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) {
        for Assign { addr, value } in &rule.set {
            self.set_real(&ParamAddr::new(substitute(&addr.0, n)), *value, t, calls);
        }
        for f in &rule.fields {
            if let Some((_, v)) = item.iter().find(|(k, _)| *k == f.name) {
                self.set_real(&ParamAddr::new(substitute(&f.addr.0, n)), *v, t, calls);
            }
        }
    }

    /// An item that has its values is in use from here on.
    pub(super) fn switch_on(
        &mut self,
        tpl: &Template,
        n: u32,
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) {
        if let Some(used) = tpl.used_addr(n) {
            self.set_real(&used, 1.0, t, calls);
        }
    }

    /// The next free item of a repeat, every param of it back at its
    /// default and then at what makes it used (its `used` still off).
    pub(super) fn take_item(
        &mut self,
        template: NodeId,
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) -> Option<u32> {
        let tpl = self.expansion.templates.get(&template)?.clone();
        let n = (tpl.first..tpl.first.saturating_add(tpl.count))
            .find(|n| !self.item_used(template, *n))?;
        if let Some(prefix) = tpl.family_prefix(n) {
            let family: Vec<(ParamAddr, f64, bool)> = self
                .catalog
                .whole()
                .params
                .iter()
                .filter(|p| p.addr.0.starts_with(&prefix))
                .map(|p| (p.addr.clone(), p.default, p.kind == ParamKind::Text))
                .collect();
            for (addr, default, text) in family {
                if text {
                    self.set_text(&addr, String::new(), calls);
                } else {
                    let b = Binding::param(addr.0.clone());
                    self.send(&b, default, EditPhase::End, t, calls);
                }
            }
        }
        if let Some(uses) = &tpl.uses {
            for a in &uses.make {
                let addr = ParamAddr::new(substitute(&a.addr.0, n));
                self.set_real(&addr, a.value, t, calls);
            }
        }
        Some(n)
    }

    /// The path a canvas shows in its `Trace` slots while it is drawn.
    pub(super) fn drawn_trace(&self, canvas: NodeId) -> Option<Trace> {
        let d = self.ui.drawing.as_ref().filter(|d| d.canvas == canvas)?;
        Some(Trace {
            points: std::sync::Arc::new(d.path()),
            style: PlotStyle::Line,
            other: None,
            baseline: 0.5,
            marker: None,
            drawn: Default::default(),
        })
    }

    /// Whether a path is being drawn.
    #[must_use]
    pub fn is_drawing(&self) -> bool {
        self.ui.drawing.is_some()
    }

    fn draw_dims(&self, canvas: NodeId, rule: &DrawRule) -> bool {
        self.ui.drawing.as_ref().is_some_and(|d| d.canvas == canvas)
            || (rule.dim_armed && self.draw_armed(rule))
    }

    pub(super) fn step_drawing(&mut self) {
        let now = self.now();
        for i in 0..self.drawers.len() {
            let id = self.drawers[i];
            let Some((on, ms)) = self
                .draw_rule(id)
                .map(|(_, r)| (self.draw_dims(id, r), r.fade_ms))
            else {
                continue;
            };
            self.ui
                .dims
                .entry(id)
                .or_insert_with(|| Ramp::new(on))
                .turn(on, now, ms);
        }
    }

    pub(super) fn drawing_moves(&self) -> bool {
        let now = self.now();
        self.ui.dims.iter().any(|(id, r)| {
            self.draw_rule(*id)
                .is_some_and(|(_, rule)| r.moving(now, rule.fade_ms))
        })
    }

    /// Dim what the rules of canvases being drawn on name.
    pub(super) fn dim_drawing(&self, scene: &mut Drawn) {
        let now = self.now();
        for (id, r) in &self.ui.dims {
            let Some((_, rule)) = self.draw_rule(*id) else {
                continue;
            };
            let k = r.at(now, rule.fade_ms);
            if k > 0.0 {
                fade(
                    scene,
                    rule.dim.iter().map(|d| (NodeId(d.node), d.opacity)),
                    k,
                );
            }
        }
    }
}

/// Take nodes `k` (0..1) of the way to a share of their opacity.
pub(super) fn fade(scene: &mut Drawn, nodes: impl Iterator<Item = (NodeId, f64)>, k: f64) {
    for (id, to) in nodes {
        if let Some(n) = scene.node(id) {
            let op = super::draw::set(id, Prop::Opacity(n.opacity * (1.0 + (to - 1.0) * k)));
            scene.transact([op]);
        }
    }
}
