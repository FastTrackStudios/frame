//! Peaks of a spectrum under the pointer ([`PeakRule`]): found in the latest
//! frame, followed from frame to frame, marked after a while, and dragged
//! into an item of the canvas's collection.

use std::collections::HashMap;

use crate::document::proto::{NodeId, NodeKind, Op, Prop, Transform};
use crate::surface::proto::{
    Axis, Control, ControlKind, ParamAddr, PeakRule, SlotRole, StreamKind, substitute,
};
use crate::surface::runtime::gesture::{Input, Modifiers};

use super::ramp::Ramp;
use super::shown::Drawn;
use super::{EngineCall, Runtime};

/// One peak, held in the marker that shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Peak {
    /// Unit x and height on the canvas.
    u: f64,
    v: f64,
    /// When it was last found, and in which frame.
    seen: f64,
    frame: u64,
}

/// The peaks of one canvas.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Peaks {
    /// One per marker.
    pub at: Vec<Option<Peak>>,
    /// The pointer has rested on the canvas since (`None`: it isn't there).
    since: Option<f64>,
    shown: Ramp,
    /// The marker under the pointer.
    pub near: Option<usize>,
    /// The values it was last worked out from.
    frame: u64,
}

impl Peaks {
    fn new(markers: usize) -> Self {
        Self {
            at: vec![None; markers],
            since: None,
            shown: Ramp::new(false),
            near: None,
            frame: 0,
        }
    }
}

/// A grabbed peak, not dragged yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Grab {
    pub canvas: NodeId,
    u: f64,
    v: f64,
}

/// A peak not found this long (ms) is gone: feeds flicker.
const LOST_MS: f64 = 150.0;

