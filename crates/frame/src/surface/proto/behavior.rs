//! How the parts of an interface come, go and move: timings and rules a
//! document may add to its controls. Every one is optional, and a control
//! without them behaves (and draws) as it always has.
//!
//! - [`Presence`]: how a [`Popover`](crate::surface::proto::ControlKind::Popover)
//!   fades, waits, and holds still while it is being used.
//! - [`Grow`]: a vertical range that widens while a handle is dragged past
//!   its edge.
//! - [`DrawRule`]: freehand drawing on a [`Canvas`](crate::surface::proto::ControlKind::Canvas),
//!   handed over as one edit or fitted into items ([`FitRule`]).
//! - [`PeakRule`]: the peaks of a spectrum under the pointer, to grab.
//! - [`Uses`]: which items of a [`Repeat`](crate::surface::proto::ControlKind::Repeat)
//!   are there, by their values.
//! - [`Transition`]: one part going into another's place, others fading.
//! - [`CurveRef`]: the other edge of a [`Curve`](crate::surface::proto::ControlKind::Curve)'s
//!   filled region.
//!
//! All times are milliseconds.

use facet::Facet;
use serde::{Deserialize, Serialize};

use uuid::Uuid;

use super::{
    Assign, Axis, BindingIssue, Catalog, Chord, Command, Condition, Control, ControlKind,
    CurveInput, EntryId, ParamAddr, SlotRole, StreamKind,
};

pub use crate::motion::proto::Easing;

/// When an item of a [`Repeat`](ControlKind::Repeat) is there, for items
/// without a switch of their own: a band that counts once its gain is not 0,
/// a slot once it has a source. Addresses name the item with `{n}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Facet)]
pub struct Uses {
    /// An item is used while any of these holds (or its `used` is on).
    pub when: Vec<Condition>,
    /// The other way round: used while none of them holds. For what stands
    /// in until one does (a still curve, until a band moves by itself).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[facet(default)]
    pub none: bool,
    /// What makes one used: set when it is added, before the values the add
    /// itself gives it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub make: Vec<Assign>,
    /// What makes one unused: set when it is removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub clear: Vec<Assign>,
}

impl Uses {
    /// Whether what is there follows from other params: none is added.
    fn picked(&self) -> bool {
        self.none || self.when.iter().any(|c| c.place)
    }

    /// Whether [`Self::clear`] ends every condition by itself.
    #[must_use]
    pub fn clears(&self) -> bool {
        self.picked()
            || self.when.iter().all(|c| {
                let last = self.clear.iter().rfind(|a| a.addr == c.addr);
                last.is_some_and(|a| !c.test(a.value))
            })
    }

    /// Whether [`Self::make`] makes one hold by itself.
    #[must_use]
    pub fn makes(&self) -> bool {
        self.picked()
            || self.when.iter().any(|c| {
                let last = self.make.iter().rfind(|a| a.addr == c.addr);
                last.is_some_and(|a| c.test(a.value))
            })
    }
}

/// A control on a feed that holds on to the furthest reading: its `Value`
/// text and `PeakHold` marker show that one, whatever its bar or needle does.
/// [`Command::Restart`](super::Command::Restart) lets go of it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, Facet)]
pub struct Hold {
    /// How long (ms) it stays before it falls.
    #[serde(default)]
    #[facet(default)]
    pub hold_ms: f64,
    /// How much it falls in a second, in the feed's units (dB), down to what
    /// is read then. 0: it stays until it is let go.
    #[serde(default)]
    #[facet(default)]
    pub fall: f64,
    /// The lowest reading, not the highest (a gain reduction below 0).
    #[serde(default)]
    #[facet(default)]
    pub lowest: bool,
}

