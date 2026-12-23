//! Fitters: named functions that turn a drawn path into the items of a
//! collection (an EQ's bands, a shaper's nodes). A canvas's draw rule names
//! one ([`FitRule`](crate::surface::proto::FitRule)); an engine may register
//! its own, under a new name or in place of one of these.
//!
//! | fitter | inputs | fields of each item |
//! |---|---|---|
//! | `eq.bands` | `tolerance` (dB, default 0.5), `sample_rate` | `freq`, `gain`, `q`, `shape`, `slope_index` as `eq.response` reads them |
//! | `points` | `tolerance` (a share of the height, default 0.01) | `x`, `y` |

use std::collections::HashMap;
use std::sync::Arc;

use crate::surface::proto::{Axis, PathPoint};
use crate::surface::runtime::curves::{Biquad, Shape, eq_band_sections, slope_db};

/// What a fitter is given.
#[derive(Debug, Clone, Copy)]
pub struct FitInputs<'a> {
    /// The path, in axis units (a function's left to right).
    pub path: &'a [PathPoint],
    pub x: &'a Axis,
    pub y: &'a Axis,
    /// How many items there is room for.
    pub max: usize,
    /// The rule's `inputs`.
    pub values: &'a HashMap<String, f64>,
}

impl FitInputs<'_> {
    fn or(&self, name: &str, default: f64) -> f64 {
        self.values
            .get(name)
            .copied()
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    }
}

/// One item: its fields, by name, in engineering units.
pub type FitItem = Vec<(&'static str, f64)>;

pub type Fitter = Arc<dyn Fn(&FitInputs<'_>) -> Vec<FitItem> + Send + Sync>;

/// Named fitters.
#[derive(Clone)]
pub struct FitRegistry {
    fitters: HashMap<String, Fitter>,
}

impl std::fmt::Debug for FitRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut names: Vec<&String> = self.fitters.keys().collect();
        names.sort();
        f.debug_struct("FitRegistry")
            .field("fitters", &names)
            .finish()
    }
}

impl Default for FitRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl FitRegistry {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            fitters: HashMap::new(),
        }
    }

    #[must_use]
    pub fn builtin() -> Self {
        let mut r = Self::empty();
        r.register("eq.bands", eq_bands);
        r.register("points", points);
        r
    }

    /// Register (or replace) `name`.
    pub fn register(
        &mut self,
        name: impl Into<String>,
        f: impl Fn(&FitInputs<'_>) -> Vec<FitItem> + Send + Sync + 'static,
    ) {
        self.fitters.insert(name.into(), Arc::new(f));
    }

    /// `None` when no such fitter is registered.
    #[must_use]
    pub fn fit(&self, name: &str, inputs: &FitInputs<'_>) -> Option<Vec<FitItem>> {
        self.fitters.get(name).map(|f| f(inputs))
    }
}

// ── points ───────────────────────────────────────────────────────────────

/// `points`: the few points that keep the path's shape, the most telling
/// first until `max` or `tolerance`.
#[must_use]
pub fn points(i: &FitInputs<'_>) -> Vec<FitItem> {
    let points: Vec<(f64, f64)> = i
        .path
        .iter()
        .map(|p| (i.x.to_unit(p.x), i.y.to_unit(p.y)))
        .collect();
    let p = points.as_slice();
    if p.len() < 2 || i.max < 2 {
        return Vec::new();
    }
    let tolerance = i.or("tolerance", 0.01).max(0.0);
    let mut keep = vec![0, p.len() - 1];
    while keep.len() < i.max {
        // The point furthest from the line between its kept neighbours.
        let far = keep
            .windows(2)
            .flat_map(|w| (w[0] + 1..w[1]).map(move |k| (k, off_line(p[k], p[w[0]], p[w[1]]))))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((k, d)) if d > tolerance => {
                let at = keep.partition_point(|q| *q < k);
                keep.insert(at, k);
            }
            _ => break,
        }
    }
    keep.into_iter()
        .map(|k| vec![("x", i.path[k].x), ("y", i.path[k].y)])
        .collect()
}

