//! What a running surface looks up all the time, found once: a large face
//! has thousands of nodes, and hardly any of them on the screen.

use std::collections::{HashMap, HashSet};

use crate::document::proto::{NodeId, NodeKind, Scene};
use crate::surface::proto::{
    ActionInfo, Binding, Catalog, Control, ControlKind, EntryId, ParamAddr, ParamInfo, Source,
    StreamInfo,
};

use super::Surface;
use super::repeat::Expansion;

/// A catalog whose entries are found by name without going through it.
#[derive(Debug)]
pub(super) struct Listed {
    catalog: Catalog,
    params: HashMap<ParamAddr, usize>,
    streams: HashMap<EntryId, usize>,
}

impl Listed {
    pub(super) fn new(catalog: Catalog) -> Self {
        // Of two entries with one name the first counts, as in the catalog.
        let mut params = HashMap::with_capacity(catalog.params.len());
        for (i, p) in catalog.params.iter().enumerate() {
            params.entry(p.addr.clone()).or_insert(i);
        }
        let mut streams = HashMap::new();
        for (i, s) in catalog.streams.iter().enumerate() {
            streams.entry(s.id.clone()).or_insert(i);
        }
        Self {
            catalog,
            params,
            streams,
        }
    }

    pub(super) fn param(&self, addr: &ParamAddr) -> Option<&ParamInfo> {
        self.catalog.params.get(*self.params.get(addr)?)
    }

    pub(super) fn stream(&self, id: &EntryId) -> Option<&StreamInfo> {
        self.catalog.streams.get(*self.streams.get(id)?)
    }

    pub(super) fn action(&self, id: &EntryId) -> Option<&ActionInfo> {
        self.catalog.action(id)
    }

    pub(super) fn whole(&self) -> &Catalog {
        &self.catalog
    }
}

/// Lists over a surface's tree and controls. Good until either changes.
#[derive(Debug, Default)]
pub(super) struct Index {
    /// Every popover, in document order.
    pub(super) popovers: Vec<NodeId>,
    /// Instance roots of repeats that have a condition to be there.
    pub(super) items: HashMap<NodeId, (NodeId, u32)>,
    /// Nodes a control may show that were drawn hidden.
    pub(super) driven: HashSet<NodeId>,
    /// Controls that drive nodes outside their own subtree.
    pub(super) reaching: Vec<NodeId>,
    /// Nodes that are a handle or hold one.
    pub(super) handled: HashSet<NodeId>,
    /// Handles that hold controls, and the controls they hold.
    pub(super) carriers: HashSet<NodeId>,
    pub(super) carried: HashSet<NodeId>,
    /// A control may be drawn elsewhere than it is laid out.
    pub(super) movers: bool,
    /// Some node draws another part of the document.
    pub(super) instances: bool,
    /// Nodes with a shader, and `Curve` controls.
    pub(super) shaders: Vec<NodeId>,
    pub(super) curves: Vec<NodeId>,
    /// The controls that keep what a stream sent (meters, histories).
    fed: HashMap<EntryId, Vec<NodeId>>,
}

/// The streams whose frames a control keeps.
fn keeps(c: &Control) -> impl Iterator<Item = &EntryId> {
    let bound = match &c.binding {
        Some(Binding {
            source: Source::Stream { id, .. },
            ..
        }) => Some(id),
        _ => None,
    };
    let taps = c.select.iter().flat_map(|s| s.taps.iter().flatten());
    bound.into_iter().chain(taps.map(|t| &t.stream))
}

impl Index {
    pub(super) fn of(surface: &Surface, expansion: &Expansion) -> Self {
        let scene = &surface.scene;
        let mut out = Self::default();
        for (template, t) in &expansion.templates {
            if t.conditional() {
                let items = t.instances.iter();
                out.items
                    .extend(items.map(|(n, root)| (*root, (*template, *n))));
            }
            // An item with nothing in it yet has its handle all the same.
            if t.handles {
                for root in t.instances.values() {
                    out.handle(scene, *root);
                }
            }
        }
        for id in scene.walk(scene.root) {
            if let Some(n) = scene.node(id) {
                out.movers |= n.motion.iter().any(|m| m.target.places());
                if n.shader.is_some() {
                    out.shaders.push(id);
                }
                out.instances |= matches!(n.kind, NodeKind::Instance { .. });
            }
            let Some(c) = surface.controls.get(&id) else {
                continue;
            };
            match &c.kind {
                ControlKind::Popover { .. } => out.popovers.push(id),
                ControlKind::Curve { .. } => out.curves.push(id),
                ControlKind::Handle { .. } => out.handle(scene, id),
                _ => {}
            }
        }
        for (id, c) in &surface.controls {
            let mut at = scene.node(*id).and_then(|n| n.parent);
            while let Some(n) = at {
                let holds = surface.controls.get(&n);
                if c.kind.is_input()
                    && holds.is_some_and(|c| matches!(c.kind, ControlKind::Handle { .. }))
                {
                    out.carriers.insert(n);
                    out.carried.insert(*id);
                }
                at = scene.node(n).and_then(|n| n.parent);
            }
            let mut reaches = false;
            for s in &c.slots {
                let node = NodeId(s.node);
                if !expansion.template_nodes.contains(&node) {
                    out.driven.insert(node);
                }
                let mut at = Some(node);
                while let Some(n) = at.filter(|n| n != id) {
                    at = scene.node(n).and_then(|n| n.parent);
                }
                reaches |= at.is_none();
            }
            if reaches {
                out.reaching.push(*id);
            }
            for stream in keeps(c) {
                let ids = out.fed.entry(stream.clone()).or_default();
                if ids.last() != Some(id) {
                    ids.push(*id);
                }
            }
        }
        out.movers |= !out.carriers.is_empty();
        out
    }

    fn handle(&mut self, scene: &Scene, id: NodeId) {
        let mut at = Some(id);
        while let Some(n) = at.filter(|n| self.handled.insert(*n)) {
            at = scene.node(n).and_then(|n| n.parent);
        }
    }

    /// The controls that keep what `stream` sends.
    pub(super) fn fed(&self, stream: &EntryId) -> &[NodeId] {
        self.fed.get(stream).map_or(&[], Vec::as_slice)
    }
}
