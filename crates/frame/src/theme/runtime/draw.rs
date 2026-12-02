//! Painting an instance, and asking what is under the pointer.

use std::sync::Arc;

use crate::document::proto::NodeId;
use crate::render::anyrender_renderer::{BlendMix, FillPaint};
use crate::render::canvas::{Canvas, paint_filtered};
use crate::render::{PaintPrimitive, Rgba as Prgba};
use crate::theme::expr::{Scope, Value};
use kurbo::{Affine, Point, Rect};

use crate::theme::runtime::compile::{Bound, DASH_GAP, Prop, Role, Theme};
use crate::theme::runtime::plan::{Plan, Seg, Unit, owner};

/// One instance's data: what each schema slot holds for it.
pub trait Fields {
    fn field(&self, slot: u32) -> Value;
}

impl Fields for [Value] {
    fn field(&self, slot: u32) -> Value {
        usize::try_from(slot)
            .ok()
            .and_then(|i| self.get(i))
            .cloned()
            .unwrap_or(Value::Missing)
    }
}

impl Fields for Vec<Value> {
    fn field(&self, slot: u32) -> Value {
        self.as_slice().field(slot)
    }
}

struct InstanceScope<'a> {
    size: (f64, f64),
    parent: (f64, f64),
    fields: &'a dyn Fields,
    font: &'a crate::render::canvas::Font,
}

impl Scope for InstanceScope<'_> {
    fn size(&self) -> (f64, f64) {
        self.size
    }

    fn parent_size(&self) -> (f64, f64) {
        self.parent
    }

    fn field(&self, slot: u32) -> Value {
        self.fields.field(slot)
    }

    fn text_width(&self, text: &str, size: f64, weight: Option<f64>) -> Option<f64> {
        Some(measure_text(self.font, text, size, weight))
    }
}

/// How wide `text` sets in the theme's font at `size` and `weight`.
pub(crate) fn measure_text(
    font: &crate::render::canvas::Font,
    text: &str,
    size: f64,
    weight: Option<f64>,
) -> f64 {
    let spec = crate::render::fonts::FontSpec {
        weight,
        ..Default::default()
    };
    font.width_of(&spec, text, size, 0.0)
}

/// The canvas a record pass paints through: a clip closed and at once
/// opened again the same is left open.
///
/// A page's pictures and units are painted one after another, each inside
/// the structure that encloses it, so a page whose root clips would
/// otherwise open and close that one clip around every piece (seven times
/// for an item with seven bound parts).
struct OneClip<'a, C: Canvas + ?Sized> {
    inner: &'a mut C,
    /// The open layers: the rectangle each clips to, when it is such a clip.
    open: Vec<Option<(Affine, kurbo::RoundedRect)>>,
    /// A clip closed here and still open on the canvas.
    closing: Option<(Affine, kurbo::RoundedRect)>,
}

impl<'a, C: Canvas + ?Sized> OneClip<'a, C> {
    fn over(inner: &'a mut C) -> Self {
        Self {
            inner,
            open: Vec::new(),
            closing: None,
        }
    }

    /// Close on the canvas what was closed here.
    fn settle(&mut self) {
        if self.closing.take().is_some() {
            self.inner.pop();
        }
    }

    /// The canvas itself, for the host to draw a slot on: nothing of the
    /// theme's left open around it.
    fn host(&mut self) -> &mut C {
        self.settle();
        self.inner
    }
}

impl<C: Canvas + ?Sized> Canvas for OneClip<'_, C> {
    fn fill(
        &mut self,
        transform: Affine,
        rule: peniko::Fill,
        brush: &peniko::Brush,
        brush_transform: Option<Affine>,
        shape: &kurbo::BezPath,
    ) {
        self.settle();
        self.inner
            .fill(transform, rule, brush, brush_transform, shape);
    }

    fn stroke(
        &mut self,
        transform: Affine,
        style: &kurbo::Stroke,
        brush: &peniko::Brush,
        shape: &kurbo::BezPath,
    ) {
        self.settle();
        self.inner.stroke(transform, style, brush, shape);
    }

    fn push_clip(&mut self, transform: Affine, shape: &kurbo::BezPath) {
        self.settle();
        self.open.push(None);
        self.inner.push_clip(transform, shape);
    }

    fn push_opacity(&mut self, transform: Affine, alpha: f32, shape: &kurbo::BezPath) {
        self.settle();
        self.open.push(None);
        self.inner.push_opacity(transform, alpha, shape);
    }

    fn pop(&mut self) {
        self.settle();
        match self.open.pop() {
            Some(Some(clip)) => self.closing = Some(clip),
            _ => self.inner.pop(),
        }
    }

    fn fill_rounded(
        &mut self,
        transform: Affine,
        brush: &peniko::Brush,
        brush_transform: Option<Affine>,
        rect: &kurbo::RoundedRect,
    ) {
        self.settle();
        self.inner
            .fill_rounded(transform, brush, brush_transform, rect);
    }

    fn stroke_rounded(
        &mut self,
        transform: Affine,
        style: &kurbo::Stroke,
        brush: &peniko::Brush,
        rect: &kurbo::RoundedRect,
    ) {
        self.settle();
        self.inner.stroke_rounded(transform, style, brush, rect);
    }

    fn push_clip_rounded(&mut self, transform: Affine, rect: &kurbo::RoundedRect) {
        let clip = (transform, *rect);
        if self.closing == Some(clip) {
            // The clip just closed, opened again: it never closed.
            self.closing = None;
        } else {
            self.settle();
            self.inner.push_clip_rounded(transform, rect);
        }
        self.open.push(Some(clip));
    }

    fn handles_text(&self) -> bool {
        self.inner.handles_text()
    }

    fn glyphs(
        &mut self,
        transform: Affine,
        font: &peniko::FontData,
        size: f32,
        glyphs: &[crate::render::canvas::Glyph],
        brush: &peniko::Brush,
    ) {
        self.settle();
        self.inner.glyphs(transform, font, size, glyphs, brush);
    }

    fn text(&mut self, transform: Affine, run: &crate::render::canvas::TextRun) -> bool {
        self.settle();
        self.inner.text(transform, run)
    }

    fn text_with_fallback(
        &mut self,
        transform: Affine,
        run: &crate::render::canvas::TextRun,
        fallback: &crate::render::canvas::Recording,
        fallback_at: Affine,
    ) {
        self.settle();
        self.inner
            .text_with_fallback(transform, run, fallback, fallback_at);
    }
}

