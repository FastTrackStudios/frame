//! Drawing the interaction layer on the render copy: unused items and
//! failing `show_if`s hidden, a handle dragged out dimmed, context text
//! resolved, closed popovers and menus hidden, open ones lifted above
//! everything at their placement, menu check marks.

use crate::document::proto::{NodeId, NodeKind, Op, Paint, Prop, Size, Transform};
use crate::surface::proto::{
    Binding, Control, ControlKind, ParamKind, SlotRole, Source, substitute,
};

use super::Runtime;
use super::shown::Drawn;
use crate::surface::runtime::visual::{ControlState, regradient};
use crate::surface::runtime::visual_ui::{Interaction, ramp};

pub(super) fn set(id: NodeId, prop: Prop) -> Op {
    Op::Set { id, prop }
}

impl Runtime {
    /// What each control shows right now: its values, and its selection,
    /// hover, tint, text and editing state.
    #[must_use]
    pub fn state(&self, id: NodeId, control: &Control, t: f64) -> ControlState {
        let mut s = self.base_state(id, control, t);
        s.ui = self.interaction(id, control, s.position);
        if matches!(control.kind, ControlKind::Canvas { .. }) {
            s.trace = self.drawn_trace(id);
        }
        if let Some(Binding {
            source: Source::Param { addr },
            ..
        }) = &control.binding
            && self
                .catalog
                .param(addr)
                .is_some_and(|p| p.kind == ParamKind::Text)
        {
            let text = self.texts.get(addr).cloned().unwrap_or_default();
            s.ui.empty = text.is_empty();
            s.value_text = Some(text);
            s.label_text = self
                .catalog
                .param(addr)
                .map(|p| p.short_name.clone().unwrap_or_else(|| p.name.clone()));
        }
        if control.slots_of(SlotRole::Unit).next().is_some()
            && let Some((number, unit)) = s.value_text.as_deref().and_then(|t| t.rsplit_once(' '))
        {
            s.unit_text = Some(unit.to_string());
            s.value_text = Some(number.to_string());
        }
        self.moves(control, &mut s);
        if control.slots_of(SlotRole::After).next().is_some() {
            s.ui.text_end = self.text_end(control, s.value_text.as_deref());
        }
        s
    }

    /// Where what moves a control's value may take it, and where it is now.
    fn moves(&self, control: &Control, s: &mut ControlState) {
        let (Some(moved), Some(b)) = (&control.moved, &control.binding) else {
            return;
        };
        let Source::Param { addr } = &b.source else {
            return;
        };
        let place = |real: f64| Some(b.to_position(self.normalized(addr, real)?).clamp(0.0, 1.0));
        if let (Some(value), Some(by)) = (
            self.real(addr),
            moved.by.as_ref().and_then(|a| self.real(a)),
        ) {
            let far = place(value + by).filter(|_| by != 0.0);
            s.mod_range = far.map(|far| (s.position.min(far), s.position.max(far)));
        }
        let now = moved
            .now
            .as_ref()
            .and_then(|id| self.stream_value(id, None));
        s.moved_to = now.filter(|v| v.is_finite()).and_then(place);
    }

    fn interaction(&self, id: NodeId, control: &Control, position: f64) -> Interaction {
        let mut i = Interaction {
            selected: self.ui.selected.contains(&id),
            hovered: self.ui.hover == Some(id) || self.captured == Some(id),
            edit: self.edit_view(id),
            ..Interaction::default()
        };
        if self.ui.carry.is_some() {
            i.takes = self.takes(control).is_some();
            i.takes_over = self.ui.carry.is_some_and(|c| c.over == Some(id));
        }
        if !control.tint.is_empty() {
            // A handle's tint follows its x; a curve's its `tint` input
            // across its x axis; anything else its position.
            let curve_at = match &control.kind {
                ControlKind::Curve { inputs, x, .. } => inputs
                    .iter()
                    .find(|i| i.name == "tint")
                    .and_then(|i| match &i.source {
                        crate::surface::proto::InputSource::Param { addr } => {
                            self.real(addr).map(|v| x.to_unit(v))
                        }
                        crate::surface::proto::InputSource::Const { value } => {
                            Some(x.to_unit(*value))
                        }
                        crate::surface::proto::InputSource::Stream { .. }
                        | crate::surface::proto::InputSource::Feed { .. } => None,
                    }),
                _ => None,
            };
            // The colour of a place on the whole axis, however much is seen.
            let on_axis = match &control.kind {
                ControlKind::Handle { x, x_map, .. } if control.window.is_some() => {
                    self.handle_axis(x.as_ref(), x_map)
                }
                _ => None,
            };
            let at = match (self.handle_uv(control), curve_at.or(on_axis)) {
                (_, Some(u)) if on_axis.is_some() => u,
                (Some((Some(u), _)), _) => u,
                (_, Some(u)) => u,
                _ => position,
            };
            i.tint = ramp(&control.tint, at);
            i.tint_shades = control.tint_shades;
        }
        match &control.kind {
            ControlKind::Canvas { .. } => {
                if let (Some(m), Some(b)) = (
                    self.ui.marquee.as_ref().filter(|m| m.canvas == id),
                    self.box_of(id),
                ) {
                    let (x0, x1) = (m.from.0.min(m.to.0), m.from.0.max(m.to.0));
                    let (y0, y1) = (m.from.1.min(m.to.1), m.from.1.max(m.to.1));
                    i.marquee = Some((x0 - b.x, y0 - b.y, x1 - x0, y1 - y0));
                }
            }
            ControlKind::Menu { items, .. } => {
                let active = self
                    .ui
                    .menus
                    .iter()
                    .find(|m| m.node == id)
                    .and_then(|m| m.active);
                if let (Some(row), Some(mb)) = (active.and_then(|a| items.get(a)), self.box_of(id))
                    && let Some(rb) = self.box_of(NodeId(row.row))
                {
                    i.highlight = Some((rb.y - mb.y, rb.height));
                }
            }
            _ => {}
        }
        i
    }

