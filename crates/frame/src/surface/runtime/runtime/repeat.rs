//! Dynamic collections: `Repeat` templates drawn once per item, and
//! context subtrees (a popover, a menu) rebound to one item at a time.
//!
//! A template subtree is cloned per index with ids derived from the
//! template's (`uuid v5`), so the same item keeps the same node ids across
//! rebuilds and live reloads; `{n}` resolves in every clone's addresses,
//! names and text; slot, anchor and menu references to template nodes are
//! remapped to the clone's.
//!
//! When a runtime is built only each item's root is made: it keeps the
//! item's place in the layout. What is in it follows when it is first shown
//! ([`fill`]) — a face may have fifty items of which one is ever open. Items
//! that take in what a feed sends are whole from the start: they have to
//! have heard it when they are shown.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::document::proto::{Node, NodeId, NodeKind};
use crate::surface::proto::{
    Assign, Condition, Control, ControlKind, ParamAddr, Source, Uses, substitute,
};
use uuid::Uuid;

use super::Surface;

/// A clone's id: stable per (template node, index).
#[must_use]
pub fn instance_id(template: NodeId, n: u32) -> NodeId {
    NodeId(Uuid::new_v5(&template.0, &n.to_be_bytes()))
}

/// One repeat template.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub first: u32,
    pub count: u32,
    /// Templated (`{n}`) address of the item's `used` flag.
    pub used: Option<ParamAddr>,
    /// Or what its values say of it, with what makes it so.
    pub uses: Option<Uses>,
    /// When each item is there: any of these holds.
    whens: BTreeMap<u32, Vec<Condition>>,
    /// Instance roots, by index.
    pub instances: BTreeMap<u32, NodeId>,
    /// The template's nodes, itself first, and their controls as authored.
    nodes: Vec<NodeId>,
    pub(super) controls: BTreeMap<NodeId, Control>,
    /// Items with nothing in them yet.
    pub(super) empty: BTreeSet<u32>,
    /// It holds a handle.
    pub(super) handles: bool,
}

impl Template {
    /// The `used` address of item `n`.
    #[must_use]
    pub fn used_addr(&self, n: u32) -> Option<ParamAddr> {
        self.used
            .as_ref()
            .map(|u| ParamAddr::new(substitute(&u.0, n)))
    }

    /// Whether its items can be unused at all.
    #[must_use]
    pub fn conditional(&self) -> bool {
        self.used.is_some() || self.uses.is_some()
    }

    /// Whether item `n` is there; `holds` tests a condition.
    pub(super) fn is_used(&self, n: u32, holds: impl Fn(&Condition) -> bool) -> bool {
        match self.whens.get(&n) {
            Some(any) => any.iter().any(holds) != self.uses.as_ref().is_some_and(|u| u.none),
            None => !self.conditional(),
        }
    }

    /// What takes item `n` away.
    pub(super) fn clear(&self, n: u32) -> Vec<Assign> {
        let own = |a: &Assign| Assign {
            addr: ParamAddr::new(substitute(&a.addr.0, n)),
            value: a.value,
        };
        let uses = self.uses.iter().flat_map(|u| &u.clear).map(own);
        let used = self.used_addr(n).map(|addr| Assign { addr, value: 0.0 });
        uses.chain(used).collect()
    }

    /// The prefix every param of item `n` shares (`eq/b3_`): the `used`
    /// address (or the first of its conditions') up to its index and the
    /// separator after it.
    #[must_use]
    pub fn family_prefix(&self, n: u32) -> Option<String> {
        let first = |u: &Uses| u.when.first().map(|c| c.addr.clone());
        let used = self.used.clone();
        let used = used.or_else(|| self.uses.as_ref().and_then(first))?.0;
        let at = used.find(crate::surface::proto::INDEX)? + crate::surface::proto::INDEX.len();
        let sep = used[at..]
            .chars()
            .next()
            .filter(|c| matches!(c, '_' | '/' | '.' | '-'))
            .map_or(0, char::len_utf8);
        Some(substitute(&used[..at + sep], n))
    }
}

