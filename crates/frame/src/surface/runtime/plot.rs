//! Plot geometry: points in unit space → SVG path data for a node's box.
//!
//! Points are `(x, y)` with `x` 0..1 left → right and `y` 0..1 bottom →
//! top; a NaN `y` is a gap (the pen lifts). Paths are built in the slot
//! node's own coordinates, decimated to its pixel width first so a 4096-bin
//! spectrum costs no more to draw than the columns it lands on.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use crate::motion::runtime::digits::point;
use crate::surface::proto::PlotStyle;

/// What a plot or curve shows this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    /// Unit-space points, sorted by `x`.
    pub points: Arc<Vec<(f64, f64)>>,
    pub style: PlotStyle,
    /// The other edge of `Area` slots, instead of the baseline (unit
    /// space, sorted by `x`).
    pub other: Option<Arc<Vec<(f64, f64)>>>,
    /// Where `Area` slots close to (unit `y`).
    pub baseline: f64,
    /// Where `Marker` slots sit (unit space), if anywhere.
    pub marker: Option<(f64, f64)>,
    /// The paths it was drawn as.
    pub drawn: Paths,
}

/// The paths a trace was drawn as, by the box and the slot: one that shows
/// what it showed is not laid out again.
#[derive(Clone, Default)]
pub struct Paths(Arc<Mutex<Vec<(PathKey, String)>>>);

/// Line or area, and its box (and dots), by their bits.
type PathKey = (bool, [u64; 3]);

impl std::fmt::Debug for Paths {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Paths")
    }
}

/// They follow from the points: two traces are the same without them.
impl PartialEq for Paths {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Paths {
    /// More boxes than a design shows one curve in at a time.
    const MOST: usize = 8;

    fn get(&self, key: PathKey, make: impl FnOnce() -> String) -> String {
        let Ok(mut kept) = self.0.lock() else {
            return make();
        };
        if let Some((_, path)) = kept.iter().find(|(k, _)| *k == key) {
            return path.clone();
        }
        let path = make();
        if kept.len() >= Self::MOST {
            kept.clear();
        }
        kept.push((key, path.clone()));
        path
    }
}

impl Trace {
    /// Whether there is anything to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.points.iter().any(|p| p.1.is_finite())
    }

    /// Its line ([`line_path`]). A glow is a dozen strokes of one line, each
    /// of its own width: only `Dots` are drawn for a width, and the others
    /// share one path.
    #[must_use]
    pub fn line(&self, w: f64, h: f64, dot: f64) -> String {
        let dot = if self.style == PlotStyle::Dots {
            dot
        } else {
            0.0
        };
        let key = (true, [w, h, dot].map(f64::to_bits));
        (self.drawn).get(key, || line_path(&self.points, w, h, self.style, dot))
    }

    /// What is under it, or between it and the other line.
    #[must_use]
    pub fn area(&self, w: f64, h: f64) -> String {
        let key = (false, [w, h, 0.0].map(f64::to_bits));
        self.drawn.get(key, || match &self.other {
            Some(other) => between_path(&self.points, other, w, h),
            None => area_path(&self.points, w, h, self.style, self.baseline),
        })
    }
}

/// At most two points (the column's extremes, in order) per pixel column of
/// `columns`: peaks survive, the rest is redundant. Gaps are kept.
#[must_use]
pub fn decimate(points: &[(f64, f64)], columns: usize) -> Vec<(f64, f64)> {
    let columns = columns.max(1);
    if points.len() <= columns * 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(columns * 2 + 2);
    let col = |x: f64| ((x.clamp(0.0, 1.0) * columns as f64) as usize).min(columns - 1);
    let mut i = 0;
    while i < points.len() {
        let c = col(points[i].0);
        let mut lo: Option<(usize, (f64, f64))> = None;
        let mut hi: Option<(usize, (f64, f64))> = None;
        let mut gap = false;
        let start = i;
        while i < points.len() && col(points[i].0) == c {
            let p = points[i];
            if p.1.is_finite() {
                if lo.is_none_or(|(_, q)| p.1 < q.1) {
                    lo = Some((i, p));
                }
                if hi.is_none_or(|(_, q)| p.1 > q.1) {
                    hi = Some((i, p));
                }
            } else {
                gap = true;
            }
            i += 1;
        }
        match (lo, hi) {
            (Some((a, pa)), Some((b, pb))) if a != b => {
                if a < b {
                    out.extend([pa, pb]);
                } else {
                    out.extend([pb, pa]);
                }
            }
            (Some((_, p)), _) => out.push(p),
            _ => {}
        }
        if gap {
            out.push((points[start].0, f64::NAN));
        }
    }
    out
}

