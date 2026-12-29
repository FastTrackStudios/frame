//! Interaction beyond one value per control: what any surface (an EQ, an
//! ADSR, a keys rig, a mixer) needs to edit *collections* of things.
//!
//! - [`Chord`]: which modifier keys a rule wants held.
//! - [`Interact`]: a control's selection, click, drag-mode and wheel rules,
//!   its double-click command, its context menu, and whether dragging it out
//!   of its area removes its item.
//! - [`Command`]: one thing a click, a key, a menu row or a button does
//!   (set, toggle, cycle, invert, reset a param; fire an action; remove the
//!   item; start editing a text field; add an item at a point).
//! - [`Condition`]: a param test (a check mark, a rule that applies only to
//!   some shapes, a node shown only while a toggle is on).
//! - [`Zoom`]: a control's vertical range picked by a choice param (an EQ's
//!   ±3 / ±6 / ±12 dB).
//! - [`AddRule`]: what a double-click on an empty [`Canvas`](crate::surface::proto::ControlKind::Canvas)
//!   adds — the next free item of a [`Repeat`](crate::surface::proto::ControlKind::Repeat), its params
//!   set from where you clicked, zones deciding the rest (a low cut near the
//!   left edge, a notch deep down).
//! - [`MenuItem`]: a row of a context [`Menu`](crate::surface::proto::ControlKind::Menu).
//! - [`Placement`] / [`Show`]: how a [`Popover`](crate::surface::proto::ControlKind::Popover)
//!   follows its anchor and when it's up.
//!
//! Addresses inside a repeat template (and inside a context popover or
//! menu) are written with `{n}` for the item index (`eq/b{n}_gain`);
//! [`substitute`] resolves them.

use facet::Facet;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::surface::proto::behavior::{Easing, Grow};
use crate::surface::proto::param::{EntryId, ParamAddr};

/// The index placeholder in templated addresses, names and text.
pub const INDEX: &str = "{n}";

/// `s` with every `{n}` replaced by `n`.
#[must_use]
pub fn substitute(s: &str, n: u32) -> String {
    s.replace(INDEX, &n.to_string())
}

/// Whether `s` is templated (holds `{n}`).
#[must_use]
pub fn is_templated(s: &str) -> bool {
    s.contains(INDEX)
}

/// Modifier keys held with a click, drag or wheel. `command` is Ctrl
/// (Cmd on macOS); `option` is Alt (Option on macOS). A rule matches only
/// its exact chord, so Alt+Cmd and Alt are different rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Facet)]
pub struct Chord {
    #[serde(default)]
    #[facet(default)]
    pub shift: bool,
    #[serde(default)]
    #[facet(default)]
    pub command: bool,
    #[serde(default)]
    #[facet(default)]
    pub option: bool,
}

impl Chord {
    pub const NONE: Self = Self {
        shift: false,
        command: false,
        option: false,
    };
    pub const SHIFT: Self = Self {
        shift: true,
        command: false,
        option: false,
    };
    pub const COMMAND: Self = Self {
        shift: false,
        command: true,
        option: false,
    };
    pub const OPTION: Self = Self {
        shift: false,
        command: false,
        option: true,
    };
    pub const COMMAND_SHIFT: Self = Self {
        shift: true,
        command: true,
        option: false,
    };
    pub const OPTION_SHIFT: Self = Self {
        shift: true,
        command: false,
        option: true,
    };
    pub const OPTION_COMMAND: Self = Self {
        shift: false,
        command: true,
        option: true,
    };
}

/// How dragging a handle moves it while a chord is held.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum DragMode {
    /// Both axes (the default).
    Free,
    /// Only across (an EQ band's frequency; its gain stays put).
    XOnly,
    /// Only up and down.
    YOnly,
    /// The handle stays; vertical travel turns its wheel param instead
    /// (an EQ band's resonance): `per_px` position units per pixel up.
    Wheel { per_px: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct DragRule {
    pub chord: Chord,
    pub mode: DragMode,
    /// Only while this holds (a cut's handle only slides across).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub when: Option<Condition>,
}

/// How the rest of a selection goes along with the handle being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum GroupMode {
    /// All by the same distance.
    #[default]
    Travel,
    /// Sideways the same; their height by proportion, so two gains keep
    /// their ratio (one that starts at 0 stays there). A grabbed handle that
    /// starts at 0 has no proportion: all go the same distance.
    Scale,
}