/// How a popover comes, goes and follows its anchor. Without one it is up or
/// down at once.
///
/// While one of the popover's own controls is dragged, and for `hold_ms`
/// after it was last touched (dragged, wheeled, keyed), the popover stays
/// where it is — a docked one keeps its x, any other its place — then eases
/// to its anchor over `ease_ms`. When its reason to be up goes, it stays
/// `leave_delay_ms`, then fades; until it is gone the pointer can still go
/// onto it and bring it back.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, Facet)]
pub struct Presence {
    #[serde(default)]
    #[facet(default)]
    pub hold_ms: f64,
    #[serde(default)]
    #[facet(default)]
    pub ease_ms: f64,
    /// Waits this long before it comes.
    #[serde(default)]
    #[facet(default)]
    pub enter_delay_ms: f64,
    #[serde(default)]
    #[facet(default)]
    pub fade_in_ms: f64,
    /// Stays this long after its reason to be up is gone.
    #[serde(default)]
    #[facet(default)]
    pub leave_delay_ms: f64,
    #[serde(default)]
    #[facet(default)]
    pub fade_out_ms: f64,
    /// The shape of its fades and of the move back to its anchor.
    #[serde(default)]
    #[facet(default)]
    pub easing: Easing,
}

impl Presence {
    /// Its times, by field name (for checks).
    #[must_use]
    pub fn times(&self) -> [(&'static str, f64); 6] {
        [
            ("hold_ms", self.hold_ms),
            ("ease_ms", self.ease_ms),
            ("enter_delay_ms", self.enter_delay_ms),
            ("fade_in_ms", self.fade_in_ms),
            ("leave_delay_ms", self.leave_delay_ms),
            ("fade_out_ms", self.fade_out_ms),
        ]
    }
}

/// A range that widens while a handle is dragged past its top or bottom
/// (on a [`Zoom`](crate::surface::proto::Zoom)): the zoom's param goes to
/// the next wider span, and the handle stays under the pointer, its value
/// following the range as it eases. Each further step takes a further
/// `margin` of travel outwards.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Facet)]
pub struct Grow {
    /// How far past the edge the pointer goes first, as a fraction of the
    /// area's height.
    #[serde(default = "grow_margin")]
    #[facet(default = grow_margin())]
    pub margin: f64,
    /// Where the edges are when they aren't the area's own (it goes on under
    /// a bar): how far in from its top and its bottom, as fractions of its
    /// height.
    #[serde(default)]
    #[facet(default)]
    pub top: f64,
    #[serde(default)]
    #[facet(default)]
    pub bottom: f64,
}

fn grow_margin() -> f64 {
    0.05
}

impl Default for Grow {
    fn default() -> Self {
        Self {
            margin: grow_margin(),
            top: 0.0,
            bottom: 0.0,
        }
    }
}

/// A point of a drawn path, in the canvas's axis units (Hz, dB).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Facet)]
pub struct PathPoint {
    pub x: f64,
    pub y: f64,
}

/// What kind of path a canvas draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum DrawMode {
    /// One height for each x: drawing back takes back what is past the
    /// pointer (a frequency response, a waveshape).
    #[default]
    Function,
    /// Anywhere, any number of times.
    Free,
}

/// A node that fades to `opacity` (of its own) while something else has the
/// eye.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Dim {
    pub node: Uuid,
    pub opacity: f64,
}

/// Freehand drawing on a canvas: a press while `when` holds (over anything
/// on it but a popover), or on its empty space with `chord`, starts a path;
/// the canvas's `Trace` slots show it, `dim` fades other parts, Escape drops
/// it. Let go, it goes to the engine's `action` as one edit
/// ([`SurfaceEngine::draw`](crate::surface::proto::SurfaceEngine::draw)), or
/// through `fit` into items, or both; then `then` runs.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Facet)]
pub struct DrawRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub when: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub chord: Option<Chord>,
    #[serde(default)]
    #[facet(default)]
    pub mode: DrawMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub action: Option<EntryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub fit: Option<FitRule>,
    /// Run after (a "draw" toggle turned off again).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub then: Vec<Command>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub dim: Vec<Dim>,
    /// Dim as long as `when` holds, not only while a path is drawn.
    #[serde(default)]
    #[facet(default)]
    pub dim_armed: bool,
    /// How long the dimming takes, ms.
    #[serde(default)]
    #[facet(default)]
    pub fade_ms: f64,
    /// A longer path is thinned.
    #[serde(default = "draw_points")]
    #[facet(default = draw_points())]
    pub max_points: u32,
}

