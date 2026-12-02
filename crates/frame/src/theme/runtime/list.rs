//! A scrolling list whose rows are pages, only the visible ones realised:
//! browsers, sidebars, cue lists, managers (FastTrackStudios/frame#63).
//!
//! - [`ListLayout`]: every row's height in a prefix-sum index, so the rows
//!   in view, the row at a point and a row's top are O(log n) for any
//!   number of rows; sticky headers.
//! - [`Selection`]: which rows are selected and which has focus, moved by
//!   clicks and keys.
//! - [`List`]: paints the rows in view through the [`Theme`], each row's
//!   commands kept by its key and its values, so a steady frame records
//!   nothing and allocates nothing.
//!
//! **The scroll position is the host's.** It is view state the host keeps
//! with the rest of its document (restored, synced, set by a script), so
//! every call takes it; nothing here holds one that could disagree.
//! Rows are the host's too: it says, for the rows in view only, which page
//! each is and its values.

use std::collections::HashMap;
use std::ops::Range;

use kurbo::{Affine, Rect, RoundedRect};

use crate::render::canvas::{Canvas, Recording};
use crate::theme::expr::Value;
use crate::theme::runtime::compile::Theme;

/// Each row's height, and the sums that place them.
#[derive(Debug, Clone, Default)]
pub struct ListLayout {
    heights: Vec<f64>,
    /// A Fenwick tree over `heights`: prefix sums in O(log n).
    tree: Vec<f64>,
    /// Rows that stick to the top while their section scrolls, ascending.
    headers: Vec<usize>,
}

impl ListLayout {
    /// Rows of these heights, top to bottom.
    #[must_use]
    pub fn new(heights: impl IntoIterator<Item = f64>) -> Self {
        let heights: Vec<f64> = heights.into_iter().map(|h| h.max(0.0)).collect();
        let mut l = Self {
            tree: vec![0.0; heights.len()],
            heights,
            headers: Vec::new(),
        };
        l.rebuild();
        l
    }

    /// `n` rows of one height.
    #[must_use]
    pub fn uniform(n: usize, height: f64) -> Self {
        Self::new(std::iter::repeat_n(height, n))
    }