/// A subtree whose controls follow one item at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Context {
    /// The repeat template it follows.
    pub repeat: NodeId,
    /// Its controls as authored (templated).
    pub controls: BTreeMap<NodeId, Control>,
    /// Its text nodes' templated characters.
    pub texts: BTreeMap<NodeId, String>,
    /// The item it is bound to now.
    pub bound: Option<u32>,
}

/// What expansion made.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Expansion {
    pub templates: BTreeMap<NodeId, Template>,
    /// Every node of an instance → (instance root, template, index).
    pub owner: HashMap<NodeId, (NodeId, NodeId, u32)>,
    /// Nodes of templates themselves (never drawn, never hit).
    pub template_nodes: HashSet<NodeId>,
    /// Context roots (popovers and menus with a `context`).
    pub contexts: BTreeMap<NodeId, Context>,
}

impl Expansion {
    /// The item (template, index) a node belongs to.
    #[must_use]
    pub fn item_of(&self, id: NodeId) -> Option<(NodeId, u32)> {
        self.owner.get(&id).map(|(_, t, n)| (*t, *n))
    }

    /// The instance of `template` for index `n`, mapped from a node of the
    /// template (`None` = not a template node).
    #[must_use]
    pub fn map_node(&self, template_node: NodeId, n: u32) -> NodeId {
        instance_id(template_node, n)
    }
}

/// A control's JSON with every node id that is `inside` a template turned
/// into item `n`'s.
fn point_at(json: &str, n: u32, inside: impl Fn(&NodeId) -> bool) -> String {
    let own = |s: &str| {
        let id = (s.len() == 36).then(|| Uuid::try_parse(s).ok()).flatten()?;
        inside(&NodeId(id)).then(|| instance_id(NodeId(id), n).0.to_string())
    };
    let mut out = String::with_capacity(json.len());
    for (i, part) in json.split('"').enumerate() {
        if i > 0 {
            out.push('"');
        }
        match own(part) {
            Some(id) => out.push_str(&id),
            None => out.push_str(part),
        }
    }
    out
}

impl Template {
    /// Item `n`'s copy of template node `id`, and its control. `inside`: the
    /// template's nodes.
    fn copy(
        &self,
        surface: &Surface,
        inside: &HashSet<NodeId>,
        id: NodeId,
        n: u32,
    ) -> Option<(Node, Option<Control>)> {
        let src = surface.scene.node(id)?;
        let mut node: Node = src.clone();
        node.id = instance_id(id, n);
        node.parent = src.parent.map(|p| instance_id(p, n));
        node.children = src.children.iter().map(|c| instance_id(*c, n)).collect();
        node.name = substitute(&src.name, n);
        if !src.motion.is_empty()
            && let Ok(json) = serde_json::to_string(&src.motion)
            && let Ok(own) = serde_json::from_str(&substitute(&json, n))
        {
            node.motion = own;
        }
        if let NodeKind::Text(t) = &mut node.kind {
            t.characters = substitute(&t.characters, n);
            for r in &mut t.runs {
                r.text = substitute(&r.text, n);
            }
        }
        let control = self
            .controls
            .get(&id)
            .map(|c| c.instantiate(n, |json| point_at(&json, n, |id| inside.contains(id))));
        node.control.clone_from(&control);
        Some((node, control))
    }
}

/// Whether a template's node takes in what a feed sends while it is hidden.
fn listens(surface: &Surface, control: Option<&Control>, id: NodeId) -> bool {
    let shaded = |n: &Node| n.shader.as_ref().is_some_and(|s| !s.inputs.is_empty());
    surface.scene.node(id).is_some_and(shaded)
        || control.is_some_and(|c| {
            matches!(
                c.binding.as_ref().map(|b| &b.source),
                Some(Source::Stream { .. })
            ) || c.select.is_some()
                || c.peaks.is_some()
                || c.curve_inputs().any(|i| i.source.feed().is_some())
                || c.moved.as_ref().is_some_and(|m| m.now.is_some())
        })
}