fn draw_points() -> u32 {
    1024
}

/// Which param of an item takes a field of a fitter's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct FitField {
    pub name: String,
    pub addr: ParamAddr,
}

/// A path turned into items of a [`Repeat`](ControlKind::Repeat): the
/// `provider` named (in the runtime's fit registry) answers with items, and
/// each takes a free one, reset, `set` applied, its `fields` set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct FitRule {
    pub provider: String,
    pub repeat: Uuid,
    /// At most this many (0: as many as are free).
    #[serde(default)]
    #[facet(default)]
    pub max: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub inputs: Vec<CurveInput>,
    pub fields: Vec<FitField>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub set: Vec<Assign>,
    /// The items in use go first.
    #[serde(default)]
    #[facet(default)]
    pub replace: bool,
}

/// The fitters frame ships, with the fields each gives an item.
pub const BUILTIN_FITS: &[(&str, &[&str])] = &[
    ("eq.bands", &["freq", "gain", "q", "shape", "slope_index"]),
    ("points", &["x", "y"]),
];

/// The dB at the bottom and top of a canvas, by a choice param.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct PeakRange {
    pub param: ParamAddr,
    /// `[bottom, top]`, one per option.
    pub spans: Vec<[f64; 2]>,
}

/// The peaks of a spectrum feed, found while the pointer rests on a canvas:
/// each of the canvas's `PeakMarker` slots shows one (its `PeakLabel`, by
/// the same order, says where it is, as the add rule's `x` param prints it).
/// Dragging a marker (or double-clicking it) adds an item there by the
/// canvas's [`AddRule`](crate::surface::proto::AddRule) and keeps it in the
/// hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct PeakRule {
    /// A spectrum feed.
    pub feed: EntryId,
    /// The feed's dB at the bottom and top of the canvas (as its plot has
    /// them).
    pub min: f64,
    pub max: f64,
    /// Instead, by a choice param: its option's own span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub range: Option<PeakRange>,
    /// Quieter ones don't count, dB.
    #[serde(default = "peak_floor")]
    #[facet(default = peak_floor())]
    pub floor: f64,
    /// How far one stands over the valleys beside it, dB.
    #[serde(default = "peak_prominence")]
    #[facet(default = peak_prominence())]
    pub prominence: f64,
    /// How far apart they are at least, as a share of the width.
    #[serde(default = "peak_spacing")]
    #[facet(default = peak_spacing())]
    pub spacing: f64,
    /// The pointer rests this long first, ms.
    #[serde(default)]
    #[facet(default)]
    pub delay_ms: f64,
    #[serde(default)]
    #[facet(default)]
    pub fade_ms: f64,
    /// How near the pointer must be to take one, px.
    #[serde(default = "peak_reach")]
    #[facet(default = peak_reach())]
    pub reach_px: f64,
    /// The new item's `y` (0: a flat band); left out, the marker's height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub y: Option<f64>,
    /// Set on the new item, after the add rule's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub set: Vec<Assign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub when: Option<Condition>,
    /// Fade these while the markers show.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub dim: Vec<Dim>,
    /// The other markers' share of their opacity while one is under the
    /// pointer.
    #[serde(default = "one")]
    #[facet(default = one())]
    pub others: f64,
}

fn peak_floor() -> f64 {
    -90.0
}
fn peak_prominence() -> f64 {
    6.0
}
fn peak_spacing() -> f64 {
    0.03
}
fn peak_reach() -> f64 {
    12.0
}
fn one() -> f64 {
    1.0
}

