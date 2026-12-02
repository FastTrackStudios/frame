//! One page drawn over a list the host supplies: noteheads, MIDI notes,
//! list rows, grid cells, ruler ticks.
//!
//! A [`Batch`] holds, per instance, only what differs: its values, its size,
//! where it is, and the commands it last recorded. The compiled page, its
//! layouts and the record units' kept pictures are the [`Theme`]'s, shared
//! by every instance. Changing a field the page does not read, or setting
//! one to the value it has, costs nothing; changing one it reads marks that
//! instance alone to be recorded again; moving one only moves it. A paint
//! replays each shown instance's kept commands under its transform and
//! records only the ones marked, so a steady frame allocates nothing in the
//! batch.

use kurbo::{Affine, Point, Rect};

use crate::render::canvas::{Canvas, Recording};
use crate::theme::expr::Value;
use crate::theme::runtime::compile::Theme;

/// What a [`Batch::set`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing to draw again: the same value, or a field the page does not
    /// read.
    None,
    /// Read only by the live pass: the next [`Batch::live`] shows it.
    Live,
    /// The instance is recorded again at the next [`Batch::paint`].
    Record,
}

struct Item {
    size: (f64, f64),
    at: Affine,
    values: Vec<Value>,
    /// What the last record painted, instance space.
    rec: Recording,
    dirty: bool,
    /// Its box under `at`, for culling and hit testing.
    bounds: Rect,
}

/// Instances of one role over a host's rows. See the module docs.
pub struct Batch {
    role: String,
    /// Per schema slot: 0 not read, 1 read in the record pass, 2 read only
    /// live.
    reads: Box<[u8]>,
    items: Vec<Item>,
    /// How many [`Batch::paint`] calls recorded something (for tests and
    /// counters).
    recorded: u64,
}

impl Theme {
    /// A batch of `role`'s instances, empty; `None` for an unknown role.
    #[must_use]
    pub fn batch(&self, role: &str) -> Option<Batch> {
        if !self.has_role(role) {
            return None;
        }
        let width = self.schema().names().count();
        let mut reads = vec![0u8; width].into_boxed_slice();
        for slot in self.fields_read(role) {
            if let Some(r) = usize::try_from(slot).ok().and_then(|i| reads.get_mut(i)) {
                *r = if self.schema().is_live(slot) { 2 } else { 1 };
            }
        }
        Some(Batch {
            role: role.to_owned(),
            reads,
            items: Vec::new(),
            recorded: 0,
        })
    }
}

/// Bit for bit, as the kept pictures compare.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Missing, Value::Missing) => true,
        (Value::Num(x), Value::Num(y)) => x.to_bits() == y.to_bits(),
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Color(x), Value::Color(y)) => {
            [x.r, x.g, x.b, x.a].map(f32::to_bits) == [y.r, y.g, y.b, y.a].map(f32::to_bits)
        }
        (Value::Text(x), Value::Text(y)) => x == y,
        _ => false,
    }
}

fn bounds_of(at: Affine, size: (f64, f64)) -> Rect {
    at.transform_rect_bbox(Rect::new(0.0, 0.0, size.0, size.1))
}