    /// Whether a control is drawn at all (worth driving).
    pub(crate) fn drawn(&self, id: NodeId) -> bool {
        if self.expansion.template_nodes.contains(&id) {
            return false;
        }
        if let Some((t, n)) = self.expansion.item_of(id)
            && !self.item_used(t, n)
        {
            return false;
        }
        match self.floating_root(id) {
            Some(root) => self.floating_origin(root).is_some(),
            None => true,
        }
    }

    /// The interaction layer's ops on the render copy.
    pub(super) fn frame_ui(&self, scene: &mut Drawn, up: Vec<NodeId>) {
        let mut ops: Vec<Op> = Vec::new();
        // A handle dragged out of its area fades: let go and it's gone.
        if let Some(id) = self.ui.outside
            && let Some(n) = scene.node(id)
        {
            ops.push(set(id, Prop::Opacity(n.opacity * 0.35)));
        }
        ops.extend(self.carry_line().into_iter().flatten().filter(|o| match o {
            Op::Set { id, .. } => scene.node(*id).is_some(),
            _ => false,
        }));
        // Context popovers and menus print their item's index.
        for ctx in self.expansion.contexts.values() {
            let Some(n) = ctx.bound else { continue };
            for (node, template) in &ctx.texts {
                if let Some(NodeKind::Text(data)) = scene.node(*node).map(|x| &x.kind) {
                    let mut data = data.clone();
                    data.characters = substitute(template, n);
                    if let Some(first) = data.runs.first().cloned() {
                        data.runs = vec![crate::document::proto::TextRun {
                            text: data.characters.clone(),
                            ..first
                        }];
                    }
                    ops.push(set(*node, Prop::Kind(NodeKind::Text(data))));
                }
            }
        }
        // Menus: check marks per their conditions.
        for m in &self.ui.menus {
            let Some(ControlKind::Menu { items, .. }) =
                self.surface.controls.get(&m.node).map(|c| &c.kind)
            else {
                continue;
            };
            for item in items {
                let row = NodeId(item.row);
                if item.enabled.as_ref().is_some_and(|c| !self.holds(c))
                    && let Some(n) = scene.node(row)
                {
                    ops.push(set(row, Prop::Opacity(n.opacity * super::ui::ROW_OFF)));
                }
                if let Some(check) = item.check {
                    let on = item.checked.as_ref().is_some_and(|c| self.holds(c));
                    if !on {
                        ops.push(set(NodeId(check), Prop::Visible(false)));
                    }
                }
            }
        }
        scene.put(ops);
        // Popovers that are up are lifted over everything.
        self.dim_drawing(scene);
        self.draw_transitions(scene);
        self.draw_peaks(scene);
        let floating: Vec<NodeId> = up
            .into_iter()
            .chain(self.ui.menus.iter().map(|m| m.node))
            .collect();
        for id in floating {
            if self.is_docked(id) {
                self.dock(scene, id);
            } else {
                self.lift(scene, id);
            }
            self.point(scene, id);
            let opacity = self.popover_opacity(id);
            if opacity < 1.0
                && let Some(n) = scene.node(id)
            {
                let faded = Prop::Opacity(n.opacity * opacity);
                scene.transact([set(id, faded)]);
            }
        }
    }