impl PeakRule {
    #[must_use]
    pub fn new(feed: impl Into<String>, min: f64, max: f64) -> Self {
        Self {
            feed: EntryId::new(feed),
            min,
            max,
            range: None,
            floor: peak_floor(),
            prominence: peak_prominence(),
            spacing: peak_spacing(),
            delay_ms: 0.0,
            fade_ms: 0.0,
            reach_px: peak_reach(),
            y: None,
            set: Vec::new(),
            when: None,
            dim: Vec::new(),
            others: one(),
        }
    }
}

/// A node that fades during a [`Transition`]: from `from` of its opacity at
/// home to `to` of it on the other side. At 0 it is not there at all: not
/// drawn, not pressed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Facet)]
pub struct Fade {
    pub node: Uuid,
    #[serde(default = "whole")]
    #[facet(default = whole())]
    pub from: f64,
    #[serde(default)]
    #[facet(default)]
    pub to: f64,
    #[serde(default)]
    #[facet(default)]
    pub delay_ms: f64,
    pub ms: f64,
}

fn whole() -> f64 {
    1.0
}

/// The [`ControlKind::Transition`] of a node: while `when` holds, its
/// subtree moves into the place of node `into`, scaled to it, and `fade`
/// fades parts of the page, each on its own time; when it no longer does,
/// all of it runs backwards. Turned part-way, it goes back from where it is.
///
/// Away from home the subtree can't be pressed (what stands in its place
/// can), and popovers anchored in it are down. The node keeps its place in
/// the drawing order. Place it absolutely: an auto-layout parent would put
/// it back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Transition {
    pub when: Condition,
    /// Whose place it takes; without one, only the fades run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub into: Option<Uuid>,
    #[serde(default)]
    #[facet(default)]
    pub delay_ms: f64,
    #[serde(default)]
    #[facet(default)]
    pub ms: f64,
    #[serde(default)]
    #[facet(default)]
    pub easing: Easing,
    /// Fill the other's box; otherwise it keeps its proportions, centred.
    #[serde(default)]
    #[facet(default)]
    pub stretch: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub fade: Vec<Fade>,
}

/// Another curve over the same axes: with one on a
/// [`Curve`](ControlKind::Curve) ([`Control::between`]) its `Area` slots fill
/// the region between the two (a band's dynamic range) instead of down to
/// the baseline. What is left out is the control's own; without points there
/// is no region.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Facet)]
pub struct CurveRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub inputs: Vec<CurveInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub series: Option<String>,
}

/// What moves a control's value by itself, beside what it is set to
/// ([`Control::moved`]): a gain that follows the music, a modulated cutoff.
/// Its `ModArc` slots span from the value to as far as it may go, and its
/// `ModNeedle` slots turn to where it is now.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Facet)]
pub struct Moved {
    /// The param that says how far it may go from the value, in the
    /// value's units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub by: Option<ParamAddr>,
    /// The feed that says where it is now, in the value's units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub now: Option<EntryId>,
}

impl CurveRef {
    /// Another series of the control's own curve.
    #[must_use]
    pub fn series(name: impl Into<String>) -> Self {
        Self {
            series: Some(name.into()),
            ..Self::default()
        }
    }
}

impl Control {
    /// Every curve argument it reads: its own, and those of the curve it
    /// fills up to.
    pub fn curve_inputs(&self) -> impl Iterator<Item = &CurveInput> {
        let own: &[CurveInput] = match &self.kind {
            ControlKind::Curve { inputs, .. } => inputs,
            _ => &[],
        };
        own.iter()
            .chain(self.between.iter().flat_map(|b| &b.inputs))
    }