/// A second param that goes along while this control is dragged, or turned
/// by the wheel or the keyboard: from where it stood, by `by` times as much
/// as this one's value has moved (engineering units), so 1 is the same way and
/// -1 the opposite way. A handle's value is its `y` (without one, its `x`).
/// Every selected handle dragged along takes its own links with it. A reset
/// moves only what is reset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Link {
    pub target: ParamAddr,
    pub by: f64,
    /// Only for a drag begun (or a wheel turned) with these keys; without
    /// it, always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub chord: Option<Chord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub when: Option<Condition>,
}

/// In the addresses of a [`TakeRule`]: the index of the item it takes.
pub const ITEM_INDEX: &str = "{item}";

/// In the addresses of a [`TakeRule`]: the value that is carried.
pub const CARRIED: &str = "{carried}";

/// What a drag from this control brings to a control that
/// [takes](TakeRule) it: a source pulled onto what it is to move. Pressed and
/// let go without a drag, the control is clicked as ever.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Carry {
    /// What kind of thing it is; only a rule of the same kind takes it.
    pub kind: String,
    /// The number it stands for: `"3"`, or `"{n}"` for the item's own.
    pub value: String,
}

impl Carry {
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        self.value.parse().ok().filter(|v: &f64| v.is_finite())
    }
}

/// One value a [`TakeRule`] sets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Give {
    /// `{item}` in it is the index of the item taken, `{carried}` the value
    /// that was carried, `{n}` this control's own item.
    pub addr: ParamAddr,
    /// In engineering units; without it, the value that was carried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub value: Option<f64>,
}

/// What happens when something carried is let go over this control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct TakeRule {
    pub kind: String,
    /// The [`Repeat`](crate::surface::proto::ControlKind::Repeat) whose next
    /// free item becomes the connection. An item in use that has all of `set`
    /// already is that connection: nothing is added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub repeat: Option<Uuid>,
    /// What makes the connection: which source, which target.
    pub set: Vec<Give>,
    /// What else a new one starts with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub then: Vec<Give>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub when: Option<Condition>,
}

/// The wheel over a handle, with `chord` held (and `when` true), turns
/// `target` by `step` position units a notch (a stepped param moves a whole
/// detent). The first matching rule wins; none = the handle's own `wheel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct WheelRule {
    pub chord: Chord,
    pub target: ParamAddr,
    pub step: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub when: Option<Condition>,
}

/// A letter key pressed while the control is selected (no Cmd/Ctrl) runs
/// `commands` for each selected item: an EQ's `m` / `s` / `l` / `r` / `n`
/// placing the selected bands mid, side, left, right, stereo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct KeyRule {
    /// The character (case-insensitive).
    pub key: String,
    pub commands: Vec<Command>,
    /// Run when the key comes up again (heard only while it is held: a
    /// rule with these does nothing on a host that sends no key-ups).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub release: Vec<Command>,
}

/// The fine drag of a control, instead of Shift for a tenth.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Facet)]
pub struct Fine {
    /// Held for a fine drag, wheel or arrow key; other keys may be held too.
    pub chord: Chord,
    /// The share of the travel that counts.
    pub scale: f64,
}

/// The share of its travel a fine drag counts, unless it says otherwise.
pub const FINE: f64 = 0.1;

impl Default for Fine {
    fn default() -> Self {
        Self {
            chord: Chord::SHIFT,
            scale: FINE,
        }
    }
}

/// A knob whose travel depends on the hand's speed: dragged slowly it takes
/// `slow_px` for a full sweep, dragged quickly `fast_px`, in between by how
/// fast it goes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Facet)]
pub struct Sweep {
    pub slow_px: f64,
    pub fast_px: f64,
    /// At or below this speed it is slow, px per ms.
    #[serde(default = "slow_speed")]
    #[facet(default = slow_speed())]
    pub slow: f64,
    /// At or above this speed it is fast, px per ms.
    #[serde(default = "fast_speed")]
    #[facet(default = fast_speed())]
    pub fast: f64,
}

fn slow_speed() -> f64 {
    0.05
}

fn fast_speed() -> f64 {
    1.0
}

/// Set on an item added by a double-click with `chord` held, after the add
/// rule's own: another kind of item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct AddVariant {
    pub chord: Chord,
    pub set: Vec<Assign>,
}

