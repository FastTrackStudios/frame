//! Where things are drawn now, for hits and drags: a control inside a node
//! that a motion moves, or on a handle, is pressed where it is seen.

use std::collections::HashMap;

use crate::document::proto::{NodeId, NodeKind, Transform};
use crate::surface::proto::{Control, ControlKind};
use crate::surface::runtime::gesture::Bounds;

use super::{Runtime, apply, compose, handle_offset, invert, is_translation};

/// The transforms of nodes that are not where they were drawn.
pub(super) type Moved = HashMap<NodeId, Transform>;

/// Where the control in the hand was when it was pressed, as transforms from
/// the page to its box space (`None`: where it is laid out).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pressed {
    id: NodeId,
    /// As it was seen.
    seen: Option<Transform>,
    /// For a drag, which does not turn with a control that turns.
    grip: Option<Transform>,
}

impl Runtime {
    /// What a motion or a handle has moved, of what may hold a control.
    pub(super) fn moved(&self) -> Moved {
        let mut out = Moved::new();
        let scene = &self.surface.scene;
        for id in &self.index.carriers {
            let (Some(node), Some(control)) = (scene.node(*id), self.surface.controls.get(id))
            else {
                continue;
            };
            if let Some((tx, ty)) = self.stands_at(*id, control) {
                let at = node.transform;
                out.insert(*id, Transform { tx, ty, ..at });
            }
        }
        if let Ok(motion) = self.motion.lock() {
            motion.placed(scene, &mut out);
        }
        out.retain(|id, t| scene.node(*id).is_some_and(|n| n.transform != *t));
        out
    }

    /// The offset a handle's values give it in its parent.
    fn stands_at(&self, id: NodeId, control: &Control) -> Option<(f64, f64)> {
        let uv = self.handle_uv(control)?;
        let scene = &self.surface.scene;
        let node = scene.node(id)?;
        let parent = node.parent.and_then(|p| scene.node(p));
        Some(handle_offset(
            node,
            parent.map_or(node.size, |p| p.size),
            uv,
        ))
    }

    /// From the page to `id`'s box space as it is drawn now; for a `drag`, as
    /// if its own node had not turned or grown. `None` where nothing on its
    /// way has moved: [`Self::local`] is right then.
    pub(super) fn place_now(&self, id: NodeId, moved: &Moved, drag: bool) -> Option<Transform> {
        if moved.is_empty() {
            return None;
        }
        let scene = &self.surface.scene;
        // What floats is drawn on its own: what holds it moves it no more.
        let top = self.floating_root(id);
        let mut chain = Vec::new();
        let mut at = Some(id);
        while let Some(n) = at {
            chain.push(n);
            if Some(n) == top {
                break;
            }
            at = scene.node(n)?.parent;
        }
        if !chain.iter().any(|n| moved.contains_key(n)) {
            return None;
        }
        let mut world = Transform::IDENTITY;
        for n in chain.iter().rev() {
            let node = scene.node(*n)?;
            let drawn = &node.transform;
            let mut now = *moved.get(n).unwrap_or(drawn);
            let Some(mut b) = self.box_of(*n) else {
                continue;
            };
            let flat = matches!(
                node.kind,
                NodeKind::Group | NodeKind::BooleanOperation { .. }
            );
            if *n == id {
                // Its own handle's place is in its box already.
                let control = self.surface.controls.get(n);
                if let Some((tx, ty)) = control.and_then(|c| self.stands_at(*n, c)) {
                    if self.index.carriers.contains(n) {
                        (now.tx, now.ty) = (now.tx - tx + drawn.tx, now.ty - ty + drawn.ty);
                    }
                    (b.x, b.y) = (b.x + tx - drawn.tx, b.y + ty - drawn.ty);
                }
                if drag && !flat {
                    now = unturned(&now, drawn, &b);
                }
            }
            let shift = Transform::translate(now.tx - drawn.tx, now.ty - drawn.ty);
            world = compose(&world, &shift);
            if !flat && !is_translation(&now) {
                let turned = Transform {
                    a: now.a,
                    b: now.b,
                    tx: b.x - (now.a * b.x + now.b * b.y),
                    c: now.c,
                    d: now.d,
                    ty: b.y - (now.c * b.x + now.d * b.y),
                };
                world = compose(&world, &turned);
            }
        }
        // Squeezed to nothing, there is no pressing it.
        Some(invert(&world).unwrap_or(Transform::translate(f64::NAN, f64::NAN)))
    }

    /// A screen point in `id`'s box space, where it is drawn now. A control
    /// in the hand is where it was when it was pressed: a drag that moves
    /// what it is on does not chase itself.
    pub(super) fn local(&self, id: NodeId, x: f64, y: f64) -> (f64, f64) {
        // On these the point itself counts, not how far it goes.
        let kind = self.surface.controls.get(&id).map(|c| &c.kind);
        let seen = matches!(
            kind,
            Some(
                ControlKind::Canvas { .. }
                    | ControlKind::TextField { .. }
                    | ControlKind::XyPad
                    | ControlKind::Button { .. }
            )
        );
        let t = match self.ui.pressed_at.filter(|_| self.captured == Some(id)) {
            Some(p) if p.id == id && seen => p.seen,
            Some(p) if p.id == id => p.grip,
            _ => self.place_now(id, &self.moved_now(), !seen),
        };
        self.in_box(id, t, x, y)
    }

    /// Whether (`x`, `y`) is on `id` as it is seen, or was when it was
    /// pressed: a button that moves away when it is pressed is let go on.
    pub(super) fn is_on(&self, id: NodeId, x: f64, y: f64) -> bool {
        let Some(b) = self.hit_box(id) else {
            return true;
        };
        let on = |t| {
            let (x, y) = self.in_box(id, t, x, y);
            super::ui::inside(&b, x, y)
        };
        let pressed = self.ui.pressed_at.filter(|p| p.id == id);
        pressed.is_some_and(|p| on(p.seen)) || on(self.place_now(id, &self.moved_now(), false))
    }

    /// [`Self::moved`], where anything can move at all.
    pub(super) fn moved_now(&self) -> Moved {
        if self.index.movers {
            self.moved()
        } else {
            Moved::new()
        }
    }

    /// (`x`, `y`) in the box space of `id`, one of many a point may hit:
    /// `moved` is worked out once.
    pub(super) fn local_among(&self, id: NodeId, x: f64, y: f64, moved: &Moved) -> (f64, f64) {
        self.in_box(id, self.place_now(id, moved, false), x, y)
    }

    /// Through `t`, or through where `id` is laid out.
    fn in_box(&self, id: NodeId, t: Option<Transform>, x: f64, y: f64) -> (f64, f64) {
        match t.as_ref().or_else(|| self.to_box.get(&id)) {
            Some(t) => apply(t, x, y),
            None => (x, y),
        }
    }

    /// Hold on to where `id` is while it is dragged.
    pub(super) fn hold_place(&mut self, id: NodeId) {
        let moved = self.moved_now();
        self.ui.pressed_at = Some(Pressed {
            id,
            seen: self.place_now(id, &moved, false),
            grip: self.place_now(id, &moved, true),
        });
    }
}

/// `now` with the turn and size of `drawn`, its middle where it is.
fn unturned(now: &Transform, drawn: &Transform, b: &Bounds) -> Transform {
    let (x, y) = (b.width / 2.0, b.height / 2.0);
    let (to, from) = (apply(now, x, y), apply(drawn, x, y));
    Transform {
        tx: drawn.tx + to.0 - from.0,
        ty: drawn.ty + to.1 - from.1,
        ..*drawn
    }
}
