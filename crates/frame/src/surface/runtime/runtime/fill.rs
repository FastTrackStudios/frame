//! Items of a [`Repeat`](crate::surface::proto::ControlKind::Repeat) made
//! when they are first shown.

use std::collections::{BTreeMap, HashSet};

use crate::document::proto::NodeId;
use crate::surface::proto::{ControlKind, ParamAddr};
use crate::surface::runtime::gesture::{Bounds, Gesture};

use super::{Runtime, box_to_screen, index, invert, motion, repeat};

impl Runtime {
    /// Moves whenever nodes and controls were added to [`Self::surface`]: a
    /// repeat's items are made when they are first shown. A host that keeps
    /// lists of its own over them looks here.
    #[must_use]
    pub fn tree_changes(&self) -> u64 {
        self.tree_changes
    }

    /// Whether node `id` is seen, or may be without anything more happening
    /// than time going by.
    fn about_to_show(&self, id: NodeId) -> bool {
        let mut at = Some(id);
        while let Some(id) = at {
            let Some(node) = self.surface.scene.node(id) else {
                return false;
            };
            if !node.visible && !self.index.driven.contains(&id) {
                return false;
            }
            if let Some((t, n)) = self.expansion.item_of(id)
                && !self.item_used(t, n)
            {
                return false;
            }
            if let Some(c) = self.surface.controls.get(&id) {
                let holds = c.show_if.as_ref().is_none_or(|cond| self.holds(cond));
                let up = match c.kind {
                    ControlKind::Popover { .. } => {
                        self.popover_target(id).is_some() || self.popover_origin(id).is_some()
                    }
                    ControlKind::Menu { .. } => self.ui.menus.iter().any(|m| m.node == id),
                    _ => true,
                };
                if !holds || !up {
                    return false;
                }
            }
            at = node.parent;
        }
        true
    }

    /// Make the items that are shown now and never were. `was`: values that
    /// were just replaced, for what is made to move from there.
    pub(super) fn fill_shown(&mut self, was: &BTreeMap<ParamAddr, f64>) {
        let empty = |t: &repeat::Template| !t.empty.is_empty();
        if !self.expansion.templates.values().any(empty) {
            return;
        }
        // One may hold what shows another.
        loop {
            let templates = self.expansion.templates.iter();
            let due: Vec<(NodeId, u32)> = templates
                .flat_map(|(id, t)| t.empty.iter().map(move |n| (*id, *n)))
                .filter(|(t, n)| {
                    self.item_used(*t, *n) && self.about_to_show(repeat::instance_id(*t, *n))
                })
                .collect();
            if due.is_empty() {
                return;
            }
            self.fill(&due, was);
        }
    }

    /// Make the items `other` has made, before its state is taken over.
    pub(super) fn fill_like(&mut self, other: &Self) {
        let made = |t: &NodeId, n: &u32| {
            let theirs = other.expansion.templates.get(t);
            theirs.is_some_and(|o| o.instances.contains_key(n) && !o.empty.contains(n))
        };
        let templates = self.expansion.templates.iter();
        let due: Vec<(NodeId, u32)> = templates
            .flat_map(|(id, t)| t.empty.iter().map(move |n| (*id, *n)))
            .filter(|(t, n)| made(t, n))
            .collect();
        self.fill(&due, &BTreeMap::new());
    }

    fn fill(&mut self, due: &[(NodeId, u32)], was: &BTreeMap<ParamAddr, f64>) {
        let mut new: HashSet<NodeId> = HashSet::new();
        let mut controls = Vec::new();
        for (template, n) in due {
            let root = repeat::instance_id(*template, *n);
            let made = repeat::fill(&mut self.surface, &mut self.expansion, *template, *n);
            // Laid out as the template is, from where the item stands.
            let off = match (self.all_boxes.get(&root), self.all_boxes.get(template)) {
                (Some(a), Some(b)) => Some((a.x - b.x, a.y - b.y)),
                _ => None,
            };
            for (id, of) in made {
                new.insert(id);
                if let (Some((dx, dy)), Some(b)) = (off, self.all_boxes.get(&of).copied()) {
                    let b = Bounds {
                        x: b.x + dx,
                        y: b.y + dy,
                        ..b
                    };
                    self.all_boxes.insert(id, b);
                }
                if let Some(c) = self.surface.controls.get(&id) {
                    self.gestures.insert(id, Gesture::of(c));
                    controls.push(id);
                }
            }
        }
        if new.is_empty() {
            return;
        }
        for id in controls {
            let Some(b) = self.all_boxes.get(&id).copied() else {
                continue;
            };
            self.boxes.insert(id, b);
            let t = box_to_screen(&self.surface.scene, id, &self.all_boxes);
            if let Some(inv) = t.and_then(|t| invert(&t)) {
                self.to_box.insert(id, inv);
            }
        }
        self.list();
        self.tree_changes += 1;
        if let Ok(mut a) = self.motion.lock() {
            a.swap(&self.surface.scene);
            a.rest(&new, &motion::Sampler::before(self, was));
        }
    }

    /// Note what the tree and its controls hold, for everything that asks.
    pub(super) fn list(&mut self) {
        let controls = &self.surface.controls;
        let with = |f: &dyn Fn(&crate::surface::proto::Control) -> bool| {
            let found = controls.iter().filter(|(_, c)| f(c));
            found.map(|(id, _)| *id).collect::<Vec<_>>()
        };
        self.presences = with(&|c| c.presence.is_some());
        self.peakers = with(&|c| c.peaks.is_some());
        self.drawers = with(&|c| c.draw.is_some());
        self.transitions = Self::transitions_of(controls.iter());
        self.eased = Self::eased_zooms(controls.iter());
        self.index = index::Index::of(&self.surface, &self.expansion);
    }
}