    fn rebuild(&mut self) {
        // O(n): each node adds itself to its parent.
        self.tree.clone_from(&self.heights);
        for i in 0..self.tree.len() {
            let parent = i | (i + 1);
            if parent < self.tree.len() {
                self.tree[parent] += self.tree[i];
            }
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.heights.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.heights.is_empty()
    }

    /// Row `i`'s height.
    #[must_use]
    pub fn height(&self, i: usize) -> f64 {
        self.heights.get(i).copied().unwrap_or(0.0)
    }

    /// Change row `i`'s height (an expanded row, a measured one).
    pub fn set_height(&mut self, i: usize, h: f64) {
        let Some(old) = self.heights.get_mut(i) else {
            return;
        };
        let d = h.max(0.0) - *old;
        *old = h.max(0.0);
        let mut j = i;
        while j < self.tree.len() {
            self.tree[j] += d;
            j |= j + 1;
        }
    }

    /// Insert rows at `at` (later rows move down). O(n).
    pub fn insert(&mut self, at: usize, heights: impl IntoIterator<Item = f64>) {
        let at = at.min(self.heights.len());
        let new: Vec<f64> = heights.into_iter().map(|h| h.max(0.0)).collect();
        let n = new.len();
        self.heights.splice(at..at, new);
        for h in &mut self.headers {
            if *h >= at {
                *h += n;
            }
        }
        self.rebuild();
    }

    /// Remove rows `range`. O(n).
    pub fn remove(&mut self, range: Range<usize>) {
        let range = range.start.min(self.len())..range.end.min(self.len());
        let n = range.len();
        self.heights.drain(range.clone());
        self.headers.retain(|h| !range.contains(h));
        for h in &mut self.headers {
            if *h >= range.end {
                *h -= n;
            }
        }
        self.rebuild();
    }

    /// Where row `i` starts: the heights above it.
    #[must_use]
    pub fn top(&self, i: usize) -> f64 {
        let mut sum = 0.0;
        let mut j = i.min(self.tree.len());
        while j > 0 {
            sum += self.tree[j - 1];
            j &= j - 1;
        }
        sum
    }

    /// Every row's height together.
    #[must_use]
    pub fn total(&self) -> f64 {
        self.top(self.len())
    }

    /// The row at `y` (content space), `None` past the last.
    #[must_use]
    pub fn row_at(&self, y: f64) -> Option<usize> {
        if y < 0.0 || self.is_empty() {
            return None;
        }
        // The last row whose top is at or above `y`, by descending the tree.
        let mut pos = 0;
        let mut rest = y;
        let mut step = self.tree.len().next_power_of_two();
        while step > 0 {
            let next = pos + step;
            if next <= self.tree.len() && self.tree[next - 1] <= rest {
                pos = next;
                rest -= self.tree[next - 1];
            }
            step >>= 1;
        }
        (pos < self.len()).then_some(pos)
    }

    /// The rows meeting a view `height` tall scrolled to `scroll`.
    #[must_use]
    pub fn visible(&self, scroll: f64, height: f64) -> Range<usize> {
        if self.is_empty() || height <= 0.0 {
            return 0..0;
        }
        let first = self.row_at(scroll.max(0.0)).unwrap_or(self.len());
        // A row starting exactly at the view's bottom edge shows nothing.
        let end = scroll.max(0.0) + height;
        let last = match self.row_at(end) {
            Some(r) if self.top(r) < end => r + 1,
            Some(r) => r,
            None => self.len(),
        }
        .max(first);
        // Rows of zero height (collapsed) at the top end are skipped.
        first..last.min(self.len())
    }

    /// The scroll that shows row `i` whole, moving as little as it can from
    /// `scroll` (a view `height` tall). Keyboard focus moving off screen.
    #[must_use]
    pub fn reveal(&self, i: usize, scroll: f64, height: f64) -> f64 {
        let (top, h) = (self.top(i), self.height(i));
        let scroll = if top < scroll {
            top
        } else if top + h > scroll + height {
            top + h - height
        } else {
            scroll
        };
        self.clamp(scroll, height)
    }

    /// `scroll` kept within the content.
    #[must_use]
    pub fn clamp(&self, scroll: f64, height: f64) -> f64 {
        scroll.min(self.total() - height).max(0.0)
    }

    /// Rows that stick to the top while their section scrolls under them
    /// (any order; duplicates ignored).
    pub fn set_headers(&mut self, mut rows: Vec<usize>) {
        rows.sort_unstable();
        rows.dedup();
        rows.retain(|r| *r < self.len());
        self.headers = rows;
    }

    /// The header stuck at the top at `scroll`, and its y in the view
    /// (0, or less while the next header pushes it out). `None` when no
    /// header is above the view's top or the one there is in place anyway.
    #[must_use]
    pub fn sticky(&self, scroll: f64) -> Option<(usize, f64)> {
        let k = self.headers.partition_point(|h| self.top(*h) <= scroll);
        let h = *self.headers.get(k.checked_sub(1)?)?;
        if self.top(h) == scroll {
            return None;
        }
        let y = self.headers.get(k).map_or(0.0, |next| {
            (self.top(*next) - scroll - self.height(h)).min(0.0)
        });
        Some((h, y))
    }
}

/// A key the list's selection answers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

/// Which rows are selected, the focused row and the anchor a shift-range
/// extends from. Indices into the list as it is now: a host that inserts
/// or removes rows moves the selection with [`Selection::insert`] and
/// [`Selection::remove`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// One bit per row.
    bits: Vec<u64>,
    focus: Option<usize>,
    anchor: Option<usize>,
}

impl Selection {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_selected(&self, i: usize) -> bool {
        self.bits
            .get(i / 64)
            .is_some_and(|w| w & (1 << (i % 64)) != 0)
    }

