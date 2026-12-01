//! Dragging something somewhere: a row reordered in its list, a file from a
//! browser onto the lanes (FastTrackStudios/frame#65).
//!
//! The gesture is a value the host keeps; the data is the host's to move.
//! [`Drag::press`] on a source, [`Drag::move_to`] as the pointer moves
//! (it starts only past a threshold, so a click stays a click),
//! [`Drag::over`] with what the host's hit test found under the pointer
//! and whether it takes this source, then [`Drag::release`]: a
//! [`Release::Dropped`] says what moved where. Pages draw the states from
//! fields the host sets from [`Drag::view`] (the source dimmed, a target
//! lit, the insertion marker's y, the preview page at the pointer).
//!
//! Within a list, [`insertion`] turns the pointer's y into the gap a row
//! would land in, by the rows' midpoints, and [`autoscroll`] how far to
//! scroll when the pointer nears an edge.

use kurbo::{Point, Vec2};

use crate::theme::runtime::list::ListLayout;

/// How far the pointer moves before a press becomes a drag, px.
pub const THRESHOLD: f64 = 4.0;

/// A press that may become a drag of `S` onto a `T`.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag<S, T> {
    source: S,
    press: Point,
    at: Point,
    active: bool,
    /// What is under the pointer, and whether it takes the source.
    over: Option<(T, bool)>,
}

/// How a drag ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Release<S, T> {
    /// Released before it moved past the threshold: a click on the source.
    Click(S),
    /// Let go over a target that takes it.
    Dropped { source: S, target: T },
    /// Let go over nothing, or over a target that does not take it.
    Cancelled(S),
}

/// What pages draw for a drag in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragView {
    /// Past the threshold: the source shows as dragged, the preview shows.
    pub active: bool,
    /// The pointer, where the preview page is drawn.
    pub at: Point,
    /// From the press to the pointer: where a preview of the source itself
    /// is drawn, moved with it.
    pub offset: Vec2,
    /// Over a target that takes it.
    pub valid: bool,
    /// Over a target that does not.
    pub invalid: bool,
}

impl<S, T> Drag<S, T> {
    /// A press on `source` at `at`.
    pub const fn press(source: S, at: Point) -> Self {
        Self {
            source,
            press: at,
            at,
            active: false,
            over: None,
        }
    }

    #[must_use]
    pub const fn source(&self) -> &S {
        &self.source
    }

    /// Whether it has become a drag.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// The pointer moved to `at`. True the move it becomes a drag.
    pub fn move_to(&mut self, at: Point) -> bool {
        self.at = at;
        if !self.active && (at - self.press).hypot() >= THRESHOLD {
            self.active = true;
            return true;
        }
        false
    }

    /// What is under the pointer now (the host's hit test), and whether it
    /// takes this source; `None` over nothing.
    pub fn over(&mut self, target: Option<T>, accepts: bool) {
        self.over = target.map(|t| (t, accepts));
    }

    /// The target under the pointer, and whether it takes the source.
    #[must_use]
    pub fn target(&self) -> Option<(&T, bool)> {
        self.over.as_ref().map(|(t, ok)| (t, *ok))
    }

    #[must_use]
    pub fn view(&self) -> DragView {
        let ok = self.over.as_ref().map(|(_, ok)| *ok);
        DragView {
            active: self.active,
            at: self.at,
            offset: self.at - self.press,
            valid: self.active && ok == Some(true),
            invalid: self.active && ok == Some(false),
        }
    }

    /// The pointer let go.
    pub fn release(self) -> Release<S, T> {
        match (self.active, self.over) {
            (false, _) => Release::Click(self.source),
            (true, Some((target, true))) => Release::Dropped {
                source: self.source,
                target,
            },
            (true, _) => Release::Cancelled(self.source),
        }
    }

    /// Escape: the drag ends with nothing moved.
    pub fn cancel(self) -> Release<S, T> {
        Release::Cancelled(self.source)
    }
}

/// The gap a row dropped at `y` (view space, a list scrolled to `scroll`)
/// lands in: 0 before the first row, `len` after the last. A row's upper
/// half is the gap above it, its lower half the gap below.
#[must_use]
pub fn insertion(layout: &ListLayout, scroll: f64, y: f64) -> usize {
    let content = scroll + y;
    match layout.row_at(content.max(0.0)) {
        None if content < 0.0 => 0,
        None => layout.len(),
        Some(r) => {
            let mid = layout.top(r) + layout.height(r) / 2.0;
            if content < mid { r } else { r + 1 }
        }
    }
}

/// Where the insertion marker for gap `gap` is drawn: its y in the view.
#[must_use]
pub fn marker_y(layout: &ListLayout, scroll: f64, gap: usize) -> f64 {
    layout.top(gap.min(layout.len())) - scroll
}

/// Where a row taken from `from` and dropped in gap `gap` ends up, once it
/// has left its own place: the index the host moves it to. `None` when it
/// lands where it was.
#[must_use]
pub const fn reorder(from: usize, gap: usize) -> Option<usize> {
    let to = if gap > from { gap - 1 } else { gap };
    if to == from { None } else { Some(to) }
}

/// How far to scroll a view `height` tall this frame with the pointer at
/// `y` in it: within `edge` px of an edge, up to `speed` px, faster
/// nearer the edge (and past it); 0 elsewhere.
#[must_use]
pub fn autoscroll(y: f64, height: f64, edge: f64, speed: f64) -> f64 {
    if edge <= 0.0 {
        return 0.0;
    }
    if y < edge {
        -speed * ((edge - y) / edge).min(1.0)
    } else if y > height - edge {
        speed * ((y - (height - edge)) / edge).min(1.0)
    } else {
        0.0
    }
}
