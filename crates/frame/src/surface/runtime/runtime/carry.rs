//! Dragging from one control onto another: what a source
//! [`carries`](crate::surface::proto::Carry) is put where it is let go, on a
//! control that [`takes`](crate::surface::proto::TakeRule) it.

use crate::document::proto::{NodeId, NodeKind, Op, Prop};
use crate::surface::proto::{
    Assign, CARRIED, Carry, Control, Give, ITEM_INDEX, SlotRole, TakeRule,
};
use crate::surface::runtime::gesture::Input;

use super::{EngineCall, Runtime};

/// A press on a source, and what has become of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Carrying {
    pub from: NodeId,
    /// The press, for a source that is only clicked.
    down: Input,
    /// Gone far enough to be a drag.
    pub out: bool,
    /// The control under the pointer that takes it.
    pub over: Option<NodeId>,
}

impl Runtime {
    fn carried(&self, from: NodeId) -> Option<&Carry> {
        let control = self.surface.controls.get(&from)?;
        control.interact.as_ref()?.carries.as_ref()
    }

    /// A press on something that can be carried: it is a click until it goes.
    pub(super) fn pick_up(&mut self, id: NodeId, down: Input) -> bool {
        if self.carried(id).is_none() {
            return false;
        }
        self.ui.carry = Some(Carrying {
            from: id,
            down,
            out: false,
            over: None,
        });
        true
    }

    /// The rule by which `control` takes what is in the hand.
    pub(super) fn takes<'a>(&self, control: &'a Control) -> Option<&'a TakeRule> {
        let c = self.ui.carry.as_ref().filter(|c| c.out)?;
        let kind = &self.carried(c.from)?.kind;
        let rules = &control.interact.as_ref()?.takes;
        rules
            .iter()
            .find(|r| r.kind == *kind && r.when.as_ref().is_none_or(|w| self.holds(w)))
    }

    /// Follow the pointer. Whether something is carried.
    pub(super) fn carry_on(&mut self, x: f64, y: f64) -> bool {
        let Some(c) = self.ui.carry else {
            return false;
        };
        let out = c.out || self.ui.press.as_ref().is_some_and(|p| p.moved);
        self.ui.carry = Some(Carrying { out, ..c });
        let over = self.taker_at(x, y).filter(|t| *t != c.from);
        self.ui.carry = Some(Carrying { out, over, ..c });
        true
    }

    /// What takes it at a point: the control there, or the nearest that holds
    /// that one.
    fn taker_at(&self, x: f64, y: f64) -> Option<NodeId> {
        let mut at = self.hit(x, y);
        while let Some(id) = at {
            let control = self.surface.controls.get(&id);
            if control.is_some_and(|c| self.takes(c).is_some()) {
                return Some(id);
            }
            at = self.surface.scene.node(id).and_then(|n| n.parent);
        }
        None
    }

    /// Let go. `None`: nothing was carried, or it was only pressed (and has
    /// been, now); the release goes on as any other.
    pub(super) fn put_down(
        &mut self,
        input: Input,
        t: f64,
        calls: &mut Vec<EngineCall>,
    ) -> Option<()> {
        let c = self.ui.carry?;
        if !c.out {
            self.ui.carry = None;
            if matches!(input, Input::Up { .. }) {
                calls.extend(self.feed(c.from, c.down, t));
            }
            return None;
        }
        let rule = c
            .over
            .filter(|_| matches!(input, Input::Up { .. }))
            .and_then(|id| self.surface.controls.get(&id))
            .and_then(|control| self.takes(control))
            .cloned();
        let value = self.carried(c.from).and_then(Carry::number);
        self.ui.carry = None;
        if let (Some(rule), Some(value)) = (rule, value) {
            self.connect(&rule, value, t, calls);
        }
        Some(())
    }

    /// Drop what is carried where nothing takes it (Escape).
    pub(super) fn drop_carried(&mut self) -> bool {
        self.ui.carry.take().is_some_and(|c| c.out)
    }

    fn connect(&mut self, rule: &TakeRule, value: f64, t: f64, calls: &mut Vec<EngineCall>) {
        let given = |g: &Give, item: u32| {
            let addr = g.addr.0.replace(CARRIED, &format!("{value}"));
            let addr = addr.replace(ITEM_INDEX, &item.to_string());
            Assign::new(addr, g.value.unwrap_or(value))
        };
        let Some(template) = rule.repeat.map(NodeId) else {
            for g in rule.set.iter().chain(&rule.then) {
                let a = given(g, 0);
                self.set_real(&a.addr, a.value, t, calls);
            }
            return;
        };
        let Some(tpl) = self.expansion.templates.get(&template).cloned() else {
            return;
        };
        // Connected already: once is enough.
        let there = (tpl.first..tpl.first.saturating_add(tpl.count)).any(|n| {
            self.item_used(template, n)
                && rule.set.iter().map(|g| given(g, n)).all(|a| {
                    let now = self.real(&a.addr);
                    now.is_some_and(|v| (v - a.value).abs() < 1e-6)
                })
        });
        if there {
            return;
        }
        let Some(n) = self.take_item(template, t, calls) else {
            return;
        };
        for g in rule.set.iter().chain(&rule.then) {
            let a = given(g, n);
            self.set_real(&a.addr, a.value, t, calls);
        }
        self.switch_on(&tpl, n, t, calls);
    }

    /// The line from what is carried to the pointer.
    pub(super) fn carry_line(&self) -> Option<Vec<Op>> {
        let c = self.ui.carry.filter(|c| c.out)?;
        let (x, y) = self.ui.pointer?;
        let control = self.surface.controls.get(&c.from)?;
        let from = self.hit_box_of(c.from, control)?;
        let (dx, dy) = self.displacement(c.from);
        let (x, y) = self.local(c.from, x - dx, y - dy);
        let mut ops = Vec::new();
        for node in control.slots_of(SlotRole::CarryLine).map(NodeId) {
            // In the space of the node drawn as the line.
            let Some(b) = self.box_of(node) else { continue };
            let line = format!(
                "M{:.2} {:.2}L{:.2} {:.2}",
                from.x + from.width / 2.0 - b.x,
                from.y + from.height / 2.0 - b.y,
                x - b.x,
                y - b.y,
            );
            ops.push(super::draw::set(node, Prop::Kind(NodeKind::Vector)));
            ops.push(super::draw::set(node, Prop::FillGeometry(vec![line])));
            ops.push(super::draw::set(node, Prop::StrokeGeometry(Vec::new())));
            ops.push(super::draw::set(node, Prop::Visible(true)));
        }
        Some(ops)
    }
}