    fn put(&mut self, i: usize, on: bool) {
        if self.bits.len() <= i / 64 {
            self.bits.resize(i / 64 + 1, 0);
        }
        if on {
            self.bits[i / 64] |= 1 << (i % 64);
        } else {
            self.bits[i / 64] &= !(1 << (i % 64));
        }
    }

    /// The focused row.
    #[must_use]
    pub const fn focus(&self) -> Option<usize> {
        self.focus
    }

    /// The selected rows, ascending.
    pub fn selected(&self) -> impl Iterator<Item = usize> + '_ {
        self.bits.iter().enumerate().flat_map(|(w, bits)| {
            (0..64)
                .filter(move |b| bits & (1 << b) != 0)
                .map(move |b| w * 64 + b)
        })
    }

    pub fn clear(&mut self) {
        self.bits.clear();
    }

    fn range(&mut self, a: usize, b: usize) {
        for i in a.min(b)..=a.max(b) {
            self.put(i, true);
        }
    }

    /// A click on row `i`: alone selects it; `shift` selects from the
    /// anchor to it; `toggle` (ctrl / cmd) flips it and leaves the rest.
    pub fn click(&mut self, i: usize, shift: bool, toggle: bool) {
        match (shift, toggle) {
            (true, _) => {
                let a = self.anchor.unwrap_or(i);
                if !toggle {
                    self.clear();
                }
                self.range(a, i);
            }
            (false, true) => {
                let on = !self.is_selected(i);
                self.put(i, on);
                self.anchor = Some(i);
            }
            (false, false) => {
                self.clear();
                self.put(i, true);
                self.anchor = Some(i);
            }
        }
        self.focus = Some(i);
    }

    /// A key over `layout` with a view `height` tall: the focus moves
    /// (a page is the rows a view shows), and selects as a click would;
    /// with `toggle` only the focus moves. Returns the new focus, for the
    /// host to [`ListLayout::reveal`].
    pub fn key(
        &mut self,
        key: ListKey,
        layout: &ListLayout,
        height: f64,
        shift: bool,
        toggle: bool,
    ) -> Option<usize> {
        let n = layout.len();
        if n == 0 {
            return None;
        }
        let at = self.focus.unwrap_or(0).min(n - 1);
        let page = |down: bool| {
            let y = layout.top(at) + if down { height } else { -height };
            layout.row_at(y.max(0.0)).unwrap_or(n - 1)
        };
        let to = match (key, self.focus) {
            (_, None) => 0,
            (ListKey::Up, _) => at.saturating_sub(1),
            (ListKey::Down, _) => (at + 1).min(n - 1),
            (ListKey::PageUp, _) => page(false),
            (ListKey::PageDown, _) => page(true),
            (ListKey::Home, _) => 0,
            (ListKey::End, _) => n - 1,
        };
        if toggle && !shift {
            self.focus = Some(to);
        } else {
            self.click(to, shift, false);
        }
        Some(to)
    }

    /// Rows inserted at `at`: what was below moves down.
    pub fn insert(&mut self, at: usize, n: usize) {
        let old: Vec<usize> = self.selected().collect();
        self.clear();
        let shift = |i: usize| if i >= at { i + n } else { i };
        for i in old {
            self.put(shift(i), true);
        }
        self.focus = self.focus.map(shift);
        self.anchor = self.anchor.map(shift);
    }

    /// Rows `range` removed: they leave the selection, what was below
    /// moves up.
    pub fn remove(&mut self, range: Range<usize>) {
        let old: Vec<usize> = self.selected().collect();
        self.clear();
        let n = range.len();
        let shift = |i: usize| {
            if range.contains(&i) {
                None
            } else if i >= range.end {
                Some(i - n)
            } else {
                Some(i)
            }
        };
        for i in old.into_iter().filter_map(shift) {
            self.put(i, true);
        }
        self.focus = self.focus.and_then(|f| shift(f).or(Some(range.start)));
        self.anchor = self.anchor.and_then(shift);
    }
}

