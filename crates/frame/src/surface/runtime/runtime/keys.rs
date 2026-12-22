//! Keys that are held: what a key does when it goes down it can undo when
//! it comes up ([`KeyRule::release`](crate::surface::proto::KeyRule)), and a
//! momentary button or a footswitch is held by Space or Enter as it is by
//! the pointer.
//!
//! Only on a host that sends key-ups ([`Runtime::set_key_ups`]): on any
//! other a held key would never be let go, so these do nothing there.

use crate::document::proto::NodeId;
use crate::surface::proto::{ButtonMode, Command, ControlKind};
use crate::surface::runtime::gesture::{Input, Key, Modifiers};

use super::{EngineCall, Runtime};

/// A key that is down, and what its coming up does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HeldKey {
    key: Key,
    node: NodeId,
    item: Option<(NodeId, u32)>,
    release: Vec<Command>,
    /// It holds the control itself down.
    presses: bool,
}

fn same(a: Key, b: Key) -> bool {
    match (a, b) {
        // Shift may have come or gone in between.
        (Key::Char(a), Key::Char(b)) => a.to_lowercase().eq(b.to_lowercase()),
        _ => a == b,
    }
}

impl Runtime {
    /// Say whether this host calls [`Self::key_up`] for every key that comes
    /// up (off until it says so).
    pub fn set_key_ups(&mut self, sends: bool) {
        self.key_ups = sends;
    }

    /// A key came up.
    pub fn key_up(&mut self, key: Key, t: f64) -> Vec<EngineCall> {
        self.let_go(|h| same(h.key, key), t)
    }

    /// Every held key is let go: the window lost the keyboard.
    pub fn release_keys(&mut self, t: f64) -> Vec<EngineCall> {
        self.let_go(|_| true, t)
    }

    fn let_go(&mut self, which: impl Fn(&HeldKey) -> bool, t: f64) -> Vec<EngineCall> {
        self.advance_ui(t);
        let (up, down): (Vec<_>, Vec<_>) = std::mem::take(&mut self.ui.held_keys)
            .into_iter()
            .partition(which);
        self.ui.held_keys = down;
        let mut calls = Vec::new();
        for h in up {
            calls.extend(self.run(&h.release, h.item, None, t));
            if h.presses {
                let (x, y) = self.centre(h.node);
                calls.extend(self.feed(h.node, Input::Up { x, y, t }, t));
            }
        }
        self.advance_ui(t);
        calls
    }

    pub(super) fn is_key_held(&self, key: Key) -> bool {
        self.ui.held_keys.iter().any(|h| same(h.key, key))
    }

    /// A rule ran on a key going down: `release` runs when it comes up.
    pub(super) fn hold_key(
        &mut self,
        key: Key,
        (node, item): (NodeId, Option<(NodeId, u32)>),
        release: &[Command],
    ) {
        self.ui.held_keys.push(HeldKey {
            key,
            node,
            item,
            release: release.to_vec(),
            presses: false,
        });
    }

    /// Space or Enter on a control that is held down: `None` when it is not
    /// one, or the host never says when the key comes up.
    pub(super) fn press_by_key(&mut self, id: NodeId, key: Key, t: f64) -> Option<Vec<EngineCall>> {
        let holds = matches!(
            self.surface.controls.get(&id)?.kind,
            ControlKind::Button {
                mode: ButtonMode::Momentary
            } | ControlKind::Footswitch { .. }
        );
        if !self.key_ups || !holds || !matches!(key, Key::Space | Key::Enter) {
            return None;
        }
        if self.is_key_held(key) {
            return Some(Vec::new());
        }
        self.ui.held_keys.push(HeldKey {
            key,
            node: id,
            item: None,
            release: Vec::new(),
            presses: true,
        });
        let (x, y) = self.centre(id);
        let mods = Modifiers::default();
        Some(self.feed(id, Input::Down { x, y, t, mods }, t))
    }

    /// Time passes for controls held by a key (a footswitch's hold).
    pub(super) fn tick_held(&mut self, t: f64) -> Vec<EngineCall> {
        let held: Vec<NodeId> = self
            .ui
            .held_keys
            .iter()
            .filter(|h| h.presses)
            .map(|h| h.node)
            .collect();
        held.into_iter()
            .flat_map(|id| self.feed(id, Input::Tick { t }, t))
            .collect()
    }

    fn centre(&self, id: NodeId) -> (f64, f64) {
        self.anchor_box(id)
            .map_or((0.0, 0.0), |b| (b.x + b.width / 2.0, b.y + b.height / 2.0))
    }
}