/// What a click with a chord does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum ClickAction {
    /// Select only this (kept as is when already selected, so a group
    /// drags together).
    Select,
    /// Add to / remove from the selection.
    ToggleSelection,
    /// Select every selectable sibling between the last-selected and this
    /// one (in item order), plus this one.
    RangeSelect,
    /// Run commands — on release, and only if the pointer didn't travel
    /// (a chord-click never nudges the value).
    Run { commands: Vec<Command> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct ClickRule {
    pub chord: Chord,
    pub action: ClickAction,
}

/// One thing to do. Addresses may be templated (`{n}`): they resolve
/// against the item the control belongs to (or the menu was opened on).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum Command {
    /// Set a param to `value` in engineering units (a choice's option
    /// index, a toggle's 0/1).
    Set { addr: ParamAddr, value: f64 },
    /// Flip a toggle.
    Toggle { addr: ParamAddr },
    /// Step a choice to its next option, wrapping.
    Cycle { addr: ParamAddr },
    /// Negate a bipolar param (an EQ band's gain).
    Invert { addr: ParamAddr },
    /// Back to the param's default.
    Reset { addr: ParamAddr },
    /// Fire an engine action.
    Invoke { id: EntryId },
    /// Remove the item this control belongs to — every selected item when
    /// it is one of them.
    Remove,
    /// Start editing the text field `node` (all of its text selected).
    Edit { node: Uuid },
    /// Add an item where the menu was opened (a canvas's [`AddRule`]).
    Add,
    /// Step a choice to its previous option, wrapping.
    CycleBack { addr: ParamAddr },
    /// Select the item after this one, of those that are there, round and
    /// round (the next band, from the panel of the one selected).
    SelectNext,
    /// The one before it.
    SelectBefore,
    /// Let go of what the control `node` holds
    /// ([`Control::hold`](crate::surface::proto::Control)): it starts again
    /// from the next reading.
    Restart { node: Uuid },
}

/// A test of a param's value in engineering units (option index, 0/1, the
/// real value): true when it equals one of `any_of` (within half a step
/// for choices and toggles), or — with `any_of` empty — when it is at or
/// above `at_least`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Condition {
    pub addr: ParamAddr,
    #[serde(default)]
    #[facet(default)]
    pub any_of: Vec<f64>,
    #[serde(default)]
    #[facet(default)]
    pub at_least: f64,
    /// Inverts the test.
    #[serde(default)]
    #[facet(default)]
    pub not: bool,
    /// In a repeat's [`Uses`](super::Uses): it holds for the item at the
    /// param's value, the first at 0. One shows at a time, the one a choice
    /// picks (a tab's page).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[facet(default)]
    pub place: bool,
}

impl Condition {
    /// The item at this param's value ([`Self::place`]).
    #[must_use]
    pub fn place(addr: impl Into<String>) -> Self {
        Self {
            place: true,
            ..Self::any_of(addr, &[])
        }
    }

    /// On (≥ 0.5 for a toggle).
    #[must_use]
    pub fn on(addr: impl Into<String>) -> Self {
        Self {
            addr: ParamAddr::new(addr),
            any_of: Vec::new(),
            at_least: 0.5,
            not: false,
            place: false,
        }
    }

    /// One of these option indices / values.
    #[must_use]
    pub fn any_of(addr: impl Into<String>, values: &[f64]) -> Self {
        Self {
            addr: ParamAddr::new(addr),
            any_of: values.to_vec(),
            at_least: 0.0,
            not: false,
            place: false,
        }
    }

    #[must_use]
    pub fn negated(mut self) -> Self {
        self.not = !self.not;
        self
    }

    /// Evaluate against a param's engineering value.
    #[must_use]
    pub fn test(&self, real: f64) -> bool {
        let hit = if self.any_of.is_empty() {
            real >= self.at_least
        } else {
            self.any_of.iter().any(|v| (v - real).abs() < 0.5)
        };
        hit != self.not
    }
}

/// A control's vertical range, picked by a choice param: option `i` spans
/// `-spans[i]..spans[i]` (an EQ's ±3 / ±6 / ±12 dB). A gauge keeps its end
/// nearest 0 dB and reaches as far as the span the other way (a meter's
/// 30 / 60 / 90 dB).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Zoom {
    pub param: ParamAddr,
    pub spans: Vec<f64>,
    /// Takes this long (ms) from one span to the next (0: at once).
    #[serde(default)]
    #[facet(default)]
    pub ease_ms: f64,
    #[serde(default)]
    #[facet(default)]
    pub easing: Easing,
    /// Widens while a handle is dragged past its edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub grow: Option<Grow>,
    /// A curve's horizontal axis spans the same (level against level).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[facet(default)]
    pub across: bool,
}

impl Zoom {
    #[must_use]
    pub fn new(param: impl Into<String>, spans: Vec<f64>) -> Self {
        Self {
            param: ParamAddr::new(param),
            spans,
            ease_ms: 0.0,
            easing: Easing::Linear,
            grow: None,
            across: false,
        }
    }