fn px((x, y): (f64, f64), w: f64, h: f64) -> (f64, f64) {
    (x * w, (1.0 - y.clamp(0.0, 1.0)) * h)
}

/// Runs of consecutive finite points.
fn runs(points: &[(f64, f64)]) -> impl Iterator<Item = &[(f64, f64)]> {
    points.split(|p| !p.1.is_finite()).filter(|r| !r.is_empty())
}

/// The line through `points` (a staircase for `Steps`, circles for `Dots`,
/// bars for `Bars`) in a `w × h` box.
#[must_use]
pub fn line_path(points: &[(f64, f64)], w: f64, h: f64, style: PlotStyle, dot: f64) -> String {
    let cols = match style {
        PlotStyle::Bars => (w / 3.0).max(1.0) as usize,
        PlotStyle::Dots => (w / (dot * 2.5).max(1.0)).max(1.0) as usize,
        _ => w.max(1.0).ceil() as usize,
    };
    let pts = decimate(points, cols);
    let mut d = String::with_capacity(pts.len() * 16);
    match style {
        PlotStyle::Dots => {
            for p in pts.iter().filter(|p| p.1.is_finite()) {
                let (x, y) = px(*p, w, h);
                let r = dot;
                let _ = write!(
                    d,
                    "M {:.2} {y:.2} a {r:.2} {r:.2} 0 1 0 {:.2} 0 a {r:.2} {r:.2} 0 1 0 {:.2} 0 Z ",
                    x - r,
                    2.0 * r,
                    -2.0 * r
                );
            }
        }
        PlotStyle::Bars => bars(&mut d, &pts, w, h, 0.0),
        PlotStyle::Steps => {
            for run in runs(&pts) {
                for (i, p) in run.iter().enumerate() {
                    let (x, y) = px(*p, w, h);
                    if i == 0 {
                        point(&mut d, 'M', (x, y), 2);
                    } else {
                        let _ = write!(d, "H {x:.2} V {y:.2} ");
                    }
                }
            }
        }
        PlotStyle::Line | PlotStyle::Area { .. } => {
            for run in runs(&pts) {
                for (i, p) in run.iter().enumerate() {
                    let (x, y) = px(*p, w, h);
                    point(&mut d, if i == 0 { 'M' } else { 'L' }, (x, y), 2);
                }
            }
        }
    }
    d.truncate(d.trim_end().len());
    d
}

/// The region between the line and `baseline` (unit `y`), closed.
#[must_use]
pub fn area_path(points: &[(f64, f64)], w: f64, h: f64, style: PlotStyle, baseline: f64) -> String {
    let cols = match style {
        PlotStyle::Bars => (w / 3.0).max(1.0) as usize,
        _ => w.max(1.0).ceil() as usize,
    };
    let pts = decimate(points, cols);
    let mut d = String::with_capacity(pts.len() * 16 + 64);
    if matches!(style, PlotStyle::Bars) {
        bars(&mut d, &pts, w, h, baseline);
    } else {
        let base = (1.0 - baseline.clamp(0.0, 1.0)) * h;
        for run in runs(&pts) {
            let (x0, _) = px(run[0], w, h);
            point(&mut d, 'M', (x0, base), 2);
            let mut last_y = None;
            for p in run {
                let (x, y) = px(*p, w, h);
                if matches!(style, PlotStyle::Steps)
                    && let Some(ly) = last_y
                {
                    point(&mut d, 'L', (x, ly), 2);
                }
                point(&mut d, 'L', (x, y), 2);
                last_y = Some(y);
            }
            let (xn, _) = px(run[run.len() - 1], w, h);
            point(&mut d, 'L', (xn, base), 2);
            d.push_str("Z ");
        }
    }
    d.truncate(d.trim_end().len());
    d
}