/// Whether a motion outside of `nodes` reads one of theirs by name.
fn heard_outside(surface: &Surface, nodes: &[NodeId]) -> bool {
    let of = |id: &NodeId| surface.scene.node(*id).into_iter().flat_map(|n| &n.motion);
    let names: Vec<String> = nodes
        .iter()
        .flat_map(of)
        .filter_map(|m| Some(format!("motion({}", m.name.as_ref()?)))
        .collect();
    if names.is_empty() {
        return false;
    }
    let inside: HashSet<&NodeId> = nodes.iter().collect();
    let outside = surface.scene.nodes.values();
    outside
        .filter(|n| !n.motion.is_empty() && !inside.contains(&n.id))
        .filter_map(|n| serde_json::to_string(&n.motion).ok())
        .any(|json| names.iter().any(|name| json.contains(name.as_str())))
}

/// Make what is in item `n` of `template`: the nodes made, with the template
/// node each is a copy of. Nothing the second time.
pub(super) fn fill(
    surface: &mut Surface,
    ex: &mut Expansion,
    template: NodeId,
    n: u32,
) -> Vec<(NodeId, NodeId)> {
    let Some(t) = ex.templates.get_mut(&template) else {
        return Vec::new();
    };
    if !t.empty.remove(&n) {
        return Vec::new();
    }
    let root = instance_id(template, n);
    let inside: HashSet<NodeId> = t.nodes.iter().copied().collect();
    let mut made = Vec::with_capacity(t.nodes.len());
    for id in &t.nodes {
        if *id == template {
            let children = surface.scene.node(*id).map(|s| &s.children);
            let children: Vec<NodeId> = children
                .into_iter()
                .flatten()
                .map(|c| instance_id(*c, n))
                .collect();
            if let Some(node) = surface.scene.nodes.get_mut(&root) {
                node.children = children;
            }
            continue;
        }
        let Some((node, control)) = t.copy(surface, &inside, *id, n) else {
            continue;
        };
        made.push((node.id, *id));
        ex.owner.insert(node.id, (root, template, n));
        surface.controls.extend(control.map(|c| (node.id, c)));
        surface.scene.nodes.insert(node.id, node);
    }
    made
}