    /// The span option `index` picks (the last for an index past the end).
    #[must_use]
    pub fn span(&self, index: f64) -> Option<f64> {
        let last = self.spans.len().checked_sub(1)?;
        Some(self.spans[(index.max(0.0).round() as usize).min(last)])
    }
}

/// The part of a horizontal axis that is shown: from the value of `low` to
/// that of `high` (in the axis's units, Hz), both params, so a host keeps and
/// automates them like any other. Give the same one to every control over
/// that axis: canvases, curves, plots and handles. Where the two are missing,
/// alike or the wrong way round, all of the axis is shown.
///
/// A handle outside it is neither drawn nor pressed; the line of a grid is a
/// handle without a binding whose `x_map.shift` is its frequency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Window {
    pub low: ParamAddr,
    pub high: ParamAddr,
    /// The narrowest it gets, as a share of the axis (of its octaves, where
    /// it is a frequency's).
    #[serde(default = "least")]
    #[facet(default = least())]
    pub least: f64,
    /// On a canvas: the wheel with these keys makes it narrower or wider
    /// about the pointer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub wheel: Option<Chord>,
    /// On a canvas: the wheel with these keys moves it along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub pan: Option<Chord>,
    /// On a canvas: a drag with these keys moves it along, and up or down
    /// makes it narrower or wider. A double-click with them shows all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub drag: Option<Chord>,
}

fn least() -> f64 {
    0.05
}

impl Window {
    /// A window that only follows its params.
    #[must_use]
    pub fn new(low: impl Into<String>, high: impl Into<String>) -> Self {
        Self {
            low: ParamAddr::new(low),
            high: ParamAddr::new(high),
            least: least(),
            wheel: None,
            pan: None,
            drag: None,
        }
    }
}

/// Everything a control does beyond its kind's gesture. All optional.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Facet)]
pub struct Interact {
    /// Click-to-select, marquee, group drag, Delete.
    #[serde(default)]
    #[facet(default)]
    pub selectable: bool,
    /// Dragged out of its area and let go, or selected when Delete is
    /// pressed: its item is removed.
    #[serde(default)]
    #[facet(default)]
    pub removable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub click: Vec<ClickRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub drag: Vec<DragRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub wheel: Vec<WheelRule>,
    /// Instead of the kind's own double-click (a reset).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub double_click: Vec<Command>,
    /// Commands run by a plain click (released inside): a delete button.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub press: Vec<Command>,
    /// Letter keys acting on the selection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub keys: Vec<KeyRule>,
    /// The [`Menu`](crate::surface::proto::ControlKind::Menu) node a right-click opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub menu: Option<Uuid>,
    /// The [`Menu`](crate::surface::proto::ControlKind::Menu) node a press
    /// opens under this control. Click it and pick a row, or press, drag
    /// onto a row and let go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub opens: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub fine: Option<Fine>,
    /// Knobs only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub sweep: Option<Sweep>,
    /// On a canvas with an [`AddRule`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub add: Vec<AddVariant>,
    /// How far (px) a press moves before it drags: less is a click, and
    /// changes nothing.
    #[serde(default)]
    #[facet(default)]
    pub slop: f64,
    /// Dragged with others that are selected.
    #[serde(default)]
    #[facet(default)]
    pub group: GroupMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub carries: Option<Carry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[facet(default)]
    pub takes: Vec<TakeRule>,
}

impl Interact {
    /// The click action for `chord`: its rule, else a plain select for a
    /// selectable control.
    #[must_use]
    pub fn click_for(&self, chord: Chord) -> Option<&ClickAction> {
        self.click
            .iter()
            .find(|r| r.chord == chord)
            .map(|r| &r.action)
    }

    /// The drag mode for `chord` (free when no rule names it).
    #[must_use]
    pub fn drag_for(&self, chord: Chord) -> DragMode {
        self.drag
            .iter()
            .find(|r| r.chord == chord && r.when.is_none())
            .map_or(DragMode::Free, |r| r.mode)
    }

    /// Whether anything here needs the runtime's attention.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A param set to a value (engineering units) when an item is added.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct Assign {
    pub addr: ParamAddr,
    pub value: f64,
}

impl Assign {
    #[must_use]
    pub fn new(addr: impl Into<String>, value: f64) -> Self {
        Self {
            addr: ParamAddr::new(addr),
            value,
        }
    }
}