impl Batch {
    /// The role every instance draws.
    #[must_use]
    pub fn role(&self) -> &str {
        &self.role
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Add an instance at `size`, placed by `at` (canvas ← instance), with
    /// its values by schema slot. Returns its index.
    pub fn push(&mut self, size: (f64, f64), at: Affine, values: Vec<Value>) -> usize {
        self.items.push(Item {
            size,
            at,
            values,
            rec: Recording::new(),
            dirty: true,
            bounds: bounds_of(at, size),
        });
        self.items.len() - 1
    }

    /// Drop every instance past the first `len` (a list that got shorter).
    pub fn truncate(&mut self, len: usize) {
        self.items.truncate(len);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// One field of instance `i`. Marks it to be recorded again only when
    /// the page reads `slot` in its record pass and the value changed.
    pub fn set(&mut self, i: usize, slot: u32, value: Value) -> Change {
        let Some(item) = self.items.get_mut(i) else {
            return Change::None;
        };
        let read = usize::try_from(slot)
            .ok()
            .and_then(|s| self.reads.get(s))
            .copied()
            .unwrap_or(0);
        let Some(held) = usize::try_from(slot)
            .ok()
            .and_then(|s| item.values.get_mut(s))
        else {
            return Change::None;
        };
        if same(held, &value) {
            return Change::None;
        }
        *held = value;
        match read {
            0 => Change::None,
            2 => Change::Live,
            _ => {
                item.dirty = true;
                Change::Record
            }
        }
    }

    /// Instance `i`'s value for `slot`.
    #[must_use]
    pub fn get(&self, i: usize, slot: u32) -> Option<&Value> {
        self.items
            .get(i)
            .and_then(|it| it.values.get(usize::try_from(slot).ok()?))
    }

    /// Move instance `i`: nothing is recorded again.
    pub fn place(&mut self, i: usize, at: Affine) {
        if let Some(item) = self.items.get_mut(i) {
            item.at = at;
            item.bounds = bounds_of(at, item.size);
        }
    }

    /// Resize instance `i`: recorded again when the size changed.
    pub fn resize(&mut self, i: usize, size: (f64, f64)) {
        if let Some(item) = self.items.get_mut(i)
            && item.size != size
        {
            item.size = size;
            item.bounds = bounds_of(item.at, size);
            item.dirty = true;
        }
    }

    /// Mark every instance to be recorded again (a new theme, a mode
    /// switch).
    pub fn invalidate(&mut self) {
        for item in &mut self.items {
            item.dirty = true;
        }
    }

    /// Instance `i`'s box on the canvas.
    #[must_use]
    pub fn bounds(&self, i: usize) -> Option<Rect> {
        self.items.get(i).map(|it| it.bounds)
    }

    /// How many instances have been recorded, over the batch's life.
    #[must_use]
    pub fn recorded(&self) -> u64 {
        self.recorded
    }

    /// Paint every instance whose box meets `viewport` (canvas space) into
    /// `canvas`: the ones marked are recorded first, the rest replayed as
    /// they were. Instances outside `viewport` are neither recorded nor
    /// painted; their marks wait. Returns how many were painted.
    pub fn paint(&mut self, theme: &Theme, canvas: &mut dyn Canvas, viewport: Rect) -> usize {
        let mut shown = 0;
        for item in &mut self.items {
            if !meets(item.bounds, viewport) {
                continue;
            }
            if item.dirty {
                item.rec.clear();
                theme.record(
                    &self.role,
                    item.size,
                    &item.values,
                    &mut item.rec,
                    Affine::IDENTITY,
                );
                item.dirty = false;
                self.recorded += 1;
            }
            item.rec.replay(canvas, item.at);
            shown += 1;
        }
        shown
    }

    /// The live pass over every instance meeting `viewport`, over what
    /// [`Batch::paint`] drew.
    pub fn live(&self, theme: &Theme, canvas: &mut dyn Canvas, viewport: Rect) {
        if !theme.has_live(&self.role) {
            return;
        }
        for item in self.items.iter().filter(|it| meets(it.bounds, viewport)) {
            theme.live(&self.role, item.size, &item.values, canvas, item.at);
        }
    }

    /// The topmost instance under `point` (canvas space) with a hit target
    /// there: its index and the target's name. Later instances paint over
    /// earlier ones, so they are asked first.
    #[must_use]
    pub fn hit(&self, theme: &Theme, point: Point) -> Option<(usize, String)> {
        self.items.iter().enumerate().rev().find_map(|(i, it)| {
            if !it.bounds.contains(point) {
                return None;
            }
            let local = it.at.inverse() * point;
            theme
                .hit(&self.role, it.size, &it.values, local)
                .map(|t| (i, t))
        })
    }
}

/// Overlap, edges touching included: an instance flush with the viewport's
/// edge may antialias into it.
fn meets(a: Rect, b: Rect) -> bool {
    a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1
}