/// Expand every `Repeat` in `surface`; returns the expanded surface and
/// what was made.
#[must_use]
pub fn expand(mut surface: Surface) -> (Surface, Expansion) {
    let mut ex = Expansion::default();
    let order = surface.scene.walk(surface.scene.root);
    let repeats: Vec<(NodeId, u32, u32, Option<ParamAddr>)> = order
        .iter()
        .filter_map(|id| match surface.controls.get(id).map(|c| &c.kind) {
            Some(ControlKind::Repeat { first, count, used }) => {
                Some((*id, *first, *count, used.clone()))
            }
            _ => None,
        })
        .collect();
    for (root, first, count, used) in repeats {
        // Nested templates expand with their outer one only.
        if ex.template_nodes.contains(&root) {
            continue;
        }
        let nodes = surface.scene.walk(root);
        ex.template_nodes.extend(nodes.iter().copied());
        let parent = surface.scene.node(root).and_then(|n| n.parent);
        let uses = surface.controls.get(&root).and_then(|c| c.uses.clone());
        // The template stays in the tree, hidden and inert.
        let mut controls = BTreeMap::new();
        for id in &nodes {
            if let Some(c) = surface.controls.remove(id)
                && !matches!(c.kind, ControlKind::Repeat { .. })
            {
                controls.insert(*id, c);
            }
        }
        // In a row or column a hidden template has no box to go by.
        let flows = parent
            .and_then(|p| surface.scene.node(p))
            .is_some_and(|p| p.layout.is_some());
        let whole = flows
            || nodes
                .iter()
                .any(|id| listens(&surface, controls.get(id), *id))
            || heard_outside(&surface, &nodes);
        let mut template = Template {
            first,
            count,
            used,
            uses,
            whens: BTreeMap::new(),
            instances: BTreeMap::new(),
            handles: controls
                .values()
                .any(|c| matches!(c.kind, ControlKind::Handle { .. })),
            nodes,
            controls,
            empty: BTreeSet::new(),
        };
        if template.conditional() {
            for n in first..first.saturating_add(count) {
                let own = |c: &Condition| Condition {
                    addr: ParamAddr::new(substitute(&c.addr.0, n)),
                    any_of: if c.place {
                        vec![f64::from(n - first)]
                    } else {
                        c.any_of.clone()
                    },
                    ..c.clone()
                };
                let on = template.used_addr(n).map(|a| Condition::on(a.0));
                let when = template.uses.iter().flat_map(|u| &u.when).map(own);
                let when = on.into_iter().chain(when).collect();
                template.whens.insert(n, when);
            }
        }
        let mut at = parent
            .and_then(|p| surface.scene.node(p))
            .and_then(|p| p.children.iter().position(|c| *c == root))
            .map_or(usize::MAX, |i| i + 1);
        let inside: HashSet<NodeId> = template.nodes.iter().copied().collect();
        for n in first..first.saturating_add(count) {
            let inst_root = instance_id(root, n);
            let made = template.copy(&surface, &inside, root, n);
            if let Some((mut node, control)) = made {
                node.children = Vec::new();
                node.parent = parent;
                ex.owner.insert(node.id, (inst_root, root, n));
                surface.controls.extend(control.map(|c| (node.id, c)));
                surface.scene.nodes.insert(node.id, node);
            }
            if let Some(p) = parent.and_then(|p| surface.scene.nodes.get_mut(&p)) {
                let i = at.min(p.children.len());
                p.children.insert(i, inst_root);
                at = i + 1;
            }
            template.instances.insert(n, inst_root);
        }
        if let Some(n) = surface.scene.node_mut(root) {
            n.visible = false;
        }
        template.empty = template.instances.keys().copied().collect();
        ex.templates.insert(root, template);
        if whole {
            for n in first..first.saturating_add(count) {
                fill(&mut surface, &mut ex, root, n);
            }
        }
    }

    // Contexts: one subtree, rebound to the active item.
    let roots: Vec<(NodeId, NodeId)> = surface
        .controls
        .iter()
        .filter_map(|(id, c)| match &c.kind {
            ControlKind::Popover {
                context: Some(r), ..
            }
            | ControlKind::Menu {
                context: Some(r), ..
            } => Some((*id, NodeId(*r))),
            _ => None,
        })
        .collect();
    for (root, repeat) in roots {
        let mut ctx = Context {
            repeat,
            controls: BTreeMap::new(),
            texts: BTreeMap::new(),
            bound: None,
        };
        for id in surface.scene.walk(root) {
            if let Some(c) = surface.controls.get(&id) {
                ctx.controls.insert(id, c.clone());
            }
            if let Some(t) = surface.scene.node(id).and_then(Node::text)
                && crate::surface::proto::is_templated(&t.characters)
            {
                ctx.texts.insert(id, t.characters.clone());
            }
        }
        ex.contexts.insert(root, ctx);
    }
    let firsts: Vec<(NodeId, u32)> = ex
        .contexts
        .iter()
        .map(|(root, c)| (*root, ex.templates.get(&c.repeat).map_or(1, |t| t.first)))
        .collect();
    for (root, n) in firsts {
        bind_context(&mut surface, &mut ex, root, n);
    }
    (surface, ex)
}

/// Bind context `root` to item `n`: its controls resolve `{n}` (and point
/// at item `n`'s instance of any template node they name).
pub fn bind_context(surface: &mut Surface, ex: &mut Expansion, root: NodeId, n: u32) -> bool {
    let Some(ctx) = ex.contexts.get_mut(&root) else {
        return false;
    };
    if ctx.bound == Some(n) {
        return false;
    }
    ctx.bound = Some(n);
    let (templates, owner) = (&ex.template_nodes, &ex.owner);
    let inside = |id: &NodeId| templates.contains(id) && !owner.contains_key(id);
    for (id, c) in &ctx.controls {
        let bound = c.instantiate(n, |json| point_at(&json, n, inside));
        surface.controls.insert(*id, bound);
    }
    true
}
