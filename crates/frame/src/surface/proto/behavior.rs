//! How the parts of an interface come, go and move: timings and rules a
//! document may add to its controls. Every one is optional, and a control
//! without them behaves (and draws) as it always has.
//!
//! - [`Presence`]: how a [`Popover`](crate::surface::proto::ControlKind::Popover)
//!   fades, waits, and holds still while it is being used.
//! - [`Grow`]: a vertical range that widens while a handle is dragged past
//!   its edge.
//! - [`CurveRef`]: the other edge of a [`Curve`](crate::surface::proto::ControlKind::Curve)'s
//!   filled region.
//!
//! All times are milliseconds.

use facet::Facet;
use serde::{Deserialize, Serialize};

use super::{BindingIssue, Control, ControlKind, CurveInput};

pub use crate::motion::proto::Easing;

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
}

fn grow_margin() -> f64 {
    0.05
}

impl Default for Grow {
    fn default() -> Self {
        Self {
            margin: grow_margin(),
        }
    }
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
    pub(super) fn check_behaviors(&self, issues: &mut Vec<BindingIssue>) {
        let mut wrong = |detail: String| issues.push(BindingIssue::Mismatch { detail });
        if self.between.is_some() && !matches!(self.kind, ControlKind::Curve { .. }) {
            wrong("only a curve fills between two curves".into());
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