/// A host slot (a node named `%name`) for one instance: where the theme
/// put it, and what the theme says about filling it.
///
/// The arguments are the slot node's `arg:*` attributes, evaluated for
/// this instance: `<Frame name="%wave" arg:ink="mix($item.ink, item.color,
/// 0.4)" arg:style="\"bars\"" />` hands the host an `ink` colour and a
/// `style` text. They are data, never painted: the slot node's own `fill`
/// still is, under whatever the host draws.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    /// The name, without the `%`.
    pub name: String,
    /// Its box in instance space.
    pub rect: Rect,
    /// Its arguments, in the order written. One that came out missing
    /// (a field the host has no data for) is left out.
    pub args: Vec<(String, Value)>,
}

impl Slot {
    /// The argument `name`.
    #[must_use]
    pub fn arg(&self, name: &str) -> Option<&Value> {
        self.args.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// The argument `name`, as a colour.
    #[must_use]
    pub fn color(&self, name: &str) -> Option<crate::theme::expr::Rgba> {
        self.arg(name).and_then(Value::color)
    }

    /// The argument `name`, as a number.
    #[must_use]
    pub fn num(&self, name: &str) -> Option<f64> {
        self.arg(name).and_then(Value::num)
    }
}

/// One instance being painted.
#[derive(Clone, Copy)]
struct Instance<'a> {
    role: &'a Role,
    plan: &'a Plan,
    size: (f64, f64),
    fields: &'a dyn Fields,
}

/// How many layouts one role keeps before it forgets them all.
const PLANS_CAP: usize = 4096;

/// Quantize a size to the layout cache's key (a hundredth of a pixel).
fn key(size: (f64, f64), layout: &[(u32, Value)]) -> crate::theme::runtime::plan::PlanKey {
    let q = |v: f64| (v.max(0.0) * 100.0).round() as u64;
    let bits = |v: &Value| match v {
        Value::Num(n) => n.to_bits(),
        Value::Bool(b) => u64::from(*b),
        _ => u64::MAX,
    };
    (
        q(size.0),
        q(size.1),
        layout.iter().map(|(_, v)| bits(v)).collect(),
    )
}

impl Theme {
    fn plan(
        &self,
        role: &str,
        size: (f64, f64),
        fields: &dyn Fields,
    ) -> Option<(&Role, Arc<Plan>)> {
        let r = self.roles.get(role)?;
        let layout: Vec<(u32, Value)> = self
            .schema
            .layout_slots()
            .map(|s| (s, fields.field(s)))
            .collect();
        let hugs = self.hug_widths(r, size, fields);
        let mut key = key(size, &layout);
        key.2.extend(
            hugs.iter()
                .map(|(_, w)| (w.max(0.0) * 100.0).round() as u64),
        );
        let mut plans = r
            .plans
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if plans.len() >= PLANS_CAP && !plans.contains_key(&key) {
            // A role drawn at very many sizes (one per item width, one per
            // name a chip hugs): start again rather than grow forever.
            plans.clear();
        }
        let plan = plans
            .entry(key)
            .or_insert_with(|| Arc::new(Plan::build(r, size, &layout, &hugs, &self.font)))
            .clone();
        drop(plans);
        Some((r, plan))
    }

    /// Each hugging text's width for this instance (its text and size
    /// bindings evaluated, measured, the pixel each side it is set in by).
    fn hug_widths(&self, r: &Role, size: (f64, f64), fields: &dyn Fields) -> Vec<(NodeId, f64)> {
        r.hugs
            .iter()
            .filter_map(|&id| {
                let node = r.scene.node(id)?;
                let crate::document::proto::NodeKind::Text(t) = &node.kind else {
                    return None;
                };
                let scope = InstanceScope {
                    size,
                    parent: size,
                    fields,
                    font: &self.font,
                };
                let mut text: Option<Arc<str>> = None;
                let mut font_size = t.font_size;
                for b in r.binds.iter().filter(|b| b.node == id) {
                    match b.prop {
                        Prop::Text => text = b.expr.eval(&scope).as_text().or(text),
                        Prop::Size => {
                            if let Some(n) = b.expr.eval(&scope).num() {
                                font_size = n.max(0.0);
                            }
                        }
                        _ => {}
                    }
                }
                let text = text.as_deref().unwrap_or(&t.characters);
                Some((id, text_box_width(&self.font, t, text, font_size)))
            })
            .collect()
    }