fn off_line(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len <= f64::EPSILON {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len
}

// ── EQ bands ─────────────────────────────────────────────────────────────

/// Frequencies the fit is judged at.
const GRID: usize = 96;
/// How much the curve counts where nothing was drawn (it should be flat).
const UNDRAWN: f64 = 0.1;

#[derive(Debug, Clone)]
struct Band {
    shape: Shape,
    freq: f64,
    gain: f64,
    q: f64,
    slope: f64,
    db: Vec<f64>,
}

struct Target {
    hz: Vec<f64>,
    db: Vec<f64>,
    weight: Vec<f64>,
    floor: f64,
    ceiling: f64,
    rate: f64,
}

impl Target {
    /// The path read at the grid's frequencies. `None` over axes that say
    /// nothing: a side that is no number, or no room between the two.
    fn new(i: &FitInputs<'_>) -> Option<Self> {
        let rate = i.or("sample_rate", 48_000.0);
        let ends = [i.x.from_unit(0.0), i.x.from_unit(1.0)];
        let sides = [i.y.from_unit(0.0), i.y.from_unit(1.0)];
        let numbers = ends.iter().chain(&sides).all(|v| v.is_finite())
            && i.path.iter().all(|p| p.x.is_finite() && p.y.is_finite());
        if !numbers || rate <= 0.0 || ends[0] <= 0.0 || ends[1] <= ends[0] || sides[0] == sides[1] {
            return None;
        }
        let top = rate * 0.49;
        let hz: Vec<f64> = (0..GRID)
            .map(|k| i.x.from_unit(k as f64 / (GRID - 1) as f64).min(top))
            .collect();
        let (first, last) = (i.path[0].x, i.path[i.path.len() - 1].x);
        let at = |f: f64| {
            let k = i
                .path
                .partition_point(|p| p.x < f)
                .clamp(1, i.path.len() - 1);
            let (a, b) = (i.path[k - 1], i.path[k]);
            let (ua, ub) = (i.x.to_unit(a.x), i.x.to_unit(b.x));
            let t = if ub > ua {
                ((i.x.to_unit(f) - ua) / (ub - ua)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            a.y + (b.y - a.y) * t
        };
        let half = 0.5 / (GRID - 1) as f64;
        let (u0, u1) = (i.x.to_unit(first) - half, i.x.to_unit(last) + half);
        let drawn = |f: f64| (u0..=u1).contains(&i.x.to_unit(f));
        Some(Self {
            db: hz
                .iter()
                .map(|f| if drawn(*f) { at(*f) } else { 0.0 })
                .collect(),
            weight: hz
                .iter()
                .map(|f| if drawn(*f) { 1.0 } else { UNDRAWN })
                .collect(),
            // A canvas may be drawn with its low side up.
            floor: sides[0].min(sides[1]),
            ceiling: sides[0].max(sides[1]),
            hz,
            rate,
        })
    }

    fn response(&self, b: &mut Band) {
        let sections: Vec<Biquad> =
            eq_band_sections(b.shape, b.freq, b.gain, b.q, slope_db(b.slope), self.rate);
        b.db.clear();
        b.db.extend(
            self.hz
                .iter()
                .map(|f| sections.iter().map(|s| s.db_at(*f, self.rate)).sum::<f64>()),
        );
    }

    /// Mean squared miss of `sum` (dB²), what is off the graph counted at
    /// its edge.
    fn miss(&self, sum: impl Iterator<Item = f64>) -> f64 {
        let (mut e, mut w) = (0.0, 0.0);
        for ((s, d), k) in sum.zip(&self.db).zip(&self.weight) {
            e += k * (s.clamp(self.floor, self.ceiling) - d).powi(2);
            w += k;
        }
        e / w.max(1e-9)
    }

    /// The miss with `b` on top of `rest`.
    fn with(&self, rest: &[f64], b: &Band) -> f64 {
        self.miss(rest.iter().zip(&b.db).map(|(a, b)| a + b))
    }

    /// Walk one band's frequency, gain and Q to where they fit best on top
    /// of `rest`, in steps that shrink.
    fn settle(&self, rest: &[f64], b: &mut Band, passes: u32, mut step: f64) {
        let mut best = self.with(rest, b);
        let mut trial = b.clone();
        for _ in 0..passes {
            let mut moved = false;
            for k in 0..3 {
                for way in [1.0, -1.0] {
                    trial.clone_from(b);
                    match k {
                        0 => trial.freq *= 2f64.powf(way * step),
                        1 if b.shape.uses_gain() => trial.gain += way * step * 4.0,
                        2 => trial.q *= 2f64.powf(way * step),
                        _ => continue,
                    }
                    trial.freq = trial.freq.clamp(self.hz[0] * 0.5, self.rate * 0.49);
                    trial.gain = trial.gain.clamp(-30.0, 30.0);
                    trial.q = trial.q.clamp(0.1, 18.0);
                    self.response(&mut trial);
                    let miss = self.with(rest, &trial);
                    if miss < best {
                        best = miss;
                        std::mem::swap(b, &mut trial);
                        moved = true;
                    }
                }
            }
            if !moved {
                step *= 0.5;
                if step < 0.01 {
                    break;
                }
            }
        }
    }

    /// Bands worth trying on what is left over: a bell at the largest
    /// bump, a shelf or a cut at either end.
    fn candidates(&self, sum: &[f64]) -> Vec<Band> {
        let left: Vec<f64> = self
            .db
            .iter()
            .zip(sum)
            .zip(&self.weight)
            .map(|((d, s), w)| if *w < 1.0 { 0.0 } else { d - s })
            .collect();
        let band = |shape, at: usize, gain, q, slope| {
            let mut b = Band {
                shape,
                freq: self.hz[at],
                gain,
                q,
                slope,
                db: Vec::with_capacity(GRID),
            };
            self.response(&mut b);
            b
        };
        let mut out = Vec::new();
        let peak = (0..GRID)
            .max_by(|a, b| left[*a].abs().total_cmp(&left[*b].abs()))
            .unwrap_or(0);
        // As wide as the bump is at half its height.
        let half = |i: &usize| left[*i] * left[peak].signum() > left[peak].abs() / 2.0;
        let lo = (0..peak).rev().take_while(half).count();
        let hi = (peak + 1..GRID).take_while(half).count();
        let octaves = ((self.hz[(peak + hi).min(GRID - 1)] / self.hz[peak - lo]).log2()).max(0.1);
        let q = 2f64.powf(octaves / 2.0) / (2f64.powf(octaves) - 1.0) * std::f64::consts::SQRT_2;
        out.push(band(Shape::Bell, peak, left[peak], q.clamp(0.1, 18.0), 2.0));
        // Where the level at an end has fallen by half.
        let knee = |from_left: bool| {
            let end = if from_left { 0 } else { GRID - 1 };
            let level = left[end];
            let n = (0..GRID)
                .map(|i| if from_left { i } else { GRID - 1 - i })
                .take_while(|i| left[*i] * level.signum() > level.abs() / 2.0)
                .count()
                .min(GRID - 1);
            (level, if from_left { n } else { GRID - 1 - n })
        };
        for (left_end, shelf, cut) in [
            (true, Shape::LowShelf, Shape::LowCut),
            (false, Shape::HighShelf, Shape::HighCut),
        ] {
            let (level, at) = knee(left_end);
            if level.abs() < 0.2 {
                continue;
            }
            out.push(band(shelf, at, level, 0.707, 2.0));
            if level < self.floor.max(-24.0) * 0.6 {
                for slope in [2.0, 4.0, 7.0] {
                    out.push(band(cut, at, 0.0, 1.0, slope));
                }
            }
        }
        out
    }
}

/// `eq.bands`: the fewest bands (up to `max`) whose response comes within
/// `tolerance` dB of the drawn curve: the best next band is added, then all
/// of them are settled together, until another one is not worth it.
#[must_use]
pub fn eq_bands(i: &FitInputs<'_>) -> Vec<FitItem> {
    if i.path.len() < 2 {
        return Vec::new();
    }
    let Some(target) = Target::new(i) else {
        return Vec::new();
    };
    let tolerance = i.or("tolerance", 0.5).max(0.05);
    let mut bands: Vec<Band> = Vec::new();
    let mut sum = vec![0.0; GRID];
    let mut miss = target.miss(sum.iter().copied());
    while bands.len() < i.max && miss.sqrt() > tolerance {
        let mut found: Option<(f64, Band)> = None;
        for mut c in target.candidates(&sum) {
            target.settle(&sum, &mut c, 12, 0.5);
            let m = target.with(&sum, &c);
            if found.as_ref().is_none_or(|(best, _)| m < *best) {
                found = Some((m, c));
            }
        }
        let Some((m, band)) = found else { break };
        // Hardly better: more bands would only chase the hand's shake.
        if m > miss * 0.9 {
            break;
        }
        bands.push(band);
        for _ in 0..4 {
            for k in 0..bands.len() {
                let rest: Vec<f64> = (0..GRID)
                    .map(|f| {
                        bands
                            .iter()
                            .enumerate()
                            .filter(|(o, _)| *o != k)
                            .map(|(_, b)| b.db[f])
                            .sum()
                    })
                    .collect();
                target.settle(&rest, &mut bands[k], 8, 0.25);
            }
        }
        for (f, s) in sum.iter_mut().enumerate() {
            *s = bands.iter().map(|b| b.db[f]).sum();
        }
        miss = target.miss(sum.iter().copied());
    }
    bands.sort_by(|a, b| a.freq.total_cmp(&b.freq));
    bands
        .into_iter()
        .filter(|b| !b.shape.uses_gain() || b.gain.abs() > 0.05)
        .map(|b| {
            vec![
                ("freq", b.freq),
                ("gain", b.gain),
                ("q", b.q),
                ("shape", shape_index(b.shape)),
                ("slope_index", b.slope),
            ]
        })
        .collect()
}

fn shape_index(s: Shape) -> f64 {
    (0..Shape::NAMES.len())
        .map(|i| i as f64)
        .find(|i| Shape::from_index(*i) == s)
        .unwrap_or(0.0)
}