/// Where on a canvas a zone is: `x` in the canvas's x-axis values (Hz),
/// `y` in unit height (0 bottom, 1 top — so it holds at any zoom). The first
/// zone containing the click wins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct AddZone {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
    pub set: Vec<Assign>,
    /// Whether the click's height sets the `y` param (false: a cut has no gain).
    pub keep_y: bool,
}

/// A double-click on an empty canvas takes the next free item of the
/// [`Repeat`](crate::surface::proto::ControlKind::Repeat) `repeat` (a template node), marks
/// it used, resets its params to their defaults, then sets `x` / `y` to the
/// point clicked (through the canvas's axes) and applies `set`, then the
/// first matching zone. The new item is selected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct AddRule {
    pub repeat: Uuid,
    pub x: Option<ParamAddr>,
    pub y: Option<ParamAddr>,
    #[serde(default)]
    #[facet(default)]
    pub set: Vec<Assign>,
    #[serde(default)]
    #[facet(default)]
    pub zones: Vec<AddZone>,
}

impl AddRule {
    /// The zone a click at axis value `x` and unit height `v` falls in.
    #[must_use]
    pub fn zone(&self, x: f64, v: f64) -> Option<&AddZone> {
        self.zones
            .iter()
            .find(|z| x >= z.x_min && x <= z.x_max && v >= z.y_min && v <= z.y_max)
    }
}

/// What kind of row a menu item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum ItemRole {
    #[default]
    Action,
    /// A title row (not selectable).
    Header,
    /// A rule between groups (not selectable).
    Divider,
}

/// One row of a context menu: the node that is its row (for hit testing and
/// the highlight), what it runs, a check mark shown while `checked` holds,
/// and a submenu opened from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Facet)]
pub struct MenuItem {
    pub row: Uuid,
    #[serde(default)]
    #[facet(default)]
    pub role: ItemRole,
    #[serde(default)]
    #[facet(default)]
    pub commands: Vec<Command>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub checked: Option<Condition>,
    /// The check glyph node, shown while `checked` holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub check: Option<Uuid>,
    /// A [`Menu`](crate::surface::proto::ControlKind::Menu) node opened beside this row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub submenu: Option<Uuid>,
    /// Off (dimmed, not picked) while this does not hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[facet(default)]
    pub enabled: Option<Condition>,
    /// Opened on an item that is selected, it runs for every selected one: a
    /// toggle or a choice puts them all where it puts the one it was opened
    /// on, `Remove` takes all of them away.
    #[serde(default)]
    #[facet(default)]
    pub each: bool,
}

impl MenuItem {
    #[must_use]
    pub fn action(row: Uuid, commands: Vec<Command>) -> Self {
        Self {
            row,
            role: ItemRole::Action,
            commands,
            checked: None,
            check: None,
            submenu: None,
            enabled: None,
            each: false,
        }
    }

    /// This row, run for every selected item.
    #[must_use]
    pub fn for_each(mut self) -> Self {
        self.each = true;
        self
    }

    #[must_use]
    pub fn selectable(&self) -> bool {
        self.role == ItemRole::Action
    }
}

/// Which side of its anchor a popover prefers. It flips to the opposite
/// side when that side doesn't fit inside the surface, then is clamped in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum Placement {
    #[default]
    Above,
    Below,
    Left,
    Right,
    /// Docked to the bottom edge of its anchor's area (a handle's plot),
    /// `gap` above it, following the anchor only horizontally — a band
    /// panel that stays put vertically while its band moves. Held still
    /// for a moment after it is touched so its own controls don't slide
    /// away from the pointer driving them.
    DockBottom,
    /// As [`Placement::DockBottom`], docked to the top edge.
    DockTop,
    /// Where it is drawn, never moving: a band panel pinned beside its plot
    /// (a touchscreen's, where a panel following the band would sit under
    /// the finger). Up while its context is (the active band).
    Pinned,
    /// As [`Placement::DockBottom`], over its area's handles instead of
    /// under them: what it covers is out of reach while it is up.
    DockBottomOver,
}

impl Placement {
    /// Stays on an edge of its anchor's area.
    #[must_use]
    pub const fn is_docked(self) -> bool {
        matches!(
            self,
            Self::DockBottom | Self::DockTop | Self::DockBottomOver
        )
    }
}

/// When a popover is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Facet)]
#[repr(u8)]
pub enum Show {
    /// Always (a label riding a handle).
    Always,
    /// While its anchor is the active one: being dragged, the last
    /// selected, or hovered (and while the pointer is on the popover).
    #[default]
    Active,
    /// Only while its anchor is selected.
    Selected,
    /// Only while its anchor is hovered or dragged.
    Hovered,
}