    /// The size an instance of `role` takes for its data: what it was drawn
    /// at, except along an axis its root hugs (`hug` on an auto-layout
    /// frame), where it is its content's — each `hug` text as wide as its
    /// characters set in the theme's font. A chip, a button or a name tag
    /// drawn at this size is as wide as its label. `None` for an unknown
    /// role.
    #[must_use]
    pub fn measure(&self, role: &str, fields: &dyn Fields) -> Option<(f64, f64)> {
        let r = self.roles.get(role)?;
        let hugs = self.hug_widths(r, r.authored, fields);
        Some(crate::theme::runtime::layout::natural(
            &r.scene, r.root, &hugs,
        ))
    }

    /// How wide `text` sets at `size` px (and `weight`, regular when
    /// `None`) in this theme's font: what `text_width(…)` gives a binding.
    #[must_use]
    pub fn text_width(&self, text: &str, size: f64, weight: Option<f64>) -> f64 {
        measure_text(&self.font, text, size, weight)
    }

    /// The font this theme sets its text in.
    #[must_use]
    pub fn font(&self) -> &crate::render::canvas::Font {
        &self.font
    }

    /// Lay `role` out at `size` now, so the first [`Theme::record`] at that
    /// size does not pay for it.
    pub fn prepare(&self, role: &str, size: (f64, f64), fields: &dyn Fields) {
        let _ = self.plan(role, size, fields);
    }

    /// Forget every cached layout (they are rebuilt on use).
    pub fn clear_layouts(&self) {
        for r in self.roles.values() {
            r.plans
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
        }
    }

    /// Paint everything of one instance of `role` that does not read live
    /// data — the picture a host records once and replays — into `canvas`
    /// at `at` (canvas ← instance space). Returns false for an unknown role.
    pub fn record(
        &self,
        role: &str,
        size: (f64, f64),
        fields: &dyn Fields,
        canvas: &mut dyn Canvas,
        at: Affine,
    ) -> bool {
        let Some((r, plan)) = self.plan(role, size, fields) else {
            return false;
        };
        let mut canvas = OneClip::over(canvas);
        for (k, seg) in plan.record.iter().enumerate() {
            match seg {
                Seg::Picture(rec) => rec.replay(&mut canvas, at),
                Seg::Unit(unit) => self.paint_recorded(
                    &Instance {
                        role: r,
                        plan: &plan,
                        size,
                        fields,
                    },
                    (k, unit),
                    &mut canvas,
                    at,
                ),
                Seg::Slot(_) => {}
            }
        }
        canvas.settle();
        true
    }

    /// [`Theme::record`], handing the canvas to `host` at each shown slot
    /// (a node named `%name`), in paint order: what the theme paints
    /// before the slot is under what the host draws there, what it paints
    /// after is over it — a panel's ground under a curve, its bypass scrim
    /// over the curve, its title over the scrim. `host` gets the slot's
    /// name and its box in instance space.
    pub fn record_with<C: Canvas>(
        &self,
        role: &str,
        size: (f64, f64),
        fields: &dyn Fields,
        canvas: &mut C,
        at: Affine,
        host: &mut dyn FnMut(&mut C, &str, Rect),
    ) -> bool {
        let Some((r, plan)) = self.plan(role, size, fields) else {
            return false;
        };
        let mut canvas = OneClip::over(canvas);
        for (k, seg) in plan.record.iter().enumerate() {
            match seg {
                Seg::Picture(rec) => rec.replay(&mut canvas, at),
                Seg::Unit(unit) => self.paint_recorded(
                    &Instance {
                        role: r,
                        plan: &plan,
                        size,
                        fields,
                    },
                    (k, unit),
                    &mut canvas,
                    at,
                ),
                Seg::Slot(k) => {
                    if let Some(t) = plan.slots.get(*k)
                        && let Some(at) = placed(r, &plan, t, size, fields)
                    {
                        host(canvas.host(), &t.name, at);
                    }
                }
            }
        }
        canvas.settle();
        true
    }

    /// [`Theme::record_with`], handing `host` each shown slot whole: its
    /// name, its box and its arguments ([`Slot`]).
    pub fn record_slots<C: Canvas>(
        &self,
        role: &str,
        size: (f64, f64),
        fields: &dyn Fields,
        canvas: &mut C,
        at: Affine,
        host: &mut dyn FnMut(&mut C, &Slot),
    ) -> bool {
        let Some((r, plan)) = self.plan(role, size, fields) else {
            return false;
        };
        let mut canvas = OneClip::over(canvas);
        for (k, seg) in plan.record.iter().enumerate() {
            match seg {
                Seg::Picture(rec) => rec.replay(&mut canvas, at),
                Seg::Unit(unit) => self.paint_recorded(
                    &Instance {
                        role: r,
                        plan: &plan,
                        size,
                        fields,
                    },
                    (k, unit),
                    &mut canvas,
                    at,
                ),
                Seg::Slot(k) => {
                    if let Some(t) = plan.slots.get(*k)
                        && let Some(slot) = slot_of(r, &plan, t, size, fields)
                    {
                        host(canvas.host(), &slot);
                    }
                }
            }
        }
        canvas.settle();
        true
    }