    /// What is wrong with the behaviours added to this control.
    pub(super) fn check_behaviors(&self, catalog: &Catalog, issues: &mut Vec<BindingIssue>) {
        if let Some(d) = &self.draw {
            let actions = d.action.iter().chain(d.then.iter().filter_map(|c| match c {
                Command::Invoke { id } => Some(id),
                _ => None,
            }));
            for id in actions.filter(|id| catalog.action(id).is_none()) {
                issues.push(BindingIssue::UnknownAction { id: id.clone() });
            }
        }
        if let Some(p) = &self.peaks {
            match catalog.stream(&p.feed).map(|s| &s.kind) {
                None => issues.push(BindingIssue::UnknownStream { id: p.feed.clone() }),
                Some(StreamKind::Spectrum { .. }) => {}
                Some(_) => issues.push(BindingIssue::Mismatch {
                    detail: format!("peaks are found in a spectrum; `{}` is not one", p.feed.0),
                }),
            }
        }
        let mut wrong = |detail: String| issues.push(BindingIssue::Mismatch { detail });
        if self.between.is_some() && !matches!(self.kind, ControlKind::Curve { .. }) {
            wrong("only a curve fills between two curves".into());
        }
        if let Some(d) = &self.draw {
            if !matches!(self.kind, ControlKind::Canvas { .. }) {
                wrong("only a canvas is drawn on".into());
            }
            if d.when.is_none() && d.chord.is_none() {
                wrong("a draw rule needs a `when` or a `chord` to start".into());
            }
            if d.action.is_none() && d.fit.is_none() {
                wrong("a drawn path goes nowhere: name an `action` or a `fit`".into());
            }
            if let Some(f) = &d.fit
                && let Some((_, known)) = BUILTIN_FITS.iter().find(|(n, _)| *n == f.provider)
            {
                for field in f.fields.iter().filter(|x| !known.contains(&&*x.name)) {
                    wrong(format!("`{}` has no field `{}`", f.provider, field.name));
                }
            }
            if !(d.fade_ms.is_finite() && d.fade_ms >= 0.0) {
                wrong(format!(
                    "draw `fade_ms` is {}; it is a time in ms",
                    d.fade_ms
                ));
            }
        }
        if self.tint_shades && self.slots_of(SlotRole::Tint).next().is_none() {
            wrong("`tint_shades` shades nothing: it has no `Tint` slot".into());
        } else if self.tint_shades && self.tint.is_empty() {
            wrong("`tint_shades` needs a `tint` to shade with".into());
        }
        if let Some(h) = &self.hold {
            let fed = matches!(
                self.binding.as_ref().map(|b| &b.source),
                Some(super::Source::Stream { .. })
            );
            if !fed {
                wrong("`hold` holds a feed's reading: bind the control to a stream".into());
            }
            for (name, v) in [("hold_ms", h.hold_ms), ("fall", h.fall)] {
                if !(v.is_finite() && v >= 0.0) {
                    wrong(format!("hold `{name}` is {v}"));
                }
            }
        }
        if let Some(w) = &self.window {
            let axis = match &self.kind {
                ControlKind::Canvas { x, .. }
                | ControlKind::Curve { x, .. }
                | ControlKind::Plot { x, .. } => Some(x),
                ControlKind::Handle { x_map, .. } => Some(&x_map.axis),
                _ => None,
            };
            let least = w.least.is_finite() && w.least > 0.0 && w.least <= 1.0;
            match axis {
                None => wrong("`window` is on a control without a horizontal axis".into()),
                Some(Axis::Time { .. }) => wrong("a history has no `window`".into()),
                Some(a) if a.from_unit(1.0) <= a.from_unit(0.0) => {
                    wrong("`window` needs an axis that goes up from left to right".into());
                }
                Some(_) if w.low == w.high => {
                    wrong(format!("`{}` is both ends of the window", w.low));
                }
                Some(_) if !least => wrong(format!(
                    "window `least` is {}; it is a share of the axis, over 0 and up to 1",
                    w.least
                )),
                Some(_) => {}
            }
            let hands = [&w.wheel, &w.pan, &w.drag].iter().any(|c| c.is_some());
            if hands && !matches!(self.kind, ControlKind::Canvas { .. }) {
                wrong("only a canvas takes a window's `wheel`, `pan` and `drag`".into());
            }
            if w.wheel.is_some() && w.wheel == w.pan {
                wrong("the same wheel both zooms and moves the window".into());
            }
        }
        if let Some(i) = &self.interact {
            // In a template its value is its item's index.
            if let Some(c) = &i.carries
                && c.value != super::INDEX
                && c.number().is_none()
            {
                wrong(format!(
                    "it carries `{}`; give a number, or `{{n}}` for the item's own",
                    c.value
                ));
            }
            for r in &i.takes {
                if r.set.is_empty() {
                    wrong(format!("it takes a `{}` and sets nothing", r.kind));
                }
                let mut given = r.set.iter().chain(&r.then);
                if r.repeat.is_none() && given.any(|g| g.addr.0.contains(super::ITEM_INDEX)) {
                    wrong(format!(
                        "it takes a `{}` into `{{item}}`: name the `repeat` that is of",
                        r.kind
                    ));
                }
            }
        }
        for l in self.interact.iter().flat_map(|i| &i.links) {
            match self.leading_param() {
                None => wrong(format!(
                    "`{}` is linked to a control that has no param",
                    l.target
                )),
                Some(own) if *own == l.target => {
                    wrong(format!("`{own}` is linked to itself"));
                }
                Some(_) => {}
            }
            if !l.by.is_finite() || l.by == 0.0 {
                wrong(format!("the link to `{}` moves it by {}", l.target, l.by));
            }
        }
        if let Some(u) = &self.uses {
            if !matches!(self.kind, ControlKind::Repeat { .. }) {
                wrong("only a repeat has items to use: put `uses` beside its `Repeat`".into());
            }
            if u.when.is_empty() {
                wrong("`uses` has no condition in `when`".into());
            }
        }
        if let Some(p) = &self.peaks {
            if !matches!(&self.kind, ControlKind::Canvas { add: Some(_), .. }) {
                wrong("a peak becomes an item: `peaks` needs a canvas with an `add` rule".into());
            }
            if self.slots_of(SlotRole::PeakMarker).next().is_none() {
                wrong("`peaks` has no PeakMarker slot to show one".into());
            }
            if p.max.partial_cmp(&p.min) != Some(std::cmp::Ordering::Greater) {
                wrong("`peaks` needs a `max` above its `min`".into());
            }
            for (name, v) in [
                ("delay_ms", p.delay_ms),
                ("fade_ms", p.fade_ms),
                ("prominence", p.prominence),
                ("spacing", p.spacing),
                ("reach_px", p.reach_px),
            ] {
                if !(v.is_finite() && v >= 0.0) {
                    wrong(format!("peaks `{name}` is {v}"));
                }
            }
        }
        if let Some(z) = &self.zoom {
            if !(z.ease_ms.is_finite() && z.ease_ms >= 0.0) {
                wrong(format!(
                    "zoom `ease_ms` is {}; it is a time in ms",
                    z.ease_ms
                ));
            }
            if let Some(g) = &z.grow {
                if !(g.margin.is_finite() && g.margin >= 0.0) {
                    wrong(format!("zoom `grow.margin` is {}", g.margin));
                }
                if z.spans.len() < 2 {
                    wrong("a zoom that grows needs a wider span to grow to".into());
                }
            }
        }
        if let Some(p) = &self.presence {
            if !matches!(self.kind, ControlKind::Popover { .. }) {
                wrong("only a popover has a presence".into());
            }
            for (name, ms) in p.times() {
                if !(ms.is_finite() && ms >= 0.0) {
                    wrong(format!("presence `{name}` is {ms}; it is a time in ms"));
                }
            }
        }
    }
}