    /// Place docked popover `id` in its anchor's area, under that area's
    /// handles: a band panel is drawn over the curves but never over a band.
    fn dock(&self, scene: &mut Drawn, id: NodeId) {
        let Some((x, y)) = self.floating_origin(id) else {
            return;
        };
        // On its way out it stays in the layer of the item it showed.
        let anchor = self.popover_anchor(id).or_else(|| {
            let ctx = self.expansion.contexts.get(&id)?;
            let n = ctx.bound?;
            let template = self.expansion.templates.get(&ctx.repeat)?;
            let root = *template.instances.get(&n)?;
            self.surface.scene.walk(root).into_iter().find(|n| {
                self.surface
                    .controls
                    .get(n)
                    .is_some_and(|c| matches!(c.kind, ControlKind::Handle { .. }))
            })
        });
        // The area: the anchor's parent (a handle's plot), and the layer it
        // is drawn in (a repeat instance) — the panel goes in the area's
        // container, before the first child holding a handle.
        let full = &self.surface.scene;
        let layer = anchor.and_then(|a| full.node(a)?.parent);
        let Some(container) = layer.and_then(|l| full.node(l)?.parent) else {
            self.lift(scene, id);
            return;
        };
        let Some(cbox) = self.box_of(container) else {
            self.lift(scene, id);
            return;
        };
        if scene.node(container).is_none() {
            // Its area is out of sight, and it with it.
            scene.put(vec![set(id, Prop::Visible(false))]);
            return;
        }
        let children = scene
            .node(container)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        let index = children
            .iter()
            .position(|c| *c != id && self.index.handled.contains(c))
            .unwrap_or(children.len());
        let Some(node) = scene.node(id) else { return };
        let t = Transform {
            tx: x - cbox.x,
            ty: y - cbox.y,
            ..node.transform
        };
        scene.transact([
            Op::Move {
                id,
                parent: container,
                index: u32::try_from(index).unwrap_or(u32::MAX),
            },
            set(id, Prop::Transform(t)),
            set(id, Prop::Visible(true)),
        ]);
    }

    /// Turn popover `id`'s `Pointer` and `Link` slots to its anchor.
    fn point(&self, scene: &mut Drawn, id: NodeId) {
        let Some(control) = self.surface.controls.get(&id) else {
            return;
        };
        let slots = |role| control.slots_of(role).map(NodeId);
        if slots(SlotRole::Pointer)
            .chain(slots(SlotRole::Link))
            .next()
            .is_none()
        {
            return;
        }
        let (Some((x, y)), Some(size)) = (self.floating_origin(id), scene.node(id).map(|n| n.size))
        else {
            return;
        };
        let Some(a) = self.popover_anchor(id).and_then(|a| self.anchor_box(a)) else {
            return;
        };
        let mut ops = Vec::new();
        let middle = a.x + a.width / 2.0 - x;
        let end = (size.height / 4.0).min(size.width / 2.0);
        let by = middle.clamp(end, size.width - end) - size.width / 2.0;
        for node in slots(SlotRole::Pointer).filter_map(|n| scene.node(n)) {
            let moved = |paints: &[Paint]| -> Vec<Paint> {
                let by = by / node.size.width.max(1e-6);
                let along = |t: Transform| Transform { tx: t.tx + by, ..t };
                paints.iter().map(|p| regradient(p, along)).collect()
            };
            ops.push(set(node.id, Prop::Fills(moved(&node.fills))));
            let mut stroke = node.stroke.clone();
            stroke.paints = moved(&stroke.paints);
            ops.push(set(node.id, Prop::Stroke(stroke)));
        }
        // From the anchor's near edge to the popover's.
        let below = a.y + a.height / 2.0 > y + size.height / 2.0;
        let (from, to) = if below {
            (a.y - y, size.height)
        } else {
            (a.y + a.height - y, 0.0)
        };
        let long = if below { from - to } else { to - from };
        for node in slots(SlotRole::Link).filter_map(|n| scene.node(n)) {
            if long <= 0.0 {
                ops.push(set(node.id, Prop::Visible(false)));
                continue;
            }
            let t = Transform {
                d: if below { -1.0 } else { 1.0 },
                tx: middle - node.size.width / 2.0,
                ty: from,
                ..Transform::default()
            };
            ops.push(set(node.id, Prop::Transform(t)));
            ops.push(set(
                node.id,
                Prop::Size(Size {
                    height: long,
                    ..node.size
                }),
            ));
        }
        scene.transact(ops);
    }

    /// Move floating node `id` to the top of its stage, at its placement.
    fn lift(&self, scene: &mut Drawn, id: NodeId) {
        let Some((x, y)) = self.floating_origin(id) else {
            return;
        };
        let Some(stage_box) = self.stage_of(id) else {
            return;
        };
        let stage = {
            let mut cur = id;
            loop {
                let Some(parent) = scene.node(cur).and_then(|n| n.parent) else {
                    break cur;
                };
                if scene
                    .node(parent)
                    .is_some_and(|p| matches!(p.kind, NodeKind::Page | NodeKind::Document))
                {
                    break cur;
                }
                cur = parent;
            }
        };
        let Some(node) = scene.node(id) else { return };
        let t = Transform {
            tx: x - stage_box.x,
            ty: y - stage_box.y,
            ..node.transform
        };
        scene.transact([
            Op::Move {
                id,
                parent: stage,
                index: u32::MAX,
            },
            set(id, Prop::Transform(t)),
            set(id, Prop::Visible(true)),
        ]);
    }
}