    /// The host's slots for this instance, as [`Theme::slots`] gives them,
    /// each with its arguments.
    #[must_use]
    pub fn slot_list(&self, role: &str, size: (f64, f64), fields: &dyn Fields) -> Vec<Slot> {
        let Some((r, plan)) = self.plan(role, size, fields) else {
            return Vec::new();
        };
        plan.slots
            .iter()
            .filter_map(|t| slot_of(r, &plan, t, size, fields))
            .collect()
    }

    /// Paint the parts of one instance of `role` that read live data, over
    /// its recording. Cheap when there are none ([`Theme::has_live`]).
    pub fn live(
        &self,
        role: &str,
        size: (f64, f64),
        fields: &dyn Fields,
        canvas: &mut dyn Canvas,
        at: Affine,
    ) -> bool {
        let Some((r, plan)) = self.plan(role, size, fields) else {
            return false;
        };
        let instance = Instance {
            role: r,
            plan: &plan,
            size,
            fields,
        };
        for unit in &plan.live {
            self.paint_unit(&instance, unit, canvas, at);
        }
        true
    }

    /// The hit target (a node named `@name`) under `point`, in instance
    /// space: the topmost one shown there for this instance's data.
    #[must_use]
    pub fn hit(
        &self,
        role: &str,
        size: (f64, f64),
        fields: &dyn Fields,
        point: Point,
    ) -> Option<String> {
        let (r, plan) = self.plan(role, size, fields)?;
        plan.targets
            .iter()
            .find(|t| placed(r, &plan, t, size, fields).is_some_and(|at| at.contains(point)))
            .map(|t| t.name.clone())
    }

    /// Where hit target `name` is for this instance (instance space), or
    /// `None` when it is hidden or there is no such target.
    #[must_use]
    pub fn target_rect(
        &self,
        role: &str,
        size: (f64, f64),
        fields: &dyn Fields,
        name: &str,
    ) -> Option<Rect> {
        let (r, plan) = self.plan(role, size, fields)?;
        let t = plan.targets.iter().find(|t| t.name == name)?;
        placed(r, &plan, t, size, fields)
    }

    /// The host's slots for this instance — nodes named `%name`, each
    /// where the theme put it and shown — in paint order: what the host
    /// draws itself (an icon it holds, a curve it computes) in a place the
    /// theme lays out. Drawn by the host after [`Theme::record`], so over
    /// the theme's own picture.
    #[must_use]
    pub fn slots(&self, role: &str, size: (f64, f64), fields: &dyn Fields) -> Vec<(String, Rect)> {
        let Some((r, plan)) = self.plan(role, size, fields) else {
            return Vec::new();
        };
        plan.slots
            .iter()
            .filter_map(|t| placed(r, &plan, t, size, fields).map(|at| (t.name.clone(), at)))
            .collect()
    }