/// One row in view, as the host describes it.
pub struct Row<'a> {
    /// Stable across inserts and removals (a file's id, a track's): what
    /// its kept commands are found by.
    pub key: u64,
    /// The page it is.
    pub role: &'a str,
    /// Its values, by schema slot.
    pub values: &'a [Value],
}

struct Kept {
    role: String,
    size: (f64, f64),
    values: Vec<Value>,
    rec: Recording,
    /// The paint it was last shown in.
    seen: u64,
}

/// The rows in view painted through a theme, each one's commands kept by
/// its key while it stays in (or near) view.
#[derive(Default)]
pub struct List {
    kept: HashMap<u64, Kept>,
    frame: u64,
    recorded: u64,
}

impl List {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many rows have been recorded over the list's life.
    #[must_use]
    pub fn recorded(&self) -> u64 {
        self.recorded
    }

    /// Forget every row's commands (a new theme).
    pub fn invalidate(&mut self) {
        self.kept.clear();
    }

    /// Paint the rows of `layout` in `view` (canvas space; rows are as
    /// wide as it) scrolled to `scroll`, clipped to it, and the sticky
    /// header over them. `row` describes row `i`; it is asked only for the
    /// rows in view. A row whose page, size and values are those it was
    /// last drawn with is replayed; others are recorded. Returns the rows
    /// painted.
    pub fn paint<'r>(
        &mut self,
        theme: &Theme,
        canvas: &mut dyn Canvas,
        layout: &ListLayout,
        scroll: f64,
        view: Rect,
        mut row: impl FnMut(usize) -> Row<'r>,
    ) -> Range<usize> {
        self.frame += 1;
        let shown = layout.visible(scroll, view.height());
        canvas.push_clip_rounded(Affine::IDENTITY, &RoundedRect::from_rect(view, 0.0));
        for i in shown.clone() {
            let y = view.y0 + layout.top(i) - scroll;
            self.paint_row(
                theme,
                canvas,
                &row(i),
                (view.width(), layout.height(i)),
                (view.x0, y),
            );
        }
        if let Some((h, y)) = layout.sticky(scroll) {
            self.paint_row(
                theme,
                canvas,
                &row(h),
                (view.width(), layout.height(h)),
                (view.x0, view.y0 + y),
            );
        }
        canvas.pop();
        // Keep what was seen lately: a row scrolled just out comes back
        // without a record; one long gone is let go.
        let window = (shown.len() as u64).max(16) * 4;
        if self.kept.len() > window as usize * 2 {
            let frame = self.frame;
            self.kept.retain(|_, k| frame - k.seen <= 8);
        }
        shown
    }

    fn paint_row(
        &mut self,
        theme: &Theme,
        canvas: &mut dyn Canvas,
        row: &Row<'_>,
        size: (f64, f64),
        at: (f64, f64),
    ) {
        let kept = self.kept.entry(row.key).or_insert_with(|| Kept {
            role: String::new(),
            size: (f64::NAN, f64::NAN),
            values: Vec::new(),
            rec: Recording::new(),
            seen: 0,
        });
        let same = kept.role == row.role
            && kept.size == size
            && kept.values.len() == row.values.len()
            && kept
                .values
                .iter()
                .zip(row.values)
                .all(|(a, b)| bits_eq(a, b));
        if !same {
            kept.role.clear();
            kept.role.push_str(row.role);
            kept.size = size;
            kept.values.clear();
            kept.values.extend_from_slice(row.values);
            kept.rec.clear();
            theme.record(
                row.role,
                size,
                &kept.values,
                &mut kept.rec,
                Affine::IDENTITY,
            );
            self.recorded += 1;
        }
        kept.seen = self.frame;
        kept.rec.replay(canvas, Affine::translate(at));
    }
}

fn bits_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Missing, Value::Missing) => true,
        (Value::Num(x), Value::Num(y)) => x.to_bits() == y.to_bits(),
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Color(x), Value::Color(y)) => x == y,
        (Value::Text(x), Value::Text(y)) => x == y,
        _ => false,
    }
}
