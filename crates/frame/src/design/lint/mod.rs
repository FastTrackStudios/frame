//! Surface lint.
//!
//! Checks a scene (design + controls) against an engine catalog and returns
//! [`Issue`]s phrased so a model can fix them without further context:
//! which node, what's wrong, and what to do. The AI design loop is
//! *write → lint → fix* until clean.
//!
//! | rule | severity | checks |
//! |---|---|---|
//! | `binding` | error | control unbound, bound to an unknown address, or to the wrong kind of source (a plot bound to a missing feed or a param; a curve input or handle axis bound to a missing param) |
//! | `curve-input` | error | a curve lacks an input its provider needs (`comp.transfer` without `threshold`) |
//! | `curve-provider` | warning | a curve names a provider frame doesn't ship (only an engine that registers it draws it) |
//! | `handle-area` | error | a handle's parent (the area it moves in) has no size |
//! | `slot-dangling` | error | a slot names a node that isn't in the control's subtree |
//! | `slot-missing` | error | a control lacks the slots its kind needs to show its value |
//! | `midi-duplicate` | error | two controls listen to the same MIDI message |
//! | `overlap` | error | two input controls overlap (ambiguous touches); a declared concentric pair — one control nested in the other's node and box — is fine |
//! | `touch-target` | warning | an input control smaller than the minimum touch size |
//! | `size-inconsistent` | warning | same-kind controls in one group with different sizes |
//! | `contrast` | warning | text too close in luminance to what's behind it |
//! | `label-duplicate` | warning | two controls in one panel show the same label |
//! | `param-duplicate` | info | two controls bound to the same parameter |
//! | `unlabeled` | info | an input control with no label |
//! | `motion` | error / warning | a motion reads a param, feed or motion that doesn't exist (or a feed the wrong way), or doesn't parse; warns on a non-builtin shape provider or a moved `Group` |

// Rule `motion`: node animations read things that exist.
mod motion;

use std::collections::{BTreeMap, HashMap};

use crate::document::proto::{Color, Node, NodeId, PaintKind, Scene};
use crate::render::LayoutBox;
use crate::surface::proto::{
    BUILTIN_CURVES, BUILTIN_FITS, Catalog, Chord, Command, Control, ControlKind, CurveInput,
    ITEM_INDEX, MidiMessage, ParamAddr, SlotRole, Source,
};
use facet::Facet;
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Facet,
)]
#[repr(u8)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Issue {
    pub severity: Severity,
    pub rule: String,
    pub node: NodeId,
    /// The node's name, so messages read without a lookup.
    pub node_name: String,
    pub message: String,
    /// What to do about it.
    pub fix: String,
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sev = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        };
        write!(
            f,
            "{sev}[{}] \"{}\" ({}): {} — fix: {}",
            self.rule, self.node_name, self.node, self.message, self.fix
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Smallest input control edge, px.
    pub min_touch: f64,
    /// WCAG contrast ratio text must reach against its background.
    pub min_contrast: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            min_touch: 44.0,
            min_contrast: 4.5,
        }
    }
}

/// Lint every control and text node under the scene's root.
#[must_use]
pub fn lint(scene: &Scene, catalog: &Catalog, config: &Config) -> Vec<Issue> {
    let boxes = crate::render::build_scene_layout_boxes(scene, scene.root);
    let mut cx = Cx {
        scene,
        catalog,
        config,
        boxes: &boxes,
        out: Vec::new(),
    };
    let controls: Vec<(&Node, &Control)> = scene
        .walk(scene.root)
        .into_iter()
        .filter_map(|id| scene.node(id))
        .filter_map(|n| n.control.as_ref().map(|c| (n, c)))
        .collect();
    for (node, control) in &controls {
        cx.binding(node, control);
        cx.curve(node, control);
        cx.behaviors(node, control);
        cx.handle(node, control);
        cx.slots(node, control);
        cx.touch(node, control);
        cx.labeled(node, control);
    }
    cx.duplicates(&controls);
    cx.labels(&controls);
    cx.overlaps(&controls);
    cx.sizes(&controls);
    cx.contrast();
    motion::check(scene, catalog, &mut cx.out);
    cx.out.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.rule.cmp(&b.rule))
    });
    cx.out
}