    /// Every hit target's name, topmost first.
    #[must_use]
    pub fn targets(&self, role: &str, size: (f64, f64), fields: &dyn Fields) -> Vec<String> {
        self.plan(role, size, fields)
            .map(|(_, p)| p.targets.iter().map(|t| t.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Whether a record unit's commands are kept by the values its
    /// bindings came to, and replayed for the next instance with the same
    /// values (on by default). Off, every unit is painted from its
    /// primitives each time, as the live pass always is: the same
    /// picture, for a host that would rather not hold the memory, and for
    /// measuring one against the other.
    pub fn keep_pictures(&self, keep: bool) {
        self.keep.store(keep, std::sync::atomic::Ordering::Relaxed);
    }

    /// Where a unit is painted for this instance (the offset its ancestors'
    /// bindings give it), or `None` when it is hidden.
    fn shown(instance: &Instance<'_>, unit: &Unit) -> Option<kurbo::Vec2> {
        let Instance {
            role: r,
            plan,
            size,
            fields,
        } = *instance;
        // A hidden unit (a state variant not in that state) costs only
        // this.
        for &i in &unit.gate {
            let b = &r.binds[i];
            let parent = plan.parents.get(&b.node).copied().unwrap_or(size);
            if b.expr
                .eval(&InstanceScope {
                    size,
                    parent,
                    fields,
                    font: &plan.font,
                })
                .truthy()
                == Some(false)
            {
                return None;
            }
        }
        // Hidden or moved by an ancestor.
        moved(r, plan, &unit.outer, size, fields)
    }

    fn paint_unit(
        &self,
        instance: &Instance<'_>,
        unit: &Unit,
        canvas: &mut dyn Canvas,
        at: Affine,
    ) {
        if let Some(outer) = Self::shown(instance, unit) {
            self.paint_shown(instance, unit, canvas, at * Affine::translate(outer));
        }
    }

    /// A record unit (`plan.record[k]`): what it painted the last time its
    /// bindings came to these values, replayed; painted and kept
    /// otherwise.
    fn paint_recorded(
        &self,
        instance: &Instance<'_>,
        (k, unit): (usize, &Unit),
        canvas: &mut dyn Canvas,
        at: Affine,
    ) {
        thread_local! {
            /// The values being looked up: one buffer, not one a unit.
            static VALUES: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let Instance {
            role: r,
            plan,
            size,
            fields,
        } = *instance;
        let Some(outer) = Self::shown(instance, unit) else {
            return;
        };
        let at = at * Affine::translate(outer);
        let kept = plan
            .painted
            .get(k)
            .filter(|_| self.keep.load(std::sync::atomic::Ordering::Relaxed));
        let Some(kept) = kept else {
            self.paint_shown(instance, unit, canvas, at);
            return;
        };
        // Everything the commands depend on besides the layout: the values
        // of the unit's own bindings and of the scales above it.
        let mut values = VALUES.with_borrow_mut(std::mem::take);
        values.clear();
        values.extend(unit.inner.iter().chain(&unit.scalers).map(|&i| {
            let b = &r.binds[i];
            let parent = plan.parents.get(&b.node).copied().unwrap_or(size);
            b.expr.eval(&InstanceScope {
                size,
                parent,
                fields,
                font: &plan.font,
            })
        }));
        let hash = crate::theme::runtime::plan::hash_of(&values);
        let lock = || {
            kept.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        let mut pictures = lock();
        if pictures.on() {
            let found = pictures.get(hash, &values);
            drop(pictures);
            let rec = found.unwrap_or_else(|| {
                let mut rec = crate::render::canvas::Recording::new();
                self.paint_shown(instance, unit, &mut rec, Affine::IDENTITY);
                let rec = Arc::new(rec);
                lock().put(hash, &values, rec.clone());
                rec
            });
            rec.replay(canvas, at);
        } else {
            drop(pictures);
            self.paint_shown(instance, unit, canvas, at);
        }
        VALUES.with_borrow_mut(|v| *v = values);
    }

    /// Paint a shown unit under `root` (canvas ← instance space, the
    /// unit's own offset included).
    fn paint_shown(
        &self,
        instance: &Instance<'_>,
        unit: &Unit,
        canvas: &mut dyn Canvas,
        root: Affine,
    ) {
        let Instance {
            role: r,
            plan,
            size,
            fields,
        } = *instance;

        let mut prims = unit.prims.clone();
        let mut hidden: Vec<(u32, u32)> = Vec::new();
        // The moves applied, by the span they moved: a scale pivots on
        // where its node ended up, not where it was laid out.
        let mut moves: Vec<((u32, u32), f64, f64)> = Vec::new();
        // Nodes with children whose opacity is bound: span, opacity, node.
        let mut fades: Vec<((u32, u32), f64, NodeId)> = Vec::new();
        for &i in &unit.inner {
            let b = &r.binds[i];
            let parent = plan.parents.get(&b.node).copied().unwrap_or(size);
            let v = b.expr.eval(&InstanceScope {
                size,
                parent,
                fields,
                font: &plan.font,
            });
            if v.is_missing() {
                continue;
            }
            let span = plan.order.get(&b.node).copied().unwrap_or((0, 0));
            match b.prop {
                Prop::Visible => {
                    if v.truthy() == Some(false) {
                        hidden.push(span);
                    }
                }
                Prop::X | Prop::Y => {
                    let Some(to) = v.num() else { continue };
                    let d = offset(r, plan, b, to);
                    let (dx, dy) = if b.prop == Prop::X {
                        (d, 0.0)
                    } else {
                        (0.0, d)
                    };
                    moves.push((span, dx, dy));
                    for p in &mut prims {
                        if within(plan, owner(p), span) {
                            shift(p, dx, dy);
                        }
                    }
                }
                // A node with children fades with them, as one layer
                // (below): overlapping children do not show through each
                // other, as they would each faded alone.
                Prop::Opacity if has_children(r, b.node) => {
                    if let Some(k) = v.num() {
                        fades.push((span, k.clamp(0.0, 1.0), b.node));
                    }
                }
                _ => {
                    for p in &mut prims {
                        if owner(p) == b.node {
                            patch(p, b, &v);
                        }
                    }
                }
            }
        }
        for (span, opacity, node) in fades {
            let (Some(first), Some(last)) = (
                prims.iter().position(|p| within(plan, owner(p), span)),
                prims.iter().rposition(|p| within(plan, owner(p), span)),
            ) else {
                continue;
            };
            layer(&mut prims, first..last + 1, opacity, node);
        }
        // Scaled nodes: their primitives wrapped in a group that scales
        // about the node's laid-out origin.
        for &i in &unit.inner {
            let b = &r.binds[i];
            if !matches!(b.prop, Prop::Scale | Prop::ScaleX | Prop::ScaleY) {
                continue;
            }
            let parent = plan.parents.get(&b.node).copied().unwrap_or(size);
            let Some(k) = b
                .expr
                .eval(&InstanceScope {
                    size,
                    parent,
                    fields,
                    font: &plan.font,
                })
                .num()
            else {
                continue;
            };
            let (kx, ky) = match b.prop {
                Prop::ScaleX => (k, 1.0),
                Prop::ScaleY => (1.0, k),
                _ => (k, k),
            };
            let span = plan.order.get(&b.node).copied().unwrap_or((0, 0));
            let (Some(first), Some(last)) = (
                prims.iter().position(|p| within(plan, owner(p), span)),
                prims.iter().rposition(|p| within(plan, owner(p), span)),
            ) else {
                continue;
            };
            let at = plan.order.get(&b.node).map_or(0, |o| o.0);
            let (mx, my) = moves
                .iter()
                .filter(|((s, e), ..)| *s <= at && at < *e)
                .fold((0.0, 0.0), |(x, y), (_, dx, dy)| (x + dx, y + dy));
            let (ox, oy) = plan
                .boxes
                .get(&b.node)
                .map_or((0.0, 0.0), |lb| (lb.x + mx, lb.y + my));
            let transform = crate::render::anyrender_renderer::AffineTransform2D::from([
                [kx, 0.0, ox - kx * ox],
                [0.0, ky, oy - ky * oy],
            ]);
            prims.insert(last + 1, PaintPrimitive::GroupEnd { node_id: b.node });
            prims.insert(
                first,
                PaintPrimitive::GroupStart {
                    node_id: b.node,
                    transform,
                },
            );
        }
        // Scaled by an ancestor painted elsewhere (a knob's moving parts
        // under the frame that sizes it): about that ancestor's origin,
        // innermost applied first, so the outermost wraps everything.
        for &i in unit.scalers.iter().rev() {
            let b = &r.binds[i];
            let parent = plan.parents.get(&b.node).copied().unwrap_or(size);
            if b.prop == Prop::Opacity {
                // Faded by an ancestor painted elsewhere (a meter moving
                // in a muted strip): this unit fades as that one does.
                let k = b
                    .expr
                    .eval(&InstanceScope {
                        size,
                        parent,
                        fields,
                        font: &plan.font,
                    })
                    .num();
                if let Some(k) = k {
                    let all = 0..prims.len();
                    layer(&mut prims, all, k.clamp(0.0, 1.0), b.node);
                }
                continue;
            }
            let Some(k) = b
                .expr
                .eval(&InstanceScope {
                    size,
                    parent,
                    fields,
                    font: &plan.font,
                })
                .num()
            else {
                continue;
            };
            let (kx, ky) = match b.prop {
                Prop::ScaleX => (k, 1.0),
                Prop::ScaleY => (1.0, k),
                _ => (k, k),
            };
            let (ox, oy) = plan
                .boxes
                .get(&b.node)
                .map_or((0.0, 0.0), |lb| (lb.x, lb.y));
            let transform = crate::render::anyrender_renderer::AffineTransform2D::from([
                [kx, 0.0, ox - kx * ox],
                [0.0, ky, oy - ky * oy],
            ]);
            prims.insert(
                0,
                PaintPrimitive::GroupStart {
                    node_id: b.node,
                    transform,
                },
            );
            prims.push(PaintPrimitive::GroupEnd { node_id: b.node });
        }
        let keep = |id: NodeId| {
            let i = plan.order.get(&id).map_or(0, |s| s.0);
            !hidden.iter().any(|(s, e)| *s <= i && i < *e)
        };
        paint_filtered(canvas, &prims, root, &plan.font, &keep);
    }
}

/// The offset bindings on `node` and its ancestors (`movers`) give it for
/// this instance, or `None` when one of them hides it.
/// Where a target or slot is for this instance: moved by its bindings and
/// its ancestors', sized by its own — or `None` when hidden.
fn placed(
    r: &Role,
    plan: &Plan,
    t: &crate::theme::runtime::plan::Target,
    size: (f64, f64),
    fields: &dyn Fields,
) -> Option<Rect> {
    let mut at = t.rect + moved(r, plan, &t.movers, size, fields)?;
    for &i in &t.sizers {
        let b = &r.binds[i];
        let parent = plan.parents.get(&b.node).copied().unwrap_or(size);
        let Some(v) = b
            .expr
            .eval(&InstanceScope {
                size,
                parent,
                fields,
                font: &plan.font,
            })
            .num()
        else {
            continue;
        };
        if b.prop == Prop::W {
            at.x1 = at.x0 + v.max(0.0);
        } else {
            at.y1 = at.y0 + v.max(0.0);
        }
    }
    Some(at)
}

/// A slot for this instance: placed, its arguments evaluated — or `None`
/// when it is hidden.
fn slot_of(
    r: &Role,
    plan: &Plan,
    t: &crate::theme::runtime::plan::Target,
    size: (f64, f64),
    fields: &dyn Fields,
) -> Option<Slot> {
    let rect = placed(r, plan, t, size, fields)?;
    let scope = InstanceScope {
        size,
        parent: plan.parents.get(&t.node).copied().unwrap_or(size),
        fields,
        font: &plan.font,
    };
    let args = r
        .slot_args
        .get(&t.node)
        .into_iter()
        .flatten()
        .filter_map(|(name, expr)| {
            let v = expr.eval(&scope);
            (!v.is_missing()).then(|| (name.clone(), v))
        })
        .collect();
    Some(Slot {
        name: t.name.clone(),
        rect,
        args,
    })
}

fn moved(
    r: &Role,
    plan: &Plan,
    movers: &[usize],
    size: (f64, f64),
    fields: &dyn Fields,
) -> Option<kurbo::Vec2> {
    let mut d = kurbo::Vec2::ZERO;
    for &i in movers {
        let b = &r.binds[i];
        let parent = plan.parents.get(&b.node).copied().unwrap_or(size);
        let v = b.expr.eval(&InstanceScope {
            size,
            parent,
            fields,
            font: &plan.font,
        });
        match b.prop {
            Prop::Visible if v.truthy() == Some(false) => return None,
            Prop::X | Prop::Y => {
                let Some(to) = v.num() else { continue };
                let delta = offset(r, plan, b, to);
                if b.prop == Prop::X {
                    d.x += delta;
                } else {
                    d.y += delta;
                }
            }
            _ => {}
        }
    }
    Some(d)
}

/// How far an `x`/`y` binding to `to` (in the parent's space) moves its
/// node from where the layout put it.
fn offset(r: &Role, plan: &Plan, b: &Bound, to: f64) -> f64 {
    let pick = |lb: &crate::render::LayoutBox| if b.prop == Prop::X { lb.x } else { lb.y };
    let laid = plan.boxes.get(&b.node).map_or(0.0, pick);
    let origin = r
        .scene
        .node(b.node)
        .and_then(|n| n.parent)
        .and_then(|p| plan.boxes.get(&p))
        .map_or(0.0, pick);
    origin + to - laid
}

fn has_children(r: &Role, id: NodeId) -> bool {
    r.scene.node(id).is_some_and(|n| !n.children.is_empty())
}

/// How far past its primitives' boxes a fading layer reaches: room for a
/// stroke, a glow, a part scaled or turned about its origin.
const LAYER_MARGIN: f64 = 32.0;

/// Wrap `prims[range]` in a layer composited at `opacity`, over the box
/// of everything in it. Nothing at full opacity: no layer is worth its
/// cost.
fn layer(
    prims: &mut Vec<PaintPrimitive>,
    range: std::ops::Range<usize>,
    opacity: f64,
    node: NodeId,
) {
    if (opacity - 1.0).abs() <= 1e-6 {
        return;
    }
    let bounds = prims[range.clone()]
        .iter()
        .filter_map(|p| match p {
            PaintPrimitive::Rect {
                x,
                y,
                width,
                height,
                ..
            }
            | PaintPrimitive::Path {
                x,
                y,
                width,
                height,
                ..
            } => Some(Rect::new(*x, *y, x + width, y + height)),
            PaintPrimitive::Text {
                x,
                y,
                width,
                font_size,
                line_height,
                ..
            } => Some(Rect::new(
                *x,
                *y,
                x + width,
                y + line_height.unwrap_or(font_size * 1.2),
            )),
            _ => None,
        })
        .reduce(|a, b| a.union(b));
    let Some(b) = bounds.map(|b| b.inflate(LAYER_MARGIN, LAYER_MARGIN)) else {
        return;
    };
    prims.insert(range.end, PaintPrimitive::LayerEnd { node_id: node });
    prims.insert(
        range.start,
        PaintPrimitive::LayerStart {
            node_id: node,
            x: b.x0,
            y: b.y0,
            width: b.width(),
            height: b.height(),
            blend: BlendMix::Normal,
            opacity,
        },
    );
}

fn within(plan: &Plan, id: NodeId, span: (u32, u32)) -> bool {
    plan.order
        .get(&id)
        .is_some_and(|(i, _)| span.0 <= *i && *i < span.1)
}

fn prgba(c: crate::theme::expr::Rgba) -> Prgba {
    Prgba {
        r: f64::from(c.r),
        g: f64::from(c.g),
        b: f64::from(c.b),
        a: f64::from(c.a),
    }
}

fn shift(p: &mut PaintPrimitive, dx: f64, dy: f64) {
    match p {
        PaintPrimitive::Rect { x, y, .. }
        | PaintPrimitive::Path { x, y, .. }
        | PaintPrimitive::Text { x, y, .. }
        | PaintPrimitive::LayerStart { x, y, .. }
        | PaintPrimitive::ClipStart { x, y, .. }
        | PaintPrimitive::MaskDefStart { x, y, .. }
        | PaintPrimitive::MaskApplyStart { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
        PaintPrimitive::GroupStart { transform, .. } => {
            transform.tx += dx;
            transform.ty += dy;
        }
        _ => {}
    }
}

/// Set one bound paint property on a node's own primitive.
fn patch(p: &mut PaintPrimitive, b: &Bound, v: &Value) {
    match (b.prop, p) {
        (Prop::Fill, PaintPrimitive::Rect { fills, .. } | PaintPrimitive::Path { fills, .. }) => {
            if let Some(c) = v.color() {
                let blend = fills.first().map_or(BlendMix::Normal, |f| f.1.clone());
                *fills = vec![(FillPaint::Solid(prgba(c)), blend)];
            }
        }
        (Prop::Fill, PaintPrimitive::Text { color, .. }) => {
            if let Some(c) = v.color() {
                *color = prgba(c);
            }
        }
        (
            Prop::Stroke,
            PaintPrimitive::Rect {
                stroke: Some(s), ..
            }
            | PaintPrimitive::Path {
                stroke: Some(s), ..
            },
        ) => {
            if let Some(c) = v.color() {
                s.color = prgba(c);
                s.gradient = None;
            }
        }
        (
            Prop::Text,
            PaintPrimitive::Text {
                text, style_runs, ..
            },
        ) => {
            if let Some(t) = v.as_text() {
                *text = t.to_string();
                style_runs.clear();
            }
        }
        (Prop::W, PaintPrimitive::Rect { width, .. } | PaintPrimitive::Text { width, .. }) => {
            if let Some(n) = v.num() {
                *width = n.max(0.0);
            }
        }
        (Prop::H, PaintPrimitive::Rect { height, .. }) => {
            if let Some(n) = v.num() {
                *height = n.max(0.0);
            }
        }
        (
            Prop::Rotation,
            PaintPrimitive::Rect { rotation, .. } | PaintPrimitive::Path { rotation, .. },
        ) => {
            if let Some(deg) = v.num() {
                *rotation = deg.to_radians();
            }
        }
        (
            Prop::Dash,
            PaintPrimitive::Rect {
                stroke: Some(s), ..
            }
            | PaintPrimitive::Path {
                stroke: Some(s), ..
            },
        ) => {
            if let Some(n) = v.num() {
                if n <= 0.01 {
                    // Nothing of it: a zero dash would still draw its caps.
                    s.color.a = 0.0;
                } else {
                    s.dash_pattern = vec![n, DASH_GAP];
                }
            }
        }
        (Prop::InsetTop | Prop::InsetBottom | Prop::InsetLeft | Prop::InsetRight, p) => {
            if let Some(n) = v.num() {
                inset(p, b.prop, n.max(0.0));
            }
        }
        (Prop::Geometry, PaintPrimitive::Path { fill_paths, .. }) => {
            if let Some(path) = v.as_text() {
                *fill_paths = vec![path.to_string()];
            }
        }
        (Prop::Size, PaintPrimitive::Text { font_size, .. }) => {
            if let Some(n) = v.num() {
                *font_size = n.max(0.0);
            }
        }
        (
            Prop::RadiusTopLeft
            | Prop::RadiusTopRight
            | Prop::RadiusBottomRight
            | Prop::RadiusBottomLeft,
            PaintPrimitive::Rect { corner_radii, .. },
        ) => {
            if let Some(n) = v.num() {
                crate::theme::runtime::compile::set_corner(corner_radii, b.prop, n);
            }
        }
        (Prop::Radius, PaintPrimitive::Rect { corner_radii, .. }) => {
            if let Some(n) = v.num() {
                let r = n.max(0.0);
                *corner_radii = crate::document::proto::CornerRadii {
                    top_left: r,
                    top_right: r,
                    bottom_right: r,
                    bottom_left: r,
                };
            }
        }
        (
            Prop::Opacity,
            PaintPrimitive::Rect { fills, stroke, .. } | PaintPrimitive::Path { fills, stroke, .. },
        ) => {
            if let Some(k) = v.num() {
                let k = k.clamp(0.0, 1.0);
                for (f, _) in fills.iter_mut() {
                    if let FillPaint::Solid(c) = f {
                        c.a *= k;
                    }
                }
                if let Some(s) = stroke {
                    s.color.a *= k;
                }
            }
        }
        (Prop::Opacity, PaintPrimitive::Text { color, .. }) => {
            if let Some(k) = v.num() {
                color.a *= k.clamp(0.0, 1.0);
            }
        }
        _ => {}
    }
}

/// Shrink a node's own box (its rect, its clip) from one side.
///
/// What it shows stays where it was: a gradient across a rect is kept on
/// the box it was laid across, so a meter's lit part reveals the colours
/// of its whole travel rather than squeezing them into the part lit.
fn inset(p: &mut PaintPrimitive, side: Prop, by: f64) {
    let (PaintPrimitive::Rect {
        x,
        y,
        width,
        height,
        ..
    }
    | PaintPrimitive::ClipStart {
        x,
        y,
        width,
        height,
        ..
    }) = p
    else {
        return;
    };
    let before = (*x, *y, *width, *height);
    match side {
        Prop::InsetTop => {
            let by = by.min(*height);
            *y += by;
            *height -= by;
        }
        Prop::InsetBottom => *height = (*height - by).max(0.0),
        Prop::InsetLeft => {
            let by = by.min(*width);
            *x += by;
            *width -= by;
        }
        Prop::InsetRight => *width = (*width - by).max(0.0),
        _ => {}
    }
    let after = (*x, *y, *width, *height);
    if let PaintPrimitive::Rect { fills, .. } = p {
        for (fill, _) in fills.iter_mut() {
            keep_gradient(fill, before, after);
        }
    }
}

/// Re-express a gradient laid across box `from` as one across box `to`
/// that paints the same colours in the same places.
fn keep_gradient(fill: &mut FillPaint, from: (f64, f64, f64, f64), to: (f64, f64, f64, f64)) {
    let (FillPaint::GradientLinear { transform, .. }
    | FillPaint::GradientRadial { transform, .. }
    | FillPaint::GradientAngular { transform, .. }) = fill
    else {
        return;
    };
    let ((x, y, w, h), (x1, y1, w1, h1)) = (from, to);
    if w1 <= 1e-9 || h1 <= 1e-9 {
        return;
    }
    // Box units of `from` → box units of `to`, after the gradient's own.
    let (ma, md, mx, my) = (w / w1, h / h1, (x - x1) / w1, (y - y1) / h1);
    let t = transform.unwrap_or(crate::render::anyrender_renderer::AffineTransform2D::from(
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    ));
    *transform = Some(crate::render::anyrender_renderer::AffineTransform2D::from(
        [
            [ma * t.a, ma * t.b, ma.mul_add(t.tx, mx)],
            [md * t.c, md * t.d, md.mul_add(t.ty, my)],
        ],
    ));
}

/// The box a hugging text takes for `text` at `size`: its advance, and the
/// pixel the painter sets it in by on each side.
pub(crate) fn text_box_width(
    font: &crate::render::canvas::Font,
    t: &crate::document::proto::TextData,
    text: &str,
    size: f64,
) -> f64 {
    use crate::document::proto::TextCase;
    let spec = crate::render::anyrender_renderer::text_font(t);
    let cased = match t.text_case {
        TextCase::Upper | TextCase::SmallCaps | TextCase::SmallCapsForced => text.to_uppercase(),
        TextCase::Lower => text.to_lowercase(),
        _ => text.to_owned(),
    };
    font.width_of(&spec, &cased, size.max(1.0), t.letter_spacing) + 2.0
}