/// The part of `run` (sorted, finite) within `lo..=hi`, its ends cut there.
fn cut(run: &[(f64, f64)], lo: f64, hi: f64) -> impl DoubleEndedIterator<Item = (f64, f64)> + '_ {
    let at = |x: f64| {
        let i = run.partition_point(|p| p.0 < x).clamp(1, run.len() - 1);
        let (a, b) = (run[i - 1], run[i]);
        let span = b.0 - a.0;
        let k = if span > 0.0 { (x - a.0) / span } else { 0.0 };
        (x, a.1 + (b.1 - a.1) * k.clamp(0.0, 1.0))
    };
    let inner = run.iter().copied().filter(move |p| p.0 > lo && p.0 < hi);
    std::iter::once(at(lo))
        .chain(inner)
        .chain(std::iter::once(at(hi)))
}

/// The region between two lines, closed, wherever both are drawn.
#[must_use]
pub fn between_path(a: &[(f64, f64)], b: &[(f64, f64)], w: f64, h: f64) -> String {
    let cols = w.max(1.0).ceil() as usize;
    let (a, b) = (decimate(a, cols), decimate(b, cols));
    let mut d = String::with_capacity((a.len() + b.len()) * 16 + 64);
    for top in runs(&a).filter(|r| r.len() > 1) {
        for bottom in runs(&b).filter(|r| r.len() > 1) {
            let lo = top[0].0.max(bottom[0].0);
            let hi = top[top.len() - 1].0.min(bottom[bottom.len() - 1].0);
            if hi <= lo {
                continue;
            }
            let edge = cut(top, lo, hi).chain(cut(bottom, lo, hi).rev());
            for (i, p) in edge.enumerate() {
                let (x, y) = px(p, w, h);
                point(&mut d, if i == 0 { 'M' } else { 'L' }, (x, y), 2);
            }
            d.push_str("Z ");
        }
    }
    d.truncate(d.trim_end().len());
    d
}

/// One bar per point, from `baseline` to the point, 70% of its column.
fn bars(d: &mut String, pts: &[(f64, f64)], w: f64, h: f64, baseline: f64) {
    let n = pts.iter().filter(|p| p.1.is_finite()).count().max(1);
    let bw = (w / n as f64 * 0.7).max(1.0);
    let base = (1.0 - baseline.clamp(0.0, 1.0)) * h;
    for p in pts.iter().filter(|p| p.1.is_finite()) {
        let (x, y) = px(*p, w, h);
        let x0 = (x - bw / 2.0).clamp(0.0, (w - bw).max(0.0));
        let (top, bottom) = if y < base { (y, base) } else { (base, y) };
        if bottom - top > 0.01 {
            let _ = write!(
                d,
                "M {x0:.2} {top:.2} H {:.2} V {bottom:.2} H {x0:.2} Z ",
                x0 + bw
            );
        }
    }
}

/// `y` on a polyline sorted by `x`, interpolated at `x` (clamped to its
/// ends; `None` when it has no finite points).
#[must_use]
pub fn sample(points: &[(f64, f64)], x: f64) -> Option<f64> {
    let finite: Vec<&(f64, f64)> = points
        .iter()
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    let (first, last) = (finite.first()?, finite.last()?);
    if x <= first.0 {
        return Some(first.1);
    }
    if x >= last.0 {
        return Some(last.1);
    }
    let i = finite.partition_point(|p| p.0 < x);
    let (a, b) = (finite[i - 1], finite[i]);
    let span = b.0 - a.0;
    Some(if span <= 0.0 {
        b.1
    } else {
        a.1 + (b.1 - a.1) * (x - a.0) / span
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(style: PlotStyle) -> Trace {
        let points = (0..480).map(|i| (f64::from(i) / 479.0, 0.5 + 0.4 * f64::from(i).sin()));
        Trace {
            points: Arc::new(points.collect()),
            style,
            other: None,
            baseline: 0.0,
            marker: None,
            drawn: Paths::default(),
        }
    }

    #[test]
    fn strokes_of_every_width_share_a_lines_path() {
        let glow = trace(PlotStyle::Line);
        for weight in 1..=13 {
            let path = glow.line(400.0, 200.0, f64::from(weight));
            let alone = line_path(&glow.points, 400.0, 200.0, glow.style, f64::from(weight));
            assert_eq!(path, alone, "the path it would have by itself");
        }
        assert_eq!(glow.drawn.0.lock().unwrap().len(), 1, "written once");
    }

    #[test]
    fn dots_are_drawn_for_their_width() {
        let dots = trace(PlotStyle::Dots);
        assert_ne!(dots.line(400.0, 200.0, 2.0), dots.line(400.0, 200.0, 4.0));
    }
}
