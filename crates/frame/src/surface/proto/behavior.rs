//! How the parts of an interface come, go and move: timings and rules a
//! document may add to its controls. Every one is optional, and a control
//! without them behaves (and draws) as it always has.
//!
//! - [`Presence`]: how a [`Popover`](crate::surface::proto::ControlKind::Popover)
//!   fades, waits, and holds still while it is being used.
//!
//! All times are milliseconds.

use facet::Facet;
use serde::{Deserialize, Serialize};

use super::{BindingIssue, Control, ControlKind};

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

impl Control {
    /// What is wrong with the behaviours added to this control.
    pub(super) fn check_behaviors(&self, issues: &mut Vec<BindingIssue>) {
        let mut wrong = |detail: String| issues.push(BindingIssue::Mismatch { detail });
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