/// The tallest points of `points` (unit x, dB) that stand `prominence` over
/// the valleys beside them, at or over `floor`, `spacing` (unit x) apart.
fn find(points: &[(f64, f64)], rule: &PeakRule, room: usize, out: &mut Vec<(f64, f64)>) {
    out.clear();
    let n = points.len();
    let mut i = 1;
    while i + 1 < n {
        // A flat top counts once, at its middle.
        let mut j = i;
        while j + 1 < n && points[j + 1].1 == points[i].1 {
            j += 1;
        }
        let top = points[i].1;
        let peak = top >= rule.floor && points[i - 1].1 < top && j + 1 < n && points[j + 1].1 < top;
        if peak {
            let side = |it: &mut dyn Iterator<Item = usize>| {
                let mut low = top;
                for k in it {
                    if points[k].1 > top {
                        break;
                    }
                    low = low.min(points[k].1);
                }
                top - low
            };
            let stands = side(&mut (0..i).rev()).min(side(&mut (j + 1..n)));
            if stands >= rule.prominence {
                // Between its neighbours: finer than the bins.
                let m = (i + j) / 2;
                let (a, b, c) = (points[m - 1].1, points[m].1, points[m + 1].1);
                let bend = a - 2.0 * b + c;
                let off = if i == j && bend < 0.0 {
                    (0.5 * (a - c) / bend).clamp(-0.5, 0.5)
                } else {
                    0.0
                };
                let width = (points[m + 1].0 - points[m - 1].0) / 2.0;
                out.push((points[m].0 + off * width, top));
            }
        }
        i = j + 1;
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept = 0;
    for k in 0..out.len() {
        let p = out[k];
        if kept < room
            && out[..kept]
                .iter()
                .all(|q| (q.0 - p.0).abs() >= rule.spacing)
        {
            out[kept] = p;
            kept += 1;
        }
    }
    out.truncate(kept);
}

impl Runtime {
    fn peak_rule(&self, canvas: NodeId) -> Option<(&Control, &PeakRule)> {
        let c = self.surface.controls.get(&canvas)?;
        matches!(c.kind, ControlKind::Canvas { .. }).then_some(())?;
        Some((c, c.peaks.as_ref()?))
    }

    /// The dB at the bottom and top of the canvas now.
    fn peak_span(&self, rule: &PeakRule) -> (f64, f64) {
        rule.range
            .as_ref()
            .and_then(|r| {
                let i = self.real(&r.param)?.round().max(0.0) as usize;
                r.spans.get(i.min(r.spans.len().checked_sub(1)?))
            })
            .map_or((rule.min, rule.max), |s| (s[0], s[1]))
    }

    /// The latest frame of the rule's feed on the canvas's x axis.
    fn peak_points(&self, control: &Control, rule: &PeakRule, out: &mut Vec<(f64, f64)>) {
        out.clear();
        let ControlKind::Canvas { x, .. } = &control.kind else {
            return;
        };
        let (Some(values), Some(StreamKind::Spectrum { f_min, f_max, .. })) = (
            self.streams.get(&rule.feed),
            self.catalog.stream(&rule.feed).map(|s| &s.kind),
        ) else {
            return;
        };
        let n = values.len() as f64;
        let x = self.seen_axis(control, x);
        out.extend(values.iter().enumerate().map(|(i, v)| {
            let f = f_min * (f_max / f_min).powf((i as f64 + 0.5) / n);
            (x.to_unit(f), *v)
        }));
        if control.window.is_some() {
            out.retain(|p| (0.0..=1.0).contains(&p.0));
        }
    }

    /// The marker of `canvas` within reach of (`x`, `y`).
    fn peak_at(&self, canvas: NodeId, at: &[Option<Peak>], x: f64, y: f64) -> Option<usize> {
        let (_, rule) = self.peak_rule(canvas)?;
        let b = self.box_of(canvas)?;
        let (lx, ly) = self.local(canvas, x, y);
        at.iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let p = (*p)?;
                let (px, py) = (b.x + p.u * b.width, b.y + (1.0 - p.v) * b.height);
                let d = (px - lx).hypot(py - ly);
                (d <= rule.reach_px).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Follow the pointer and the feed: which peaks there are, whether they
    /// show, which one is under the pointer.
    pub(super) fn step_peaks(&mut self) {
        if self.peakers.is_empty() {
            return;
        }
        let mut all = std::mem::take(&mut self.ui.peaks);
        let (mut points, mut found) = std::mem::take(&mut self.peak_scratch);
        for id in &self.peakers {
            self.step_canvas_peaks(*id, &mut all, &mut points, &mut found);
        }
        self.ui.peaks = all;
        self.peak_scratch = (points, found);
    }

    fn step_canvas_peaks(
        &self,
        id: NodeId,
        all: &mut HashMap<NodeId, Peaks>,
        points: &mut Vec<(f64, f64)>,
        found: &mut Vec<(f64, f64)>,
    ) {
        let now = self.now();
        let Some((control, rule)) = self.peak_rule(id) else {
            return;
        };
        let markers = control.slots_of(SlotRole::PeakMarker).count();
        let over = self.captured.is_none()
            && self.ui.hover == Some(id)
            && self.ui.menus.is_empty()
            && rule.when.as_ref().is_none_or(|w| self.holds(w));
        let p = all.entry(id).or_insert_with(|| Peaks::new(markers));
        let held = self.ui.grab.is_some_and(|g| g.canvas == id);
        p.since = if over { p.since.or(Some(now)) } else { None };
        let show = held || p.since.is_some_and(|s| now >= s + rule.delay_ms);
        // Only looked for while they can show: idle spectra cost nothing.
        if over && p.frame != self.stream_frames {
            p.frame = self.stream_frames;
            self.peak_points(control, rule, points);
            find(points, rule, markers, found);
            let (min, max) = self.peak_span(rule);
            let axis = Axis::Linear { min, max };
            // A peak stays in its marker as it wanders.
            for (u, db) in found.iter() {
                let far = |q: &Option<Peak>| q.map_or(f64::MAX, |q| (q.u - u).abs());
                let slot = (0..markers)
                    .filter(|k| far(&p.at[*k]) < rule.spacing.max(1e-3))
                    .filter(|k| p.at[*k].is_some_and(|q| q.frame != p.frame))
                    .min_by(|a, b| far(&p.at[*a]).total_cmp(&far(&p.at[*b])))
                    .or_else(|| (0..markers).find(|k| p.at[*k].is_none()));
                if let Some(k) = slot {
                    p.at[k] = Some(Peak {
                        u: *u,
                        v: axis.to_unit(*db).clamp(0.0, 1.0),
                        seen: now,
                        frame: p.frame,
                    });
                }
            }
            for q in &mut p.at {
                if q.is_some_and(|q| now - q.seen > LOST_MS) {
                    *q = None;
                }
            }
        }
        p.shown.turn(show, now, rule.fade_ms);
        if !over && !held && !p.shown.on && !p.shown.moving(now, rule.fade_ms) {
            p.at.fill(None);
            p.frame = 0;
        }
        if !held {
            p.near = self
                .ui
                .pointer
                .filter(|_| show)
                .and_then(|(x, y)| self.peak_at(id, &p.at, x, y));
        }
    }

    pub(super) fn peaks_moving(&self) -> bool {
        let now = self.now();
        self.ui.peaks.iter().any(|(id, p)| {
            self.peak_rule(*id).is_some_and(|(_, r)| {
                p.shown.moving(now, r.fade_ms)
                    || (!p.shown.on && p.since.is_some_and(|s| now < s + r.delay_ms))
            })
        })
    }

    /// A press on a marked peak takes hold of it.
    pub(super) fn grab_peak(&mut self, canvas: NodeId, x: f64, y: f64) -> bool {
        let Some(i) = self
            .ui
            .peaks
            .get(&canvas)
            .filter(|p| p.shown.on)
            .and_then(|p| self.peak_at(canvas, &p.at, x, y))
        else {
            return false;
        };
        let Some(p) = self.ui.peaks.get_mut(&canvas) else {
            return false;
        };
        p.near = Some(i);
        self.ui.grab = p.at[i].map(|q| Grab {
            canvas,
            u: q.u,
            v: q.v,
        });
        self.ui.grab.is_some()
    }

    /// The grabbed peak is dragged: it becomes an item where the peak is,
    /// and the drag goes on with that item in the hand.
    pub(super) fn pull_peak(&mut self, t: f64) -> Vec<EngineCall> {
        let Some(g) = self.ui.grab.take() else {
            return Vec::new();
        };
        let Some(press) = self.ui.press.clone() else {
            return Vec::new();
        };
        let Some((control, rule)) = self.peak_rule(g.canvas) else {
            return Vec::new();
        };
        let ControlKind::Canvas { y, .. } = &control.kind else {
            return Vec::new();
        };
        let v = match rule.y {
            Some(value) => self.zoomed_axis(control, y).to_unit(value),
            None => g.v,
        };
        let set = rule.set.clone();
        let (mut calls, new) = self.add_at(g.canvas, g.u, v.clamp(0.0, 1.0), t);
        let Some(handle) = new else {
            self.captured = None;
            return calls;
        };
        if let Some((_, n)) = self.expansion.item_of(handle) {
            for s in &set {
                let addr = ParamAddr::new(substitute(&s.addr.0, n));
                self.set_real(&addr, s.value, t, &mut calls);
            }
        }
        self.captured = Some(handle);
        if let Some(p) = &mut self.ui.press {
            p.item = self.expansion.item_of(handle);
        }
        let down = Input::Down {
            x: press.x,
            y: press.y,
            t,
            mods: Modifiers::default(),
        };
        calls.extend(self.feed(handle, down, t));
        calls
    }

    /// Place, label and fade the markers, and dim the rest.
    pub(super) fn draw_peaks(&self, scene: &mut Drawn) {
        let now = self.now();
        for id in &self.peakers {
            let Some((control, rule)) = self.peak_rule(*id) else {
                continue;
            };
            let state = self.ui.peaks.get(id);
            let k = state.map_or(0.0, |p| p.shown.at(now, rule.fade_ms));
            let mut ops: Vec<Op> = Vec::new();
            let markers = control.slots_of(SlotRole::PeakMarker);
            let labels: Vec<_> = control.slots_of(SlotRole::PeakLabel).collect();
            for (i, node) in markers.enumerate() {
                let node = NodeId(node);
                let at = state
                    .and_then(|p| p.at.get(i).copied().flatten())
                    .filter(|_| k > 0.0);
                let Some((n, p)) = scene.node(node).zip(at) else {
                    ops.push(super::draw::set(node, Prop::Visible(false)));
                    continue;
                };
                let area = n
                    .parent
                    .and_then(|p| scene.node(p))
                    .map_or(n.size, |p| p.size);
                let near = state.and_then(|p| p.near) == Some(i);
                let rest = if state.is_some_and(|p| p.near.is_some()) && !near {
                    rule.others
                } else {
                    1.0
                };
                ops.push(super::draw::set(
                    node,
                    Prop::Transform(Transform {
                        tx: p.u * area.width - n.size.width / 2.0,
                        ty: (1.0 - p.v) * area.height - n.size.height / 2.0,
                        ..n.transform
                    }),
                ));
                ops.push(super::draw::set(node, Prop::Opacity(n.opacity * k * rest)));
                if let Some(text) = labels.get(i)
                    && let Some(NodeKind::Text(data)) = scene.node(NodeId(*text)).map(|n| &n.kind)
                    && let Some(says) = self.peak_text(control, p.u)
                {
                    let mut data = data.clone();
                    data.runs.truncate(1);
                    if let Some(r) = data.runs.first_mut() {
                        r.text.clone_from(&says);
                    }
                    data.characters = says;
                    ops.push(super::draw::set(
                        NodeId(*text),
                        Prop::Kind(NodeKind::Text(data)),
                    ));
                }
            }
            scene.put(ops);
            if k > 0.0 {
                let dims = rule.dim.iter().map(|d| (NodeId(d.node), d.opacity));
                super::drawing::fade(scene, dims, k);
            }
        }
    }

    /// A peak's place as the item it would become says it (`1.2 kHz`).
    fn peak_text(&self, control: &Control, u: f64) -> Option<String> {
        let ControlKind::Canvas { x, add, .. } = &control.kind else {
            return None;
        };
        let value = self.seen_axis(control, x).from_unit(u);
        let info = add
            .as_ref()
            .and_then(|r| {
                let first = self.expansion.templates.get(&NodeId(r.repeat))?.first;
                Some(ParamAddr::new(substitute(&r.x.as_ref()?.0, first)))
            })
            .and_then(|a| self.catalog.param(&a));
        Some(match info {
            Some(p) => p.display_as(p.range.to_normalized(value), control.format.as_ref()),
            None => format!("{value:.0}"),
        })
    }

    /// The peaks shown on `canvas` now: unit x, unit height.
    #[must_use]
    pub fn peaks(&self, canvas: NodeId) -> Vec<(f64, f64)> {
        self.ui.peaks.get(&canvas).map_or_else(Vec::new, |p| {
            p.at.iter().flatten().map(|p| (p.u, p.v)).collect()
        })
    }
}
