//! The part of the tree that is seen: what a frame copies, drives and lays
//! out, and what a press looks through. A branch under a closed popover, an
//! unused item or a failing `show_if` is passed by at its root.

use std::collections::HashSet;
use std::ops::Deref;

use crate::document::proto::{Node, NodeId, NodeKind, Op, Scene};
use crate::surface::proto::{Control, ControlKind};

use super::{Runtime, control_ops};

/// A frame's copy of what is seen, with the controls, motions and floating
/// panels put on it. Given back ([`Runtime::keep`]), the next frame takes it
/// up and puts right only what this one changed.
#[derive(Debug)]
pub struct Drawn {
    scene: Scene,
    /// The nodes that are not as designed any more.
    touched: Vec<NodeId>,
    /// What it holds of the design, in document order.
    seen: Vec<Seen>,
    /// The runtime's tree when it was copied; `None` once it can't be put
    /// right any more.
    tree: Option<u64>,
}

/// One node of a frame, as copied.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen {
    id: NodeId,
    visible: bool,
    /// Without its children.
    dark: bool,
}

impl Seen {
    fn copy(self, full: &Scene) -> Option<Node> {
        let mut node = full.node(self.id)?.clone();
        node.visible = self.visible;
        if self.dark {
            node.children = Vec::new();
        }
        Some(node)
    }
}

impl Deref for Drawn {
    type Target = Scene;
    fn deref(&self) -> &Scene {
        &self.scene
    }
}

impl Drawn {
    #[must_use]
    pub fn into_scene(self) -> Scene {
        self.scene
    }

    /// A node to change, for a host with something of its own to say.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        let node = self.scene.node_mut(id)?;
        self.touched.push(id);
        Some(node)
    }

    /// All of `ops`, or none if one doesn't fit.
    pub(super) fn transact(&mut self, ops: impl IntoIterator<Item = Op>) {
        let ops: Vec<Op> = ops.into_iter().collect();
        for op in &ops {
            match op {
                Op::Set { id, .. } => self.touched.push(*id),
                Op::Move { id, parent, .. } => {
                    let from = self.scene.node(*id).and_then(|n| n.parent);
                    self.touched.extend([*id, *parent].into_iter().chain(from));
                }
                _ => self.tree = None,
            }
        }
        let _ = self.scene.transact(ops);
    }

    /// Those of `ops` whose nodes are in the frame.
    pub(super) fn put(&mut self, ops: Vec<Op>) {
        for op in ops {
            let on = match &op {
                Op::Set { id, .. } => self.scene.nodes.contains_key(id),
                _ => true,
            };
            if on {
                self.transact([op]);
            }
        }
    }

    pub(super) fn parts(&mut self) -> (&mut Scene, &mut Vec<NodeId>) {
        (&mut self.scene, &mut self.touched)
    }

    /// Back to the design, if it holds the same part of the same tree.
    fn restored(mut self, full: &Scene, tree: u64, seen: &[Seen]) -> Option<Self> {
        if self.tree != Some(tree) || self.seen != seen {
            return None;
        }
        let touched: HashSet<NodeId> = self.touched.drain(..).collect();
        for s in seen.iter().filter(|s| touched.contains(&s.id)) {
            *self.scene.nodes.get_mut(&s.id)? = s.copy(full)?;
        }
        Some(self)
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
        self.drive(None, t, None, &[]).scene
    }

    /// [`Self::frame`] for a host that draws one `page`, frame after frame,
    /// with the other pages left empty. `keep`: nodes the host may show
    /// itself, whose branches are there even when they are hidden. Hand it to
    /// [`Self::keep`] once it is painted.
    #[must_use]
    pub fn draw(&self, t: f64, page: NodeId, keep: &[NodeId]) -> Drawn {
        let kept = self.kept.lock().ok().and_then(|mut k| k.take());
        self.drive(kept, t, Some(page), keep)
    }

    /// Give a painted frame back, for the next [`Self::draw`] to go on from.
    pub fn keep(&self, drawn: Drawn) {
        if let Ok(mut kept) = self.kept.lock() {
            *kept = Some(drawn);
        }
    }

    fn drive(&self, kept: Option<Drawn>, t: f64, page: Option<NodeId>, keep: &[NodeId]) -> Drawn {
        self.set_now(t);
        let up = self.popover_layers();
        let (seen, mut driven) = self.seen(page, keep, &up);
        let full = &self.surface.scene;
        let kept = kept.and_then(|k| k.restored(full, self.tree_changes, &seen));
        let mut scene = kept.unwrap_or_else(|| self.copy(seen));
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
            scene.put(control_ops(full, id, control, &state));
        }
        self.animate(&mut scene, t);
        self.frame_ui(&mut scene, up);
        scene
    }

    fn copy(&self, seen: Vec<Seen>) -> Drawn {
        let full = &self.surface.scene;
        let nodes = seen.iter().filter_map(|s| Some((s.id, s.copy(full)?)));
        Drawn {
            scene: Scene {
                root: full.root,
                nodes: nodes.collect(),
                assets: full.assets.clone(),
                variables: full.variables.clone(),
            },
            touched: Vec::new(),
            seen,
            tree: Some(self.tree_changes),
        }
    }

    /// What is seen of the design, and the controls in it.
    fn seen(
        &self,
        page: Option<NodeId>,
        keep: &[NodeId],
        up: &[NodeId],
    ) -> (Vec<Seen>, Vec<NodeId>) {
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
        let mut seen: Vec<Seen> = Vec::new();
        let mut controls = Vec::new();
        let mut stack = vec![full.root];
        while let Some(id) = stack.pop() {
            let Some(node) = full.node(id) else { continue };
            let shut = self.shut(id, &is_up);
            let other = matches!(node.kind, NodeKind::Page) && page.is_some_and(|p| p != id);
            let dark = shut || !node.visible && !self.index.driven.contains(&id) || other;
            // What an instance draws may be anywhere: then it is all there.
            let held = self.index.instances || open.contains(&id) || keep.contains(&id);
            let dark = dark && !held;
            if !dark {
                if self.surface.controls.contains_key(&id) {
                    controls.push(id);
                }
                stack.extend(node.children.iter().rev());
            }
            seen.push(Seen {
                id,
                visible: node.visible && !shut,
                dark,
            });
        }
        (seen, controls)
    }
}
