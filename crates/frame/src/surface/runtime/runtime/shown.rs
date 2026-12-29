//! The part of the tree that is seen: what a frame copies, drives and lays
//! out, and what a press looks through. A branch under a closed popover, an
//! unused item or a failing `show_if` is passed by at its root.

use std::collections::HashSet;
use std::ops::Deref;
use std::sync::Mutex;

use crate::document::proto::{Node, NodeId, NodeKind, Op, Scene};
use crate::surface::proto::{Control, ControlKind};

use super::Runtime;
use crate::surface::runtime::visual::{ControlState, control_ops, sweep_ops};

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

/// The way to a few nodes of a page: what is copied and driven to draw them
/// again and again while the rest stands still ([`Runtime::draw_part`]).
#[derive(Debug, Default)]
pub struct Part {
    /// The nodes, all they hold and all that holds them.
    near: HashSet<NodeId>,
    /// The controls with a say in how those look, in the order of the ids.
    drivers: Vec<NodeId>,
    kept: Mutex<Option<Drawn>>,
}

impl Part {
    /// Give a painted frame back, for the next to go on from.
    pub fn keep(&self, drawn: Drawn) {
        if let Ok(mut kept) = self.kept.lock() {
            *kept = Some(drawn);
        }
    }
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

    /// What `control` shows in `state`, on those of its nodes in the frame.
    fn show(&mut self, full: &Scene, id: NodeId, control: &Control, state: &ControlState) {
        let drawn = |id| self.scene.nodes.contains_key(&id);
        self.put(control_ops(full, id, control, state, &drawn));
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
            self.put_away(id, c)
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

    /// The part of the design `nodes` are in. Good until the tree changes.
    #[must_use]
    pub fn part(&self, nodes: &HashSet<NodeId>) -> Part {
        let full = &self.surface.scene;
        let mut near = nodes.clone();
        for id in nodes {
            near.extend(full.walk(*id));
            let mut at = full.node(*id).and_then(|n| n.parent);
            while let Some(id) = at.filter(|id| near.insert(*id)) {
                at = full.node(id).and_then(|n| n.parent);
            }
        }
        // Where a frame lays its children out, a node's place is up to all
        // of them.
        let holds = |id: &NodeId| full.node(*id).filter(|n| n.layout.is_some());
        let places: Vec<NodeId> = near
            .iter()
            .filter_map(holds)
            .flat_map(|n| n.children.clone())
            .collect();
        near.extend(places);
        let drives = |id: &NodeId, c: &Control| {
            near.contains(id) || c.slots.iter().any(|s| near.contains(&NodeId(s.node)))
        };
        let mut drivers: Vec<NodeId> = (self.surface.controls.iter())
            .filter(|(id, c)| drives(id, c))
            .map(|(id, _)| *id)
            .collect();
        drivers.sort_unstable();
        Part {
            near,
            drivers,
            kept: Mutex::default(),
        }
    }

    /// [`Self::draw`], of `part` of the page only: its nodes come out as they
    /// do there, and of the rest there is no more than they lie in. Hand it
    /// to [`Part::keep`] once it is painted.
    #[must_use]
    pub fn draw_part(&self, part: &Part, t: f64, page: NodeId) -> Drawn {
        let up = self.popover_layers();
        // Panels are drawn elsewhere than they are, and an instance draws
        // what may be anywhere: then all of it is looked at.
        if self.index.instances || up.iter().any(|id| part.near.contains(id)) {
            return self.drive(None, t, Some(page), &[]);
        }
        self.set_now(t);
        let full = &self.surface.scene;
        let seen = self.seen_of(part, page);
        let kept = part.kept.lock().ok().and_then(|mut k| k.take());
        let kept = kept.and_then(|k| k.restored(full, self.tree_changes, &seen));
        let mut scene = kept.unwrap_or_else(|| self.copy(seen));
        let mut sweeps = Vec::new();
        for id in &part.drivers {
            let Some(control) = self.surface.controls.get(id) else {
                continue;
            };
            // One in the part drives while it is seen; one elsewhere, while
            // it is drawn there.
            let drives = match part.near.contains(id) {
                true => scene.nodes.contains_key(id),
                false => self.drawn(*id),
            };
            if drives {
                let state = self.state(*id, control, t);
                scene.show(full, *id, control, &state);
                if control.arc_sweeps {
                    sweeps.push((control, state));
                }
            }
        }
        for (control, state) in sweeps {
            let ops = sweep_ops(&scene.scene, control, &state);
            scene.put(ops);
        }
        self.animate(&mut scene, t);
        scene
    }

    /// What is seen of `part`. Where a frame lays its children out, those
    /// not in the part are there with nothing in them, to keep their places.
    fn seen_of(&self, part: &Part, page: NodeId) -> Vec<Seen> {
        let full = &self.surface.scene;
        let mut seen = Vec::new();
        let mut stack = vec![full.root];
        while let Some(id) = stack.pop() {
            let Some(node) = full.node(id) else { continue };
            let shut = self.shut(id, &|_| false);
            let other = matches!(node.kind, NodeKind::Page) && page != id;
            let away = !part.near.contains(&id);
            let hidden = !node.visible && !self.index.driven.contains(&id);
            let dark = shut || hidden || other || away;
            if !dark {
                let laid_out = node.layout.is_some();
                let children = node.children.iter().rev().copied();
                stack.extend(children.filter(|c| laid_out || part.near.contains(c)));
            }
            seen.push(Seen {
                id,
                visible: node.visible && !shut,
                dark,
            });
        }
        seen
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
        // Laid once every control has had its say about the colours.
        let mut sweeps = Vec::new();
        for id in driven {
            let Some(control) = self.surface.controls.get(&id) else {
                continue;
            };
            let state = self.state(id, control, t);
            scene.show(full, id, control, &state);
            if control.arc_sweeps {
                sweeps.push((control, state));
            }
        }
        for (control, state) in sweeps {
            let ops = sweep_ops(&scene.scene, control, &state);
            scene.put(ops);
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
