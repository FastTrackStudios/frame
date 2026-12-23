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

/// A key cap, as the host tells them apart: any number, the same when it goes
/// down and when it comes up whatever it types by then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCode(pub u32);

/// A key that is down, and what its coming up does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HeldKey {
    key: Key,
    code: Option<KeyCode>,
    pub node: NodeId,
    item: Option<(NodeId, u32)>,
    release: Vec<Command>,
    /// Shift was down.
    shift: bool,
    /// It holds the control itself down.
    pub presses: bool,
}

impl HeldKey {
    fn is(&self, key: Key, code: Option<KeyCode>) -> bool {
        match (self.code, code) {
            (Some(a), Some(b)) => a == b,
            _ => same(self.key, key),
        }
    }
}

/// Whether one key can type both, with Shift or without: a letter only
/// changes its case, a digit or a sign may become anything.
fn may_be(a: char, b: char) -> bool {
    !(a.is_alphabetic() && b.is_alphabetic())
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

    /// [`Self::key`], from a host that knows which key cap it was: held keys
    /// are then told apart by that, not by what they type (`1` comes up as `!`
    /// once Shift is down).
    pub fn key_at(
        &mut self,
        key: Key,
        code: KeyCode,
        mods: Modifiers,
        t: f64,
    ) -> Option<Vec<EngineCall>> {
        self.ui.key_code = Some(code);
        let calls = self.key(key, mods, t);
        self.ui.key_code = None;
        calls
    }

    /// The key [`Self::key_at`] said came up.
    pub fn key_up_at(&mut self, key: Key, code: KeyCode, t: f64) -> Vec<EngineCall> {
        self.forget_loose(key);
        self.let_go(|h| h.is(key, Some(code)), t)
    }

    /// A key came up. One that types something else by now (Shift went down
    /// or came up in between) is taken for the held key it can only be; a host
    /// that knows the key cap says so with [`Self::key_up_at`].
    pub fn key_up(&mut self, key: Key, t: f64) -> Vec<EngineCall> {
        let mut key = key;
        if let Key::Char(c) = key
            && !self.is_key_held(key)
            && !self.forget_loose(key)
        {
            let loose = self.ui.loose_keys.iter().position(|l| may_be(*l, c));
            let held = |h: &HeldKey| matches!(h.key, Key::Char(k) if may_be(k, c));
            if let Some(i) = loose {
                self.ui.loose_keys.remove(i);
            } else if let Some(h) = self.ui.held_keys.iter().find(|h| held(h)) {
                key = h.key;
            }
        }
        self.let_go(|h| h.is(key, None), t)
    }

    /// Note a character that went down and holds nothing. (With Shift not as it
    /// was, it may be a held key repeating.)
    pub(super) fn note_loose(&mut self, key: Key, shift: bool) {
        if let Key::Char(c) = key
            && self.key_ups
            && !self
                .ui
                .held_keys
                .iter()
                .any(|h| matches!(h.key, Key::Char(k) if h.shift != shift && may_be(k, c)))
            && !self.is_key_held(key)
            && self.ui.loose_keys.len() < 16
            && !self.ui.loose_keys.iter().any(|l| same(Key::Char(*l), key))
        {
            self.ui.loose_keys.push(c);
        }
    }

    fn forget_loose(&mut self, key: Key) -> bool {
        let n = self.ui.loose_keys.len();
        self.ui.loose_keys.retain(|l| !same(Key::Char(*l), key));
        self.ui.loose_keys.len() < n
    }

    /// Every held key is let go: the window lost the keyboard.
    pub fn release_keys(&mut self, t: f64) -> Vec<EngineCall> {
        self.ui.loose_keys.clear();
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
        self.with_owed(calls)
    }

    pub(super) fn is_key_held(&self, key: Key) -> bool {
        self.ui
            .held_keys
            .iter()
            .any(|h| h.is(key, self.ui.key_code))
    }

    /// A rule ran on a key going down: `release` runs when it comes up.
    pub(super) fn hold_key(
        &mut self,
        key: Key,
        (node, item): (NodeId, Option<(NodeId, u32)>),
        release: &[Command],
        shift: bool,
    ) {
        self.ui.held_keys.push(HeldKey {
            key,
            code: self.ui.key_code,
            node,
            item,
            release: release.to_vec(),
            shift,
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
            code: self.ui.key_code,
            node: id,
            item: None,
            release: Vec::new(),
            shift: false,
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

    pub(super) fn centre(&self, id: NodeId) -> (f64, f64) {
        self.anchor_box(id)
            .map_or((0.0, 0.0), |b| (b.x + b.width / 2.0, b.y + b.height / 2.0))
    }
}
