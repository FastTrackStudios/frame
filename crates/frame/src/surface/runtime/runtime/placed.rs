//! Where things are drawn now, for hits and drags: a control inside a node
//! that a motion moves, or on a handle, is pressed where it is seen.

use std::collections::HashMap;

use crate::document::proto::{NodeId, NodeKind, Transform};

use super::{Runtime, apply, compose, handle_offset, invert, is_translation};

/// The transforms of nodes that are not where they were drawn.
pub(super) type Moved = HashMap<NodeId, Transform>;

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
            let parent = node
                .parent
                .and_then(|p| scene.node(p))
                .map_or(node.size, |p| p.size);
            if let Some(uv) = self.handle_uv(control) {
                let (tx, ty) = handle_offset(node, parent, uv);
                out.insert(
                    *id,
                    Transform {
                        tx,
                        ty,
                        ..node.transform
                    },
                );
            }
        }
        if let Ok(motion) = self.motion.lock() {
            motion.placed(scene, &mut out);
        }
        out.retain(|id, t| scene.node(*id).is_some_and(|n| n.transform != *t));
        out
    }

    /// From the page to `id`'s box space as it is drawn now. `None` where
    /// nothing on its way has moved: [`Self::local`] is right then.
    pub(super) fn place_now(&self, id: NodeId, moved: &Moved) -> Option<Transform> {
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
            if *n == id {
                // Its own handle's place is in its box already, and a drag
                // on what turns does not turn with it.
                if self.index.carriers.contains(n) {
                    now = *drawn;
                }
                now = Transform {
                    tx: now.tx,
                    ty: now.ty,
                    ..*drawn
                };
            }
            let Some(b) = self.box_of(*n) else {
                continue;
            };
            let shift = Transform::translate(now.tx - drawn.tx, now.ty - drawn.ty);
            world = compose(&world, &shift);
            let flat = matches!(
                node.kind,
                NodeKind::Group | NodeKind::BooleanOperation { .. }
            );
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
        match &self.ui.pressed_at {
            Some((held, _)) if *held == id && self.captured == Some(id) => {
                self.local_among(id, x, y, &Moved::new())
            }
            _ => self.local_among(id, x, y, &self.moved_now()),
        }
    }

    /// [`Self::moved`], where anything can move at all.
    pub(super) fn moved_now(&self) -> Moved {
        if self.index.movers {
            self.moved()
        } else {
            Moved::new()
        }
    }

    /// [`Self::local`] for one of many controls: `moved` is worked out once.
    pub(super) fn local_among(&self, id: NodeId, x: f64, y: f64, moved: &Moved) -> (f64, f64) {
        let t = match &self.ui.pressed_at {
            Some((held, t)) if *held == id && self.captured == Some(id) => *t,
            _ => self.place_now(id, moved),
        };
        match t.as_ref().or_else(|| self.to_box.get(&id)) {
            Some(t) => apply(t, x, y),
            None => (x, y),
        }
    }

    /// Hold on to where `id` is while it is dragged.
    pub(super) fn hold_place(&mut self, id: NodeId) {
        let at = self.place_now(id, &self.moved_now());
        self.ui.pressed_at = Some((id, at));
    }
}
