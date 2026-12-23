//! The part of the tree that is seen: what a frame copies, drives and lays
//! out, and what a press looks through. A branch under a closed popover, an
//! unused item or a failing `show_if` is passed by at its root.

use std::collections::HashSet;

use crate::document::proto::{Node, NodeId, NodeKind, Op, Scene};
use crate::surface::proto::{Control, ControlKind};

use super::{Runtime, control_ops};

/// Put `ops` on the render copy; those for nodes it left out are dropped.
pub(super) fn put(scene: &mut Scene, ops: Vec<Op>) {
    for op in ops {
        let on = match &op {
            Op::Set { id, .. } => scene.nodes.contains_key(id),
            _ => true,
        };
        if on {
            let _ = scene.transact([op]);
        }
    }
}

impl Runtime {
    /// Whether everything under `id` is out of sight by its own condition:
    /// an unused item, a `show_if` that fails, a popover or menu that is not
    /// among `up`.
    fn shut(&self, id: NodeId, up: &dyn Fn(NodeId) -> bool) -> bool {
        if let Some((template, n)) = self.index.items.get(&id)
            && !self.item_used(*template, *n)
        {
            return true;
        }
        self.surface.controls.get(&id).is_some_and(|c| {
            c.show_if.as_ref().is_some_and(|cond| !self.holds(cond))
                || matches!(
                    c.kind,
                    ControlKind::Popover { .. } | ControlKind::Menu { .. }
                ) && !up(id)
        })
    }

    /// The topmost control under `root` that `take`s: children before what
    /// holds them, later ones first. Popovers and menus are passed by unless
    /// `floating` (then only those that are down).
    pub(super) fn topmost(
        &self,
        root: NodeId,
        floating: bool,
        take: &dyn Fn(NodeId, &Control) -> bool,
    ) -> Option<NodeId> {
        let node = self.surface.scene.node(root)?;
        let up = |id| floating && self.floating_origin(id).is_some();
        if !node.visible || self.shut(root, &up) {
            return None;
        }
        let below = node.children.iter().rev();
        below
            .copied()
            .find_map(|c| self.topmost(c, floating, take))
            .or_else(|| {
                let c = self.surface.controls.get(&root)?;
                take(root, c).then_some(root)
            })
    }

    /// The scene to draw at time `t` (ms): the design with every control's
    /// slots driven by its current state.
    ///
    /// What can't be seen is left out: the root of a hidden branch is there,
    /// hidden and with nothing in it.
    #[must_use]
    pub fn frame(&self, t: f64) -> Scene {
        self.frame_with(t, None, &[])
    }

    /// [`Self::frame`] for a host that draws one `page`, with the other pages
    /// left empty. `keep`: nodes the host may show itself, whose branches are
    /// there even when they are hidden.
    #[must_use]
    pub fn frame_page(&self, t: f64, page: NodeId, keep: &[NodeId]) -> Scene {
        self.frame_with(t, Some(page), keep)
    }

    fn frame_with(&self, t: f64, page: Option<NodeId>, keep: &[NodeId]) -> Scene {
        self.set_now(t);
        let up = self.popover_layers();
        let (mut scene, mut driven) = self.shown(page, keep, &up);
        // One that drives a node elsewhere does so when it is hidden itself.
        let reaching = self.index.reaching.iter();
        driven.extend(reaching.filter(|id| !scene.nodes.contains_key(id) && self.drawn(**id)));
        // In the order of the ids: of two on one node the last one wins.
        driven.sort_unstable();
        driven.dedup();
        for id in driven {
            let Some(control) = self.surface.controls.get(&id) else {
                continue;
            };
            let state = self.state(id, control, t);
            put(
                &mut scene,
                control_ops(&self.surface.scene, id, control, &state),
            );
        }
        self.animate(&mut scene, t);
        self.frame_ui(&mut scene, up);
        scene
    }

    /// A copy of what is seen of the design, and the controls in it.
    fn shown(&self, page: Option<NodeId>, keep: &[NodeId], up: &[NodeId]) -> (Scene, Vec<NodeId>) {
        let full = &self.surface.scene;
        // Open menus are drawn on top wherever they were put.
        let mut open: HashSet<NodeId> = HashSet::new();
        for m in &self.ui.menus {
            let mut at = Some(m.node);
            while let Some(id) = at.filter(|id| open.insert(*id)) {
                at = full.node(id).and_then(|n| n.parent);
            }
        }
        let is_up = |id| up.contains(&id) || self.ui.menus.iter().any(|m| m.node == id);
        let mut nodes: Vec<(NodeId, Node)> = Vec::new();
        let mut controls = Vec::new();
        let mut stack = vec![full.root];
        while let Some(id) = stack.pop() {
            let Some(node) = full.node(id) else { continue };
            let mut copy = node.clone();
            let shut = self.shut(id, &is_up);
            copy.visible &= !shut;
            let other = matches!(node.kind, NodeKind::Page) && page.is_some_and(|p| p != id);
            let dark = shut || !node.visible && !self.index.driven.contains(&id) || other;
            // What an instance draws may be anywhere: then it is all there.
            let held = self.index.instances || open.contains(&id) || keep.contains(&id);
            if dark && !held {
                copy.children = Vec::new();
            } else {
                if self.surface.controls.contains_key(&id) {
                    controls.push(id);
                }
                stack.extend(node.children.iter().rev());
            }
            nodes.push((id, copy));
        }
        let scene = Scene {
            root: full.root,
            nodes: nodes.into_iter().collect(),
            assets: full.assets.clone(),
            variables: full.variables.clone(),
        };
        (scene, controls)
    }
}