/// `errors, warnings, infos`.
#[must_use]
pub fn counts(issues: &[Issue]) -> (usize, usize, usize) {
    let n = |s| issues.iter().filter(|i| i.severity == s).count();
    (n(Severity::Error), n(Severity::Warning), n(Severity::Info))
}

struct Cx<'a> {
    scene: &'a Scene,
    catalog: &'a Catalog,
    config: &'a Config,
    boxes: &'a HashMap<NodeId, LayoutBox>,
    out: Vec<Issue>,
}

impl Cx<'_> {
    fn push(&mut self, severity: Severity, rule: &str, node: &Node, message: String, fix: String) {
        self.out.push(Issue {
            severity,
            rule: rule.into(),
            node: node.id,
            node_name: node.name.clone(),
            message,
            fix,
        });
    }

    fn binding(&mut self, node: &Node, control: &Control) {
        for issue in control.validate(self.catalog) {
            let fix = match &issue {
                crate::surface::proto::BindingIssue::Unbound => format!(
                    "bind it: set `binding.source` to a {} from the catalog",
                    if control.kind.is_input() {
                        "param or action"
                    } else {
                        "stream or param"
                    }
                ),
                crate::surface::proto::BindingIssue::UnknownParam { addr } => {
                    format!(
                        "use an existing address{}",
                        nearest(
                            &addr.0,
                            self.catalog.params.iter().map(|p| p.addr.0.as_str())
                        )
                    )
                }
                crate::surface::proto::BindingIssue::UnknownAction { id } => {
                    format!(
                        "use an existing action{}",
                        nearest(&id.0, self.catalog.actions.iter().map(|a| a.id.0.as_str()))
                    )
                }
                crate::surface::proto::BindingIssue::UnknownStream { id } => {
                    format!(
                        "use an existing stream{}",
                        nearest(&id.0, self.catalog.streams.iter().map(|s| s.id.0.as_str()))
                    )
                }
                crate::surface::proto::BindingIssue::UnknownCollection { id } => format!(
                    "use an existing collection{}",
                    nearest(
                        &id.0,
                        self.catalog.collections.iter().map(|c| c.id.0.as_str())
                    )
                ),
                crate::surface::proto::BindingIssue::Mismatch { .. } => {
                    "change the control kind or bind a matching source".into()
                }
            };
            self.push(Severity::Error, "binding", node, issue.to_string(), fix);
        }
    }

    /// A curve names a provider frame knows (else only an engine that
    /// registers it draws it) and binds every input that provider needs.
    fn curve(&mut self, node: &Node, control: &Control) {
        let ControlKind::Curve {
            provider, inputs, ..
        } = &control.kind
        else {
            return;
        };
        self.provider(node, provider, inputs);
        if let Some(b) = &control.between {
            let other = b.provider.as_ref().unwrap_or(provider);
            let args = if b.inputs.is_empty() {
                inputs
            } else {
                &b.inputs
            };
            if other != provider || args != inputs {
                self.provider(node, other, args);
            }
            if !control.slots.iter().any(|s| s.role == SlotRole::Area) {
                self.push(
                    Severity::Error,
                    "slot-missing",
                    node,
                    "it fills between two curves, with no Area to fill".into(),
                    "add an Area slot pointing at a child vector".into(),
                );
            }
        }
    }

    /// The nodes a behaviour names are in the document, and what it adds
    /// items to is a repeat.
    /// What a transition names is there, and is not itself or inside it.
    fn transition(&mut self, node: &Node, control: &Control) {
        let ControlKind::Transition(tr) = &control.kind else {
            return;
        };
        for f in &tr.fade {
            self.names(node, "fades", NodeId(f.node));
        }
        if let Some(into) = tr.into.map(NodeId)
            && self.names(node, "goes into", into)
            && self.scene.walk(node.id).contains(&into)
        {
            self.push(
                Severity::Error,
                "transition-into",
                node,
                format!("it goes into {into}, which is itself or inside it"),
                "name a node outside the part that moves".into(),
            );
        }
        if tr.into.is_none() && tr.fade.is_empty() {
            self.push(
                Severity::Warning,
                "transition-into",
                node,
                "a transition that neither goes anywhere nor fades anything".into(),
                "give it `into`, or `fade`".into(),
            );
        }
    }

    /// The menu it opens is one, and the feel of its drag can be felt.
    fn hands(&mut self, node: &Node, control: &Control) {
        let Some(i) = &control.interact else {
            return;
        };
        if let Some(menu) = i.opens.map(NodeId)
            && self.names(node, "opens", menu)
            && !self
                .scene
                .node(menu)
                .and_then(|n| n.control.as_ref())
                .is_some_and(|c| matches!(c.kind, ControlKind::Menu { .. }))
        {
            self.push(
                Severity::Error,
                "behavior-node",
                node,
                format!("it opens {menu}, which is not a menu"),
                "name the node whose control is the `Menu`".into(),
            );
        }
        let mut wrong = |message: &str, fix: &str| {
            self.push(
                Severity::Error,
                "drag-feel",
                node,
                message.into(),
                fix.into(),
            );
        };
        if i.fine
            .is_some_and(|f| f.chord == Chord::NONE || f.scale <= 0.0)
        {
            wrong(
                "its fine drag has no keys, or no travel",
                "give `fine` a chord and a scale above 0",
            );
        }
        if i.sweep.is_some_and(|s| {
            s.slow_px <= 0.0 || s.fast_px <= 0.0 || s.slow < 0.0 || s.fast <= s.slow
        }) {
            wrong(
                "its sweep has a distance of 0, or a fast speed below its slow one",
                "give `sweep` distances above 0 and `fast` above `slow`",
            );
        }
        if i.slop < 0.0 {
            wrong("its slop is below 0", "give `slop` a distance in px");
        }
        if i.sweep.is_some() && !matches!(control.kind, ControlKind::Knob { .. }) {
            wrong("only a knob has a sweep", "remove `sweep`");
        }
        if !i.add.is_empty() && !matches!(control.kind, ControlKind::Canvas { add: Some(_), .. }) {
            wrong(
                "it has variants of an add, and adds nothing",
                "put `add` in the `interact` of a canvas with an add rule",
            );
        }
    }

    /// Items that are there by their values can be made and taken away.
    fn uses(&mut self, node: &Node, control: &Control) {
        let (Some(u), ControlKind::Repeat { used: None, .. }) = (&control.uses, &control.kind)
        else {
            return;
        };
        if !u.clears() {
            self.push(
                Severity::Warning,
                "repeat-uses",
                node,
                "an item taken away may still be used".into(),
                "give `uses.clear` a value for every address in `when` that ends it".into(),
            );
        }
        if !u.makes() {
            self.push(
                Severity::Info,
                "repeat-uses",
                node,
                "adding an item does not make it used by itself".into(),
                "give `uses.make` a value one of `when` holds for, or let the add set it".into(),
            );
        }
    }

    /// What is carried has somewhere to go, and what takes it sets params
    /// there are.
    fn carries(&mut self, node: &Node, control: &Control) {
        let Some(i) = &control.interact else {
            return;
        };
        if let Some(c) = &i.carries {
            let taken = self.scene.nodes.values().any(|n| {
                let i = n.control.as_ref().and_then(|c| c.interact.as_ref());
                i.is_some_and(|i| i.takes.iter().any(|r| r.kind == c.kind))
            });
            if !taken {
                self.push(
                    Severity::Warning,
                    "carry",
                    node,
                    format!("nothing takes the `{}` it carries", c.kind),
                    "give a control a `takes` of that kind".into(),
                );
            }
        }
        for r in &i.takes {
            let Some(repeat) = r.repeat.map(NodeId) else {
                continue;
            };
            self.repeats(node, "connects in", repeat);
            let of = self.scene.node(repeat).and_then(|n| n.control.as_ref());
            let Some(ControlKind::Repeat { first, .. }) = of.map(|c| &c.kind) else {
                continue;
            };
            let first = first.to_string();
            let given = r.set.iter().chain(&r.then);
            let unknown: Vec<String> = given
                .map(|g| g.addr.0.replace(ITEM_INDEX, &first))
                .filter(|a| !a.contains('{'))
                .filter(|a| self.catalog.param(&ParamAddr::new(a.clone())).is_none())
                .collect();
            for a in unknown {
                self.push(
                    Severity::Error,
                    "carry",
                    node,
                    format!("it sets `{a}`, which is no param"),
                    "write the address with `{item}` where the item's index goes".into(),
                );
            }
        }
    }

    /// `Restart` names a control that holds something.
    fn restarts(&mut self, node: &Node, control: &Control) {
        for named in control.commands().filter_map(|c| match c {
            Command::Restart { node } => Some(NodeId(*node)),
            _ => None,
        }) {
            let held = |s: &Self| {
                let at = s.scene.node(named).and_then(|n| n.control.as_ref());
                at.is_some_and(|c| c.hold.is_some())
            };
            if self.names(node, "restarts", named) && !held(self) {
                self.push(
                    Severity::Error,
                    "behavior-node",
                    node,
                    format!("it restarts {named}, which holds nothing"),
                    "name the control that has a `hold`".into(),
                );
            }
        }
    }

    fn behaviors(&mut self, node: &Node, control: &Control) {
        self.uses(node, control);
        self.transition(node, control);
        self.hands(node, control);
        self.restarts(node, control);
        self.carries(node, control);
        if let ControlKind::Handle { x_map, y_map, .. } = &control.kind
            && x_map.scale.iter().chain(&y_map.scale).any(|s| s.by == 0.0)
        {
            self.push(
                Severity::Error,
                "handle-share",
                node,
                "it stands at no share of its value".into(),
                "give `scale` a `by` other than 0".into(),
            );
        }
        for dim in control.peaks.iter().flat_map(|p| &p.dim) {
            self.names(node, "dims", NodeId(dim.node));
        }
        let Some(d) = &control.draw else {
            return;
        };
        for dim in &d.dim {
            self.names(node, "dims", NodeId(dim.node));
        }
        if let ControlKind::Canvas { x, y, .. } = &control.kind {
            for (name, axis) in [("x", x), ("y", y)] {
                let (lo, hi) = (axis.from_unit(0.0), axis.from_unit(1.0));
                if !lo.is_finite() || !hi.is_finite() || lo == hi {
                    self.push(
                        Severity::Error,
                        "draw-axis",
                        node,
                        format!("it is drawn on over an {name} axis from {lo} to {hi}"),
                        format!("give {name} two different ends"),
                    );
                } else if lo > hi && d.fit.is_some() {
                    self.push(
                        Severity::Warning,
                        "draw-axis",
                        node,
                        format!("its {name} axis runs backwards, from {lo} to {hi}: what is drawn upwards lowers the value"),
                        format!("swap the ends of {name} unless that is meant"),
                    );
                }
            }
        }
        if let Some(f) = &d.fit {
            self.repeats(node, "fits into", NodeId(f.repeat));
            if !BUILTIN_FITS.iter().any(|(n, _)| *n == f.provider) {
                self.push(
                    Severity::Warning,
                    "fit-provider",
                    node,
                    format!(
                        "no builtin fitter `{}`; it fits only where an engine registers one",
                        f.provider
                    ),
                    format!(
                        "use a builtin{}",
                        nearest(&f.provider, BUILTIN_FITS.iter().map(|(n, _)| *n))
                    ),
                );
            }
        }
    }

    fn names(&mut self, node: &Node, does: &str, id: NodeId) -> bool {
        let there = self.scene.node(id).is_some();
        if !there {
            self.push(
                Severity::Error,
                "behavior-node",
                node,
                format!("it {does} {id}, which is not in the document"),
                "name a node of this document by its id".into(),
            );
        }
        there
    }

    fn repeats(&mut self, node: &Node, does: &str, id: NodeId) {
        let is = |s: &Scene| {
            s.node(id)
                .and_then(|n| n.control.as_ref())
                .is_some_and(|c| matches!(c.kind, ControlKind::Repeat { .. }))
        };
        if self.names(node, does, id) && !is(self.scene) {
            self.push(
                Severity::Error,
                "behavior-node",
                node,
                format!("it {does} {id}, which is not a repeat"),
                "name the node whose control is the `Repeat`".into(),
            );
        }
    }

    fn provider(&mut self, node: &Node, provider: &str, inputs: &[CurveInput]) {
        let Some((_, required)) = BUILTIN_CURVES.iter().find(|(name, _)| *name == provider) else {
            let known: Vec<&str> = BUILTIN_CURVES.iter().map(|(n, _)| *n).collect();
            self.push(
                Severity::Warning,
                "curve-provider",
                node,
                format!("no builtin curve provider `{provider}`; it draws only where an engine registers one"),
                format!("use a builtin{} or register `{provider}` with the runtime", nearest(provider, known.iter().copied())),
            );
            return;
        };
        let has = |name: &str| inputs.iter().any(|i| i.name == name);
        let mut missing: Vec<&str> = required.iter().copied().filter(|r| !has(r)).collect();
        // An EQ needs at least one band.
        if provider == "eq.response"
            && !inputs
                .iter()
                .any(|i| i.name.starts_with('b') && i.name.ends_with("_freq"))
        {
            missing.push("b1_freq");
        }
        if !missing.is_empty() {
            self.push(
                Severity::Error,
                "curve-input",
                node,
                format!("`{provider}` curve has no input `{}`", missing.join("`, `")),
                format!(
                    "add {} to its `inputs`, bound to a param (or a constant)",
                    missing
                        .iter()
                        .map(|m| format!("`{m}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
    }

    /// A handle moves inside its parent, so the parent needs a size.
    fn handle(&mut self, node: &Node, control: &Control) {
        if !matches!(control.kind, ControlKind::Handle { .. }) {
            return;
        }
        let parent = node.parent.and_then(|p| self.scene.node(p));
        if parent.is_none_or(|p| p.size.width <= 0.0 || p.size.height <= 0.0) {
            self.push(
                Severity::Error,
                "handle-area",
                node,
                "a handle moves within its parent, which has no size".into(),
                "put the handle in the plot-area frame its axes describe".into(),
            );
        }
    }

    fn slots(&mut self, node: &Node, control: &Control) {
        let subtree = self.scene.walk(node.id);
        for slot in &control.slots {
            let id = NodeId(slot.node);
            if !subtree.contains(&id) || id == node.id && slot.role != SlotRole::Led {
                self.push(
                    Severity::Error,
                    "slot-dangling",
                    node,
                    format!(
                        "{:?} slot points at {} which is not inside this control",
                        slot.role, id
                    ),
                    "point the slot at a descendant of the control, or remove it".into(),
                );
            }
        }
        let has = |r: SlotRole| control.slots.iter().any(|s| s.role == r);
        let needs: &[(&[SlotRole], &str)] = match control.kind {
            ControlKind::Knob { .. } => &[(
                &[SlotRole::Needle, SlotRole::ValueArc],
                "a Needle or a ValueArc",
            )],
            ControlKind::Fader { .. } => &[(
                &[SlotRole::Fill, SlotRole::Uncovered, SlotRole::Thumb],
                "a Fill or a Thumb",
            )],
            ControlKind::Meter { .. } => &[(
                &[
                    SlotRole::Fill,
                    SlotRole::Uncovered,
                    SlotRole::Thumb,
                    SlotRole::Led,
                ],
                "a Fill, a Thumb or Led lamps",
            )],
            ControlKind::Gauge { .. } => &[(
                &[
                    SlotRole::Needle,
                    SlotRole::Fill,
                    SlotRole::Uncovered,
                    SlotRole::Thumb,
                    SlotRole::Led,
                    SlotRole::Glow,
                    SlotRole::ModArc,
                    SlotRole::ModNeedle,
                ],
                "a Needle (or a Fill, a Thumb, Led lamps, a Glow)",
            )],
            ControlKind::Readout => &[(
                &[
                    SlotRole::Value,
                    SlotRole::Glow,
                    SlotRole::On,
                    SlotRole::Off,
                    SlotRole::Tint,
                ],
                "a Value text, a Glow, On/Off or Tint nodes",
            )],
            ControlKind::TextField { .. } => &[(&[SlotRole::Value], "a Value text")],
            ControlKind::Plot { .. } => &[(
                &[SlotRole::Trace, SlotRole::Area],
                "a Trace (or an Area) vector",
            )],
            ControlKind::Curve { .. } => &[(
                &[SlotRole::Trace, SlotRole::Area, SlotRole::Marker],
                "a Trace, an Area or a Marker",
            )],
            ControlKind::Button { .. }
            | ControlKind::Footswitch { .. }
            | ControlKind::XyPad
            | ControlKind::Selector
            | ControlKind::Handle { .. }
            | ControlKind::Repeat { .. }
            | ControlKind::Canvas { .. }
            | ControlKind::Popover { .. }
            | ControlKind::Menu { .. }
            | ControlKind::Transition(_) => &[],
        };
        for (any_of, what) in needs {
            if !any_of.iter().any(|r| has(*r)) {
                self.push(
                    Severity::Error,
                    "slot-missing",
                    node,
                    format!("{} has no slot to show its value", control.kind.name()),
                    format!("add {what} slot pointing at a child node"),
                );
            }
        }
    }

    /// Inside a popover or menu: it floats over the surface, drawn where
    /// its anchor puts it, so its authored box says nothing about overlap.
    fn floating(&self, node: &Node) -> bool {
        let mut cur = Some(node.id);
        while let Some(id) = cur {
            let Some(n) = self.scene.node(id) else {
                return false;
            };
            if n.control.as_ref().is_some_and(|c| {
                matches!(
                    c.kind,
                    ControlKind::Popover { .. }
                        | ControlKind::Menu { .. }
                        | ControlKind::Repeat { .. }
                )
            }) {
                return true;
            }
            cur = n.parent;
        }
        false
    }

    fn touch(&mut self, node: &Node, control: &Control) {
        if !control.kind.is_input()
            || control.kind.is_container()
            || matches!(control.kind, ControlKind::TextField { .. })
        {
            return;
        }
        let Some(b) = self.boxes.get(&node.id) else {
            return;
        };
        let min = self.config.min_touch;
        if b.width < min || b.height < min {
            self.push(
                Severity::Warning,
                "touch-target",
                node,
                format!(
                    "{}×{} px is below the {min} px touch minimum",
                    b.width.round(),
                    b.height.round()
                ),
                format!("make it at least {min}×{min} (stage use: larger)"),
            );
        }
    }

    fn labeled(&mut self, node: &Node, control: &Control) {
        if control.kind.is_input()
            && !control.kind.is_container()
            && !control.slots.iter().any(|s| s.role == SlotRole::Label)
        {
            let has_text_child = self
                .scene
                .walk(node.id)
                .iter()
                .any(|id| self.scene.node(*id).is_some_and(|n| n.text().is_some()));
            if !has_text_child {
                self.push(
                    Severity::Info,
                    "unlabeled",
                    node,
                    "no label".into(),
                    "add a Text child with a Label slot".into(),
                );
            }
        }
    }

    fn duplicates(&mut self, controls: &[(&Node, &Control)]) {
        let mut midi: BTreeMap<(Option<u8>, u8, u8), &Node> = BTreeMap::new();
        let mut params: BTreeMap<&str, &Node> = BTreeMap::new();
        let mut found = Vec::new();
        for (node, c) in controls {
            if let Some(m) = &c.midi {
                let key = match m.message {
                    MidiMessage::Cc { number } => (m.channel, 0, number),
                    MidiMessage::Note { number } => (m.channel, 1, number),
                    MidiMessage::PitchBend => (m.channel, 2, 0),
                    MidiMessage::Aftertouch => (m.channel, 3, 0),
                };
                if let Some(first) = midi.insert(key, node) {
                    found.push((
                        Severity::Error,
                        "midi-duplicate",
                        *node,
                        format!("same MIDI message as \"{}\"", first.name),
                        "give one of them a different CC/note or channel".to_string(),
                    ));
                }
            }
            if let Some(b) = &c.binding
                && let Source::Param { addr } = &b.source
                && let Some(first) = params.insert(addr.0.as_str(), node)
            {
                found.push((
                    Severity::Info,
                    "param-duplicate",
                    *node,
                    format!("`{}` is also controlled by \"{}\"", addr.0, first.name),
                    "fine for mirrored views; otherwise bind a different parameter".to_string(),
                ));
            }
        }
        for (s, r, n, m, f) in found {
            self.push(s, r, n, m, f);
        }
    }

    /// Two controls showing the same label on one surface can't be told apart.
    fn labels(&mut self, controls: &[(&Node, &Control)]) {
        // Scope: the nearest filled ancestor (a panel) — the same label in
        // two titled panels is clear from context.
        let panel = |n: &Node| {
            let mut cur = n.parent;
            while let Some(id) = cur {
                let Some(p) = self.scene.node(id) else { break };
                if p.fills.iter().any(|f| f.visible) {
                    return Some(id);
                }
                cur = p.parent;
            }
            None
        };
        let mut seen: BTreeMap<(Option<NodeId>, String), &Node> = BTreeMap::new();
        let mut found = Vec::new();
        for (node, c) in controls {
            let Some(label) = self.label_text(node, c) else {
                continue;
            };
            if let Some(first) = seen.insert((panel(node), label.to_lowercase()), node) {
                found.push((
                    *node,
                    format!("shows the label \"{label}\", like \"{}\"", first.name),
                ));
            }
        }
        for (n, m) in found {
            self.push(
                Severity::Warning,
                "label-duplicate",
                n,
                m,
                "give one a distinct label (e.g. prefix its group: \"Delay Mix\")".into(),
            );
        }
    }

    /// What the control's label will read: authored text, else the bound
    /// parameter/action name.
    fn label_text(&self, node: &Node, c: &Control) -> Option<String> {
        let authored = c
            .slots_of(SlotRole::Label)
            .filter_map(|id| {
                self.scene
                    .node(NodeId(id))?
                    .text()
                    .map(|t| t.characters.clone())
            })
            .find(|t| !t.is_empty() && !t.starts_with('{'));
        authored.or_else(|| match c.binding.as_ref().map(|b| &b.source) {
            Some(Source::Param { addr }) => self
                .catalog
                .param(addr)
                .map(|p| p.short_name.clone().unwrap_or_else(|| p.name.clone())),
            Some(Source::Action { id }) => self.catalog.action(id).map(|a| a.name.clone()),
            _ => {
                let _ = node;
                None
            }
        })
    }

    /// Whether `inner` is a control nested in control `outer`'s node and
    /// drawn wholly inside its box: a declared concentric pair (a cap on a
    /// collar). Touches inside the inner box go to it (it paints later),
    /// the rest of the outer box to the outer.
    fn nested(&self, (outer, ob): (&Node, &LayoutBox), (inner, ib): (&Node, &LayoutBox)) -> bool {
        const EPS: f64 = 0.5;
        let mut up = inner.parent;
        while let Some(p) = up {
            if p == outer.id {
                return ib.x >= ob.x - EPS
                    && ib.y >= ob.y - EPS
                    && ib.x + ib.width <= ob.x + ob.width + EPS
                    && ib.y + ib.height <= ob.y + ob.height + EPS;
            }
            up = self.scene.node(p).and_then(|n| n.parent);
        }
        false
    }

    /// Every `show_if` a node is shown under: its own control's and each
    /// ancestor control's (a colourway layer hides everything on it).
    fn shown_under<'n>(&'n self, node: &'n Node) -> Vec<&'n crate::surface::proto::Condition> {
        let mut out = Vec::new();
        let mut cur = Some(node);
        while let Some(n) = cur {
            if let Some(c) = n.control.as_ref().and_then(|c| c.show_if.as_ref()) {
                out.push(c);
            }
            cur = n.parent.and_then(|p| self.scene.node(p));
        }
        out
    }

    /// Whether two nodes can never be shown together: each is shown only
    /// for a set of values of the same param, and the sets don't meet.
    fn exclusive(&self, a: &Node, b: &Node) -> bool {
        let (ca, cb) = (self.shown_under(a), self.shown_under(b));
        ca.iter().any(|x| {
            cb.iter().any(|y| {
                x.addr == y.addr
                    && !x.not
                    && !y.not
                    && !x.any_of.is_empty()
                    && !y.any_of.is_empty()
                    && x.any_of
                        .iter()
                        .all(|v| !y.any_of.iter().any(|w| (v - w).abs() < 1e-9))
            })
        })
    }

    fn overlaps(&mut self, controls: &[(&Node, &Control)]) {
        // Handles move with their values (and sit on the plots they drag),
        // so where their boxes are authored says nothing.
        let inputs: Vec<(&Node, LayoutBox)> = controls
            .iter()
            .filter(|(n, c)| {
                c.kind.is_input()
                    && !matches!(
                        c.kind,
                        ControlKind::Handle { .. } | ControlKind::Canvas { .. }
                    )
                    && !self.floating(n)
            })
            .filter_map(|(n, _)| self.boxes.get(&n.id).map(|b| (*n, *b)))
            .collect();
        let mut found = Vec::new();
        for (i, (a, ab)) in inputs.iter().enumerate() {
            for (b, bb) in &inputs[i + 1..] {
                if self.nested((a, ab), (b, bb)) || self.nested((b, bb), (a, ab)) {
                    continue;
                }
                // Colourway / variant layers: never shown at the same time.
                if self.exclusive(a, b) {
                    continue;
                }
                let ix = (ab.x + ab.width).min(bb.x + bb.width) - ab.x.max(bb.x);
                let iy = (ab.y + ab.height).min(bb.y + bb.height) - ab.y.max(bb.y);
                if ix > 0.5 && iy > 0.5 {
                    found.push((
                        *b,
                        format!(
                            "overlaps \"{}\" by {}×{} px",
                            a.name,
                            ix.round(),
                            iy.round()
                        ),
                    ));
                }
            }
        }
        for (n, m) in found {
            self.push(
                Severity::Error,
                "overlap",
                n,
                m,
                "move it apart, or put both in an auto-layout container".into(),
            );
        }
    }

    fn sizes(&mut self, controls: &[(&Node, &Control)]) {
        let mut groups: BTreeMap<(Option<NodeId>, &str), Vec<&Node>> = BTreeMap::new();
        for (n, c) in controls {
            groups.entry((n.parent, c.kind.name())).or_default().push(n);
        }
        let mut found = Vec::new();
        for ((_, kind), nodes) in groups {
            let Some(first) = nodes.first() else { continue };
            for n in &nodes[1..] {
                if (n.size.width - first.size.width).abs() > 0.5
                    || (n.size.height - first.size.height).abs() > 0.5
                {
                    found.push((
                        *n,
                        format!(
                            "{kind} is {}×{} but its sibling \"{}\" is {}×{}",
                            n.size.width,
                            n.size.height,
                            first.name,
                            first.size.width,
                            first.size.height
                        ),
                    ));
                }
            }
        }
        for (n, m) in found {
            self.push(
                Severity::Warning,
                "size-inconsistent",
                n,
                m,
                "use the same size for same-kind controls in a group".into(),
            );
        }
    }

    fn contrast(&mut self) {
        let mut found = Vec::new();
        for id in self.scene.walk(self.scene.root) {
            let Some(node) = self.scene.node(id) else {
                continue;
            };
            if node.text().is_none_or(|t| t.characters.trim().is_empty()) || !node.visible {
                continue;
            }
            let Some(fg) = solid(node) else { continue };
            let Some(bg) = self.background_of(node) else {
                continue;
            };
            let ratio = contrast_ratio(&fg, &bg);
            if ratio < self.config.min_contrast {
                found.push((node, ratio));
            }
        }
        for (node, ratio) in found {
            let min = self.config.min_contrast;
            self.push(
                Severity::Warning,
                "contrast",
                node,
                format!("text contrast {ratio:.1}:1 against its background (needs {min}:1)"),
                "lighten the text or darken the background (or vice versa)".into(),
            );
        }
    }

    /// The nearest ancestor with an opaque solid fill.
    fn background_of(&self, node: &Node) -> Option<Color> {
        let mut cur = node.parent;
        while let Some(id) = cur {
            let n = self.scene.node(id)?;
            if let Some(c) = solid(n).filter(|c| c.a > 0.99) {
                return Some(c);
            }
            cur = n.parent;
        }
        None
    }
}

fn solid(n: &Node) -> Option<Color> {
    n.fills
        .iter()
        .rev()
        .filter(|p| p.visible)
        .find_map(|p| match &p.kind {
            PaintKind::Solid { color } => Some(Color {
                a: color.a * p.opacity,
                ..*color
            }),
            _ => None,
        })
}

fn luminance(c: &Color) -> f64 {
    let ch = |v: f64| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
}

/// WCAG 2 contrast ratio (1..=21).
#[must_use]
pub fn contrast_ratio(a: &Color, b: &Color) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// `" — did you mean `x`?"` for the closest candidate, if any is close.
fn nearest<'a>(wanted: &str, candidates: impl Iterator<Item = &'a str>) -> String {
    let best = candidates
        .map(|c| (edit_distance(wanted, c), c))
        .min_by_key(|(d, _)| *d);
    match best {
        Some((d, c)) if d <= wanted.len().max(3) / 2 + 1 => format!(" — did you mean `{c}`?"),
        _ => String::new(),
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}
