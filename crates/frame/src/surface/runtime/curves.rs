//! Curve providers: named functions of params that `Curve` controls draw.
//!
//! A provider takes its arguments by name ([`CurveInputs`]) and returns one
//! or more [`Series`] of `(x, y)` points in engineering units (Hz and dB,
//! seconds and level). The runtime evaluates a curve only when one of its
//! inputs changes and shares the result between every control asking for
//! the same thing (an EQ graph's combined curve and its per-band curves are
//! one evaluation).
//!
//! frame ships builtins ([`CurveRegistry::builtin`]) so surfaces work
//! standalone; an engine registers its exact implementation under the same
//! name to override one.
//!
//! | provider | inputs | series |
//! |---|---|---|
//! | `eq.response` | `b{n}_freq`, `b{n}_gain`, `b{n}_q`, `b{n}_shape`, `b{n}_on`, `b{n}_used`, `b{n}_slope` (dB/oct) or `b{n}_slope_index` (0‥10: 0, 6, 12, 18, 24, 30, 36, 48, 72, 96 dB/oct, brickwall), `b{n}_dyn_range`, `stems`, `sample_rate` | `sum`, then `b1`, `b2`, …; with `stems` on, `b{n}_stem` (the band's node down to 0 dB); with a `b{n}_dyn_range`, `b{n}_dyn` (the curve at gain + range) and `b{n}_reach` (straight up or down from the one to the other at its frequency); with a `b{n}_live_gain` (how far its gain is moved now, dB), `b{n}_live` (the curve there; `b{n}_gain_now`, the gain it is at now, says the same) and, once, `live` (the sum of every band where it is now) |
//! | `comp.transfer` | `threshold`, `ratio`, `knee`, `makeup`, `mode` (0 down, 1 up, 2 expand down, 3 expand up), `range` (dB); `level` (the input now) and `reduction` (≤ 0) | `transfer`, `unity`; with a `level`, `lit` (the curve up to it) and `now` (level across at what comes out) |
//! | `dynamics.history` | the feeds `input`, `output`, `reduction` (dB) and `beats` (1 a beat, 2 a bar), a value a point, oldest first | `input`, `output`, `reduction`, `beats`, `bars` over 0..1 |
//! | `adsr.envelope` | `attack`, `decay`, `sustain` (0..1), `release`, `hold`, `curve`; playheads `v{i}_stage`, `v{i}_pos` | `envelope`, `playheads` |
//! | `filter.response` | `freq`, `q`, `kind`, `gain`, `slope`, `sample_rate` | `response` |
//! | `spectrum.collision` | the feeds `a` and `b` (spectra); `threshold` (dB both must reach, default −60), `margin` (dB apart they may be, default 12) | `overlap` (the quieter of the two where they collide, a gap elsewhere), `upper` (the louder), `amount` (0..1, how evenly matched) |
//! | `spectrum.decay` | the feed `spectrum`; how long each frequency takes to fall 60 dB, in seconds: `decay`, a number or a feed over the same kind of band, or points `d{n}_freq`, `d{n}_time` (log-spaced between them); `lines` (default 4, at most 16), `every` (seconds between them, default 0.25), `floor` (dB, default -120) | `held` (the highest the tail still is), then `tail1`, `tail2`, … (where it will be `every`, twice `every`, … later) |
//!
//! An input bound to a whole feed ([`InputSource::Feed`](crate::surface::proto::InputSource::Feed))
//! arrives in [`CurveInputs::feeds`], not among the values.
//!
//! A provider sees only the latest frame. One that shows what is still dying
//! away ([`CurveRegistry::register_ringing`]) also gets [`CurveInputs::ringing`],
//! which the runtime keeps for it.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;
use std::sync::Arc;

use crate::surface::proto::Axis;

/// One named series of `(x, y)` points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Series {
    pub name: String,
    pub points: Vec<(f64, f64)>,
}

impl Series {
    #[must_use]
    pub fn new(name: impl Into<String>, points: Vec<(f64, f64)>) -> Self {
        Self {
            name: name.into(),
            points,
        }
    }
}

/// A feed's latest frame, as a provider reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedValues {
    pub values: Arc<Vec<f64>>,
    /// The band a spectrum's bins cover (Hz, log-spaced).
    pub band: Option<(f64, f64)>,
}

/// What a spectrum has left behind: every bin's level as it dies away.
#[derive(Debug, Clone, PartialEq)]
pub struct Ringing {
    /// The levels when the last frame came.
    pub levels: FeedValues,
    /// Seconds since then.
    pub age: f64,
}

impl FeedValues {
    /// A spectrum's level around `f` Hz: the loudest bin between `lo` and
    /// `hi`, or between two bins when none is there. `None` off its band.
    #[must_use]
    pub fn level(&self, lo: f64, f: f64, hi: f64) -> Option<f64> {
        let (f_min, f_max) = self.band.filter(|(a, b)| *a > 0.0 && b > a)?;
        if !(f >= f_min && f <= f_max) || self.values.is_empty() {
            return None;
        }
        let n = self.values.len();
        let at = |f: f64| (f / f_min).ln() / (f_max / f_min).ln() * n as f64 - 0.5;
        let (a, b) = (at(lo).ceil().max(0.0) as usize, at(hi).floor());
        if b >= 0.0 && a <= b as usize && a < n {
            let bins = &self.values[a..=(b as usize).min(n - 1)];
            return bins.iter().copied().reduce(f64::max);
        }
        let p = at(f).clamp(0.0, (n - 1) as f64);
        let i = p as usize;
        let (x, y) = (self.values[i], self.values[(i + 1).min(n - 1)]);
        Some(x + (y - x) * p.fract())
    }
}

/// What a provider is evaluated with: its named arguments and the x axis
/// it is drawn over.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveInputs {
    pub values: BTreeMap<String, f64>,
    /// Whole feeds, by input name (absent until one has arrived).
    pub feeds: BTreeMap<String, FeedValues>,
    /// What the feed `spectrum` left behind, for a provider that asked for it
    /// ([`CurveRegistry::register_ringing`]).
    pub ringing: Option<Ringing>,
    pub x: Axis,
    /// How many points across the axis a smooth provider should return.
    pub samples: usize,
    /// Whether [`Self::xs`] also has the exact place of every input called
    /// `…freq`.
    pub exact: bool,
}

impl CurveInputs {
    #[must_use]
    pub fn new(x: Axis) -> Self {
        Self {
            values: BTreeMap::new(),
            feeds: BTreeMap::new(),
            ringing: None,
            x,
            samples: 256,
            exact: false,
        }
    }

    #[must_use]
    pub fn with(mut self, name: &str, v: f64) -> Self {
        self.values.insert(name.to_string(), v);
        self
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<f64> {
        self.values.get(name).copied().filter(|v| v.is_finite())
    }

    #[must_use]
    pub fn or(&self, name: &str, default: f64) -> f64 {
        self.get(name).unwrap_or(default)
    }

    /// `samples` x values evenly across the axis (in its own spacing: log
    /// for frequency).
    #[must_use]
    pub fn xs(&self) -> Vec<f64> {
        let n = self.samples.max(2);
        let mut xs: Vec<f64> = (0..n)
            .map(|i| self.x.from_unit(i as f64 / (n - 1) as f64))
            .collect();
        if self.exact {
            let (lo, hi) = (xs[0], xs[n - 1]);
            let at = self.values.iter().filter(|(k, _)| k.ends_with("freq"));
            xs.extend(at.map(|(_, v)| *v).filter(|v| *v > lo && *v < hi));
            xs.sort_by(f64::total_cmp);
            xs.dedup();
        }
        xs
    }
}

/// A curve provider.
pub type Provider = Arc<dyn Fn(&CurveInputs) -> Vec<Series> + Send + Sync>;

/// Named curve providers.
#[derive(Clone)]
pub struct CurveRegistry {
    providers: HashMap<String, Provider>,
    /// Providers that also read the clock (`time`, seconds): re-evaluated
    /// every frame (a visualizer's playhead, an LFO).
    animated: std::collections::HashSet<String>,
    /// Providers that show what a spectrum leaves behind.
    ringing: std::collections::HashSet<String>,
}

impl std::fmt::Debug for CurveRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut names: Vec<&String> = self.providers.keys().collect();
        names.sort();
        f.debug_struct("CurveRegistry")
            .field("providers", &names)
            .finish()
    }
}

impl Default for CurveRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl CurveRegistry {
    /// No providers at all.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            providers: HashMap::new(),
            animated: std::collections::HashSet::new(),
            ringing: std::collections::HashSet::new(),
        }
    }

    /// frame's builtins: `eq.response`, `comp.transfer`, `adsr.envelope`,
    /// `filter.response`.
    #[must_use]
    pub fn builtin() -> Self {
        let mut r = Self::empty();
        r.register("eq.response", eq_response);
        r.register("comp.transfer", comp_transfer);
        r.register("dynamics.history", dynamics_history);
        r.register("adsr.envelope", adsr_envelope);
        r.register("filter.response", filter_response);
        r.register("spectrum.collision", spectrum_collision);
        r.register_ringing("spectrum.decay", spectrum_decay);
        crate::surface::runtime::viz_curves::register(&mut r);
        r
    }

    /// Register (or override) `name`.
    pub fn register(
        &mut self,
        name: impl Into<String>,
        f: impl Fn(&CurveInputs) -> Vec<Series> + Send + Sync + 'static,
    ) {
        self.providers.insert(name.into(), Arc::new(f));
    }

    /// Register (or override) `name` as a provider that reads the clock:
    /// the runtime passes `time` (seconds, [`crate::surface::runtime::Runtime::set_clock`])
    /// and evaluates it every frame.
    pub fn register_animated(
        &mut self,
        name: impl Into<String>,
        f: impl Fn(&CurveInputs) -> Vec<Series> + Send + Sync + 'static,
    ) {
        let name = name.into();
        self.animated.insert(name.clone());
        self.register(name, f);
    }

    /// Register (or override) `name` as a provider that shows a spectrum dying
    /// away: the runtime keeps the levels of its feed `spectrum`, falling as
    /// [`decay_seconds`] says, and passes them as [`CurveInputs::ringing`].
    /// It is evaluated every frame while any of them still falls.
    pub fn register_ringing(
        &mut self,
        name: impl Into<String>,
        f: impl Fn(&CurveInputs) -> Vec<Series> + Send + Sync + 'static,
    ) {
        let name = name.into();
        self.ringing.insert(name.clone());
        self.register(name, f);
    }

    /// Whether `name` is shown what a spectrum leaves behind.
    #[must_use]
    pub fn is_ringing(&self, name: &str) -> bool {
        self.ringing.contains(name)
    }

    /// Whether `name` reads the clock.
    #[must_use]
    pub fn is_animated(&self, name: &str) -> bool {
        self.animated.contains(name)
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.providers.contains_key(name)
    }

    /// Evaluate `name`; `None` when no such provider is registered.
    #[must_use]
    pub fn eval(&self, name: &str, inputs: &CurveInputs) -> Option<Vec<Series>> {
        self.providers.get(name).map(|f| f(inputs))
    }
}

// ── biquads (RBJ audio EQ cookbook) ──────────────────────────────────────

/// Normalised biquad coefficients (`a0` = 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Biquad {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

/// The EQ band shapes `eq.response` knows, by option index of a band's
/// `shape` choice param.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Bell,
    LowShelf,
    HighShelf,
    LowCut,
    HighCut,
    Notch,
    BandPass,
    /// Tilts about its frequency: half the gain down below, half up above.
    TiltShelf,
    /// A gentle whole-spectrum tilt through its frequency.
    FlatTilt,
    /// Flat magnitude (phase only).
    AllPass,
}

impl Shape {
    /// Option order of a band's shape param: Bell, Low Shelf, High Shelf,
    /// Low Cut, High Cut, Notch, Band Pass, Tilt Shelf, Flat Tilt, All Pass.
    pub const NAMES: [&'static str; 10] = [
        "Bell",
        "Low Shelf",
        "High Shelf",
        "Low Cut",
        "High Cut",
        "Notch",
        "Band Pass",
        "Tilt Shelf",
        "Flat Tilt",
        "All Pass",
    ];

    /// Whether the shape has a gain (cuts, notch and all-pass don't).
    #[must_use]
    pub fn uses_gain(self) -> bool {
        !matches!(
            self,
            Self::LowCut | Self::HighCut | Self::Notch | Self::AllPass
        )
    }

    #[must_use]
    pub fn from_index(i: f64) -> Self {
        match i.round() as i64 {
            1 => Self::LowShelf,
            2 => Self::HighShelf,
            3 => Self::LowCut,
            4 => Self::HighCut,
            5 => Self::Notch,
            6 => Self::BandPass,
            7 => Self::TiltShelf,
            8 => Self::FlatTilt,
            9 => Self::AllPass,
            _ => Self::Bell,
        }
    }
}

impl Biquad {
    fn normalized(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    /// One RBJ cookbook section of `shape` at `freq` Hz, `gain` dB, `q`.
    #[must_use]
    pub fn rbj(shape: Shape, freq: f64, gain: f64, q: f64, sample_rate: f64) -> Self {
        let w0 = 2.0 * PI * (freq / sample_rate).clamp(1e-6, 0.4999);
        let (sn, cs) = w0.sin_cos();
        let q = q.max(1e-3);
        let alpha = sn / (2.0 * q);
        let a = 10f64.powf(gain / 40.0);
        let sa = 2.0 * a.sqrt() * alpha;
        match shape {
            Shape::Bell => Self::normalized(
                1.0 + alpha * a,
                -2.0 * cs,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cs,
                1.0 - alpha / a,
            ),
            Shape::LowShelf => Self::normalized(
                a * ((a + 1.0) - (a - 1.0) * cs + sa),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
                a * ((a + 1.0) - (a - 1.0) * cs - sa),
                (a + 1.0) + (a - 1.0) * cs + sa,
                -2.0 * ((a - 1.0) + (a + 1.0) * cs),
                (a + 1.0) + (a - 1.0) * cs - sa,
            ),
            Shape::HighShelf => Self::normalized(
                a * ((a + 1.0) + (a - 1.0) * cs + sa),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
                a * ((a + 1.0) + (a - 1.0) * cs - sa),
                (a + 1.0) - (a - 1.0) * cs + sa,
                2.0 * ((a - 1.0) - (a + 1.0) * cs),
                (a + 1.0) - (a - 1.0) * cs - sa,
            ),
            Shape::LowCut => Self::normalized(
                (1.0 + cs) / 2.0,
                -(1.0 + cs),
                (1.0 + cs) / 2.0,
                1.0 + alpha,
                -2.0 * cs,
                1.0 - alpha,
            ),
            Shape::HighCut => Self::normalized(
                (1.0 - cs) / 2.0,
                1.0 - cs,
                (1.0 - cs) / 2.0,
                1.0 + alpha,
                -2.0 * cs,
                1.0 - alpha,
            ),
            Shape::Notch => {
                Self::normalized(1.0, -2.0 * cs, 1.0, 1.0 + alpha, -2.0 * cs, 1.0 - alpha)
            }
            Shape::BandPass => {
                Self::normalized(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cs, 1.0 - alpha)
            }
            Shape::AllPass => Self::normalized(
                1.0 - alpha,
                -2.0 * cs,
                1.0 + alpha,
                1.0 + alpha,
                -2.0 * cs,
                1.0 - alpha,
            ),
            // Tilts are built from shelves in `band_sections`.
            Shape::TiltShelf | Shape::FlatTilt => {
                Self::rbj(Shape::HighShelf, freq, gain, q, sample_rate)
            }
        }
    }

    /// A first-order (6 dB/oct) low-pass (`high = false`) or high-pass
    /// section, bilinear-transformed.
    #[must_use]
    pub fn first_order(high: bool, freq: f64, sample_rate: f64) -> Self {
        let k = (PI * (freq / sample_rate).clamp(1e-6, 0.4999)).tan();
        let a1 = (k - 1.0) / (k + 1.0);
        if high {
            Self {
                b0: 1.0 / (1.0 + k),
                b1: -1.0 / (1.0 + k),
                b2: 0.0,
                a1,
                a2: 0.0,
            }
        } else {
            Self {
                b0: k / (1.0 + k),
                b1: k / (1.0 + k),
                b2: 0.0,
                a1,
                a2: 0.0,
            }
        }
    }

    /// Magnitude in dB at `freq` Hz.
    #[must_use]
    pub fn db_at(&self, freq: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * freq / sample_rate;
        let phi = (w / 2.0).sin().powi(2);
        let Self { b0, b1, b2, a1, a2 } = *self;
        let num = (b0 + b1 + b2).powi(2) - 4.0 * (b0 * b1 + 4.0 * b0 * b2 + b1 * b2) * phi
            + 16.0 * b0 * b2 * phi * phi;
        let den =
            (1.0 + a1 + a2).powi(2) - 4.0 * (a1 + 4.0 * a2 + a1 * a2) * phi + 16.0 * a2 * phi * phi;
        if den <= 0.0 || num <= 0.0 {
            return -120.0;
        }
        (10.0 * (num / den).log10()).max(-120.0)
    }
}

/// The sections of one filter band, by the textbook (cuts cascade
/// Butterworth sections to their slope; a 12 dB/oct cut keeps the band's own
/// Q as its resonance; bells and notches take their Q as the RBJ Q) — what
/// `filter.response` draws. An EQ band is [`eq_band_sections`].
#[must_use]
pub fn band_sections(
    shape: Shape,
    freq: f64,
    gain: f64,
    q: f64,
    slope_db: f64,
    sample_rate: f64,
) -> Vec<Biquad> {
    match shape {
        Shape::LowCut | Shape::HighCut => {
            let high = shape == Shape::LowCut;
            let order = ((slope_db / 6.0).round() as i64).clamp(1, 16) as usize;
            if order == 2 {
                return vec![Biquad::rbj(shape, freq, 0.0, q, sample_rate)];
            }
            let mut out: Vec<Biquad> = (0..order / 2)
                .map(|k| {
                    let theta = (order - 2 * k - 1) as f64 * PI / (2 * order) as f64;
                    Biquad::rbj(shape, freq, 0.0, 1.0 / (2.0 * theta.cos()), sample_rate)
                })
                .collect();
            if order % 2 == 1 {
                out.push(Biquad::first_order(high, freq, sample_rate));
            }
            out
        }
        // Half the gain down below the frequency, half up above.
        Shape::TiltShelf => vec![
            Biquad::rbj(Shape::LowShelf, freq, -gain / 2.0, q, sample_rate),
            Biquad::rbj(Shape::HighShelf, freq, gain / 2.0, q, sample_rate),
        ],
        // The same, spread across the spectrum.
        Shape::FlatTilt => vec![
            Biquad::rbj(Shape::LowShelf, freq, -gain / 2.0, 0.3, sample_rate),
            Biquad::rbj(Shape::HighShelf, freq, gain / 2.0, 0.3, sample_rate),
        ],
        _ => vec![Biquad::rbj(shape, freq, gain, q, sample_rate)],
    }
}

/// The sections of one EQ band with the band's Q in Pro-Q's sense — which is
/// processor's `eq-dsp`, what signal's rig (and FTS EQ) designs and draws:
///
/// - a cut's Q scales its most resonant Butterworth section, and `Q = 1` is
///   Butterworth (`cascade_qs`: analog damping `√2 / (Q_natural · Q)`), so
///   the default 0.707 is a gentler knee, 6 dB down at the corner;
/// - a bell's and a notch's section runs at `Q / √2` (`bell_s2_proq4`,
///   `notch`), so 0.707 is a broad Q-0.5 bell.
///
/// Shelves and the rest are [`band_sections`]'s.
#[must_use]
pub fn eq_band_sections(
    shape: Shape,
    freq: f64,
    gain: f64,
    q: f64,
    slope_db: f64,
    sample_rate: f64,
) -> Vec<Biquad> {
    match shape {
        Shape::LowCut | Shape::HighCut => {
            let high = shape == Shape::LowCut;
            let order = ((slope_db / 6.0).round() as i64).clamp(1, 16) as usize;
            let mut out: Vec<Biquad> = (0..order / 2)
                .map(|k| {
                    let theta = (order - 2 * k - 1) as f64 * PI / (2 * order) as f64;
                    // The first section is the most resonant (θ largest).
                    let user = if k == 0 { q.max(1e-3) } else { 1.0 };
                    Biquad::rbj(shape, freq, 0.0, user / (2.0 * theta.cos()), sample_rate)
                })
                .collect();
            if order % 2 == 1 {
                out.push(Biquad::first_order(high, freq, sample_rate));
            }
            out
        }
        Shape::Bell | Shape::Notch => vec![Biquad::rbj(
            shape,
            freq,
            gain,
            q * std::f64::consts::FRAC_1_SQRT_2,
            sample_rate,
        )],
        _ => band_sections(shape, freq, gain, q, slope_db, sample_rate),
    }
}

/// dB/oct of slope index `i` (a cut's slope choice): 0, 6, 12, 18, 24, 30,
/// 36, 48, 72, 96, and brickwall (drawn as 96 steeper still).
#[must_use]
pub fn slope_db(index: f64) -> f64 {
    const DB: [f64; 11] = [
        6.0, 6.0, 12.0, 18.0, 24.0, 30.0, 36.0, 48.0, 72.0, 96.0, 96.0,
    ];
    DB[(index.max(0.0).round() as usize).min(10)]
}

/// The band numbers `b{n}_…` inputs name, ascending.
fn bands(inputs: &CurveInputs) -> Vec<u32> {
    let mut out: Vec<u32> = inputs
        .values
        .keys()
        .filter_map(|k| {
            k.strip_prefix('b')?
                .split_once('_')
                .and_then(|(n, _)| n.parse().ok())
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// `eq.response`: every band's magnitude (dB) over the x axis, and their
/// sum. Series `sum`, then `b{n}` per band — empty for a band that's off.
#[must_use]
pub fn eq_response(inputs: &CurveInputs) -> Vec<Series> {
    let sr = inputs.or("sample_rate", 48_000.0);
    let xs = inputs.xs();
    let mut sum = vec![0.0; xs.len()];
    let mut out = vec![Series::default()];
    let mut extra = Vec::new();
    let stems = inputs.or("stems", 0.0) >= 0.5;
    // How far the sum is moved by the bands that are moving.
    let mut moved: Option<Vec<f64>> = None;
    for n in bands(inputs) {
        let arg = |k: &str| inputs.get(&format!("b{n}_{k}"));
        let on = arg("on").is_none_or(|v| v >= 0.5) && arg("used").is_none_or(|v| v >= 0.5);
        let name = format!("b{n}");
        let Some(freq) = arg("freq").filter(|_| on) else {
            out.push(Series::new(name.clone(), Vec::new()));
            if stems {
                extra.push(Series::new(format!("{name}_stem"), Vec::new()));
            }
            if arg("dyn_range").is_some() {
                extra.push(Series::new(format!("{name}_dyn"), Vec::new()));
                extra.push(Series::new(format!("{name}_reach"), Vec::new()));
            }
            if arg("live_gain").or(arg("gain_now")).is_some() {
                extra.push(Series::new(format!("{name}_live"), Vec::new()));
            }
            continue;
        };
        let shape = Shape::from_index(arg("shape").unwrap_or(0.0));
        let slope = arg("slope_index").map_or_else(|| arg("slope").unwrap_or(12.0), slope_db);
        let (gain, q) = (arg("gain").unwrap_or(0.0), arg("q").unwrap_or(0.707));
        let sections = eq_band_sections(shape, freq, gain, q, slope, sr);
        let db = |f: f64| sections.iter().map(|s| s.db_at(f, sr)).sum::<f64>();
        let pts: Vec<(f64, f64)> = xs.iter().map(|&f| (f, db(f))).collect();
        for (acc, (_, db)) in sum.iter_mut().zip(&pts) {
            *acc += db;
        }
        if let Some(by) = arg("live_gain").or_else(|| Some(arg("gain_now")? - gain)) {
            let by = if shape.uses_gain() { by } else { 0.0 };
            let there = eq_band_sections(shape, freq, gain + by, q, slope, sr);
            let live: Vec<(f64, f64)> = xs
                .iter()
                .map(|&f| (f, there.iter().map(|s| s.db_at(f, sr)).sum::<f64>()))
                .collect();
            let moved = moved.get_or_insert_with(|| vec![0.0; xs.len()]);
            for ((m, (_, to)), (_, from)) in moved.iter_mut().zip(&live).zip(&pts) {
                *m += to - from;
            }
            extra.push(Series::new(format!("{name}_live"), live));
        }
        out.push(Series::new(name.clone(), pts));
        if stems {
            let at = db(freq);
            // From the node (its gain) to 0 dB, as processor's graph draws it
            // (`paint_connecting_lines`), when the band does anything there.
            let stem = if at.abs() > 0.1 && gain.abs() > 1e-9 {
                vec![(freq, 0.0), (freq, gain)]
            } else {
                Vec::new()
            };
            extra.push(Series::new(format!("{name}_stem"), stem));
        }
        if let Some(range) = arg("dyn_range") {
            let (pts, reach) = if range.abs() >= 0.05 && shape.uses_gain() {
                let far = eq_band_sections(shape, freq, gain + range, q, slope, sr);
                let far = |f: f64| far.iter().map(|s| s.db_at(f, sr)).sum::<f64>();
                let reach = vec![(freq, db(freq)), (freq, far(freq))];
                (xs.iter().map(|&f| (f, far(f))).collect(), reach)
            } else {
                (Vec::new(), Vec::new())
            };
            extra.push(Series::new(format!("{name}_dyn"), pts));
            extra.push(Series::new(format!("{name}_reach"), reach));
        }
    }
    if let Some(moved) = moved {
        let live = sum.iter().zip(moved).map(|(s, m)| s + m);
        extra.push(Series::new("live", xs.iter().copied().zip(live).collect()));
    }
    out[0] = Series::new("sum", xs.iter().copied().zip(sum).collect());
    out.extend(extra);
    out
}

/// `spectrum.collision`: where two spectra fight for the same room.
#[must_use]
pub fn spectrum_collision(inputs: &CurveInputs) -> Vec<Series> {
    let (Some(a), Some(b)) = (inputs.feeds.get("a"), inputs.feeds.get("b")) else {
        return ["overlap", "upper", "amount"]
            .map(|n| Series::new(n, Vec::new()))
            .into();
    };
    let threshold = inputs.or("threshold", -60.0);
    let margin = inputs.or("margin", 12.0).max(1e-6);
    let xs = inputs.xs();
    let mut out: [Vec<(f64, f64)>; 3] = std::array::from_fn(|_| Vec::with_capacity(xs.len()));
    for (i, &f) in xs.iter().enumerate() {
        // Every bin counts once: up to halfway to each neighbour.
        let lo = if i > 0 { (xs[i - 1] * f).sqrt() } else { f };
        let hi = xs.get(i + 1).map_or(f, |n| (n * f).sqrt());
        let both = a.level(lo, f, hi).zip(b.level(lo, f, hi));
        let hit = both.filter(|(a, b)| a.min(*b) >= threshold && (a - b).abs() < margin);
        let (low, high, amount) = hit.map_or((f64::NAN, f64::NAN, 0.0), |(a, b)| {
            (a.min(b), a.max(b), 1.0 - (a - b).abs() / margin)
        });
        for (s, v) in out.iter_mut().zip([low, high, amount]) {
            s.push((f, v));
        }
    }
    let [overlap, upper, amount] = out;
    vec![
        Series::new("overlap", overlap),
        Series::new("upper", upper),
        Series::new("amount", amount),
    ]
}

/// How long a tail at `f` Hz takes to fall 60 dB, seconds: the input `decay`
/// (a feed over a band, or a number), else the points `d{n}_freq`,
/// `d{n}_time`, else 1.
pub struct DecayTimes<'a> {
    feed: Option<&'a FeedValues>,
    /// (ln Hz, ln seconds), rising.
    points: Vec<(f64, f64)>,
    flat: f64,
}

/// See [`DecayTimes`].
#[must_use]
pub fn decay_seconds(inputs: &CurveInputs) -> DecayTimes<'_> {
    let mut points: Vec<(f64, f64)> = (1..)
        .map_while(|n| {
            let f = inputs.get(&format!("d{n}_freq"))?;
            let t = inputs.get(&format!("d{n}_time"))?;
            Some((f.max(1e-3).ln(), t.max(1e-4).ln()))
        })
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    DecayTimes {
        feed: inputs.feeds.get("decay"),
        points,
        flat: inputs.or("decay", 1.0),
    }
}

impl DecayTimes<'_> {
    #[must_use]
    pub fn at(&self, f: f64) -> f64 {
        if let Some(feed) = self.feed {
            // Past its ends the band's end holds.
            let f = feed.band.map_or(f, |(lo, hi)| f.clamp(lo, hi));
            return feed.level(f, f, f).filter(|t| !t.is_nan()).unwrap_or(0.0);
        }
        let (Some(first), Some(last)) = (self.points.first(), self.points.last()) else {
            return self.flat;
        };
        let x = f.max(1e-3).ln();
        if x <= first.0 {
            return first.1.exp();
        }
        self.points
            .windows(2)
            .find(|w| x < w[1].0)
            .map_or(last.1, |w| {
                w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / (w[1].0 - w[0].0)
            })
            .exp()
    }
}

/// `level` after falling for `s` seconds, 60 dB every `decay` (none: at once).
#[must_use]
pub fn fallen(level: f64, s: f64, decay: f64) -> f64 {
    if s <= 0.0 {
        level
    } else if decay > 0.0 {
        level - 60.0 * s / decay
    } else {
        f64::NEG_INFINITY
    }
}

/// A level as a tail takes it: one that is no number (an engine that divided
/// by nothing) is silence, or it would ring for ever.
pub(crate) fn heard(level: f64) -> f64 {
    if level < f64::INFINITY {
        level
    } else {
        f64::NEG_INFINITY
    }
}

/// `spectrum.decay`: a spectrum's tail dying away, each frequency at its own
/// rate. `held` is the loudest of the live level and what is left of every
/// earlier one; `tail{k}` is where that will be `k` × `every` seconds later.
#[must_use]
pub fn spectrum_decay(inputs: &CurveInputs) -> Vec<Series> {
    let lines = inputs.or("lines", 4.0).round().clamp(0.0, 16.0) as usize;
    let every = inputs.or("every", 0.25).max(0.0);
    let floor = inputs.or("floor", TAIL_FLOOR);
    let names = std::iter::once("held".to_owned()).chain((1..=lines).map(|k| format!("tail{k}")));
    let Some(live) = inputs.feeds.get("spectrum") else {
        return names.map(|n| Series::new(n, Vec::new())).collect();
    };
    let decay = decay_seconds(inputs);
    let xs = inputs.xs();
    let mut out: Vec<Series> = names
        .map(|n| Series::new(n, Vec::with_capacity(xs.len())))
        .collect();
    for (i, &f) in xs.iter().enumerate() {
        let lo = if i > 0 { (xs[i - 1] * f).sqrt() } else { f };
        let hi = xs.get(i + 1).map_or(f, |n| (n * f).sqrt());
        let t = decay.at(f);
        let left = inputs
            .ringing
            .as_ref()
            .and_then(|r| Some(fallen(r.levels.level(lo, f, hi)?, r.age, t)));
        let now = live.level(lo, f, hi).map(heard);
        let held = now.map(|v| left.map_or(v, |l| v.max(l)));
        for (k, s) in out.iter_mut().enumerate() {
            let y = held.map_or(f64::NAN, |h| fallen(h, k as f64 * every, t).max(floor));
            s.points.push((f, y));
        }
    }
    out
}

/// Where a tail has ended, dB, unless the input `floor` says otherwise.
pub(crate) const TAIL_FLOOR: f64 = -120.0;

/// What a stage of dynamics does to a level `x` dB, before any makeup:
/// `mode` 0 turns down what is over the threshold, 1 turns up what is under
/// it, 2 turns down what is under it, 3 turns up what is over it; never by
/// more than `range` dB. The knee is soft (Giannoulis, Massberg & Reiss).
#[must_use]
pub fn dynamics_gain(
    mode: usize,
    x: f64,
    threshold: f64,
    ratio: f64,
    knee: f64,
    range: f64,
) -> f64 {
    let (r, knee) = (ratio.max(1.0), knee.max(0.0));
    let over = if matches!(mode, 0 | 3) {
        x - threshold
    } else {
        threshold - x
    };
    let slope = if mode < 2 { 1.0 - 1.0 / r } else { r - 1.0 };
    let by = if knee > 0.0 && (2.0 * over).abs() <= knee {
        slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        slope * over.max(0.0)
    };
    let by = by.min(range.max(0.0));
    if matches!(mode, 0 | 2) {
        x - by
    } else {
        x + by
    }
}

/// `comp.transfer`: output level against input level. Series `transfer`
/// and `unity` (the 1:1 diagonal, for reference); with a `level` (the input
/// now), `lit` (the curve up to it) and `now` (level across at what comes
/// out: `level` less the `reduction`, ≤ 0, or where the curve has it).
#[must_use]
pub fn comp_transfer(inputs: &CurveInputs) -> Vec<Series> {
    let mode = inputs.or("mode", 0.0).round().clamp(0.0, 3.0) as usize;
    let (t, r, k, m) = (
        inputs.or("threshold", -18.0),
        inputs.or("ratio", 4.0),
        inputs.or("knee", 6.0),
        inputs.or("makeup", 0.0),
    );
    let range = inputs.or("range", f64::INFINITY);
    let gain = |x: f64| m + dynamics_gain(mode, x, t, r, k, range);
    let xs = inputs.xs();
    let mut out = vec![
        Series::new("transfer", xs.iter().map(|&x| (x, gain(x))).collect()),
        Series::new("unity", xs.iter().map(|&x| (x, x)).collect()),
    ];
    if let Some(level) = inputs.get("level") {
        let lit = xs.iter().copied().filter(|x| *x < level).chain([level]);
        out.push(Series::new("lit", lit.map(|x| (x, gain(x))).collect()));
        let at = inputs
            .get("reduction")
            .map_or_else(|| gain(level), |by| level + by);
        let ends = [xs.first(), xs.last()].into_iter().flatten();
        out.push(Series::new("now", ends.map(|&x| (x, at)).collect()));
    }
    out
}

/// `dynamics.history`: what went in, what came out and the gain between
/// (dB), over the last while. The feeds `input`, `output` and `reduction`
/// (≤ 0) hold as many points each, the oldest first; `beats` says where a
/// beat (1) and a bar (2) began. Series of the same names from 0 to 1 across,
/// then `beats` and `bars`, upright lines through any level.
#[must_use]
pub fn dynamics_history(inputs: &CurveInputs) -> Vec<Series> {
    const FAR: f64 = 1e4;
    let feed = |name: &str| {
        inputs
            .feeds
            .get(name)
            .map_or(&[][..], |f| f.values.as_slice())
    };
    let across = |i: usize, n: usize| i as f64 / (n.max(2) - 1) as f64;
    let line = |name: &str| {
        let values = feed(name);
        let points = values.iter().enumerate();
        Series::new(
            name,
            points.map(|(i, v)| (across(i, values.len()), *v)).collect(),
        )
    };
    let upright = |name: &str, kind: f64| {
        let values = feed("beats");
        let begun = values.iter().enumerate().filter(|(_, v)| **v == kind);
        let points = begun.flat_map(|(i, _)| {
            let x = across(i, values.len());
            [(x, -FAR), (x, FAR), (x, f64::NAN)]
        });
        Series::new(name, points.collect())
    };
    vec![
        line("input"),
        line("output"),
        line("reduction"),
        upright("beats", 1.0),
        upright("bars", 2.0),
    ]
}

/// Progress `p` (0..1) through an envelope segment, bent by `curve`: 0 is a
/// straight line, positive moves fast first (an analog RC charge), negative
/// slow first.
#[must_use]
pub fn bend(p: f64, curve: f64) -> f64 {
    const K: f64 = 5.0;
    let p = p.clamp(0.0, 1.0);
    let c = -curve.clamp(-1.0, 1.0) * K;
    if c.abs() < 1e-6 {
        p
    } else {
        (c * p).exp_m1() / c.exp_m1()
    }
}

/// `adsr.envelope`: level (0..1) over time (s) — attack to full, decay to
/// `sustain`, held for `hold` s (drawn only; default 0.5), release to 0.
/// `curve` bends every segment (default 0.5).
#[must_use]
pub fn adsr_envelope(inputs: &CurveInputs) -> Vec<Series> {
    let a = inputs.or("attack", 0.01).max(0.0);
    let d = inputs.or("decay", 0.2).max(0.0);
    let s = inputs.or("sustain", 0.7).clamp(0.0, 1.0);
    let h = inputs.or("hold", 0.5).max(0.0);
    let r = inputs.or("release", 0.3).max(0.0);
    let c = inputs.or("curve", 0.5);
    let per = (inputs.samples / 3).max(8);
    let mut pts = vec![(0.0, 0.0)];
    let seg = |pts: &mut Vec<(f64, f64)>, t0: f64, len: f64, from: f64, to: f64| {
        for i in 1..=per {
            let p = i as f64 / per as f64;
            pts.push((t0 + len * p, from + (to - from) * bend(p, c)));
        }
    };
    seg(&mut pts, 0.0, a, 0.0, 1.0);
    seg(&mut pts, a, d, 1.0, s);
    pts.push((a + d + h, s));
    seg(&mut pts, a + d + h, r, s, 0.0);
    // Playheads: voice `i` in stage `v{i}_stage` (0 A, 1 D, 2 S, 3 R; −1
    // idle), `v{i}_pos` of the way through it — on the curve.
    let starts = [(0.0, a), (a, d), (a + d, h), (a + d + h, r)];
    let mut heads: Vec<(f64, f64)> = (0..64)
        .map_while(|i| {
            Some((
                inputs.get(&format!("v{i}_stage"))?,
                inputs.or(&format!("v{i}_pos"), 0.0),
            ))
        })
        .filter(|(stage, _)| *stage >= -0.5)
        .filter_map(|(stage, pos)| {
            let (t0, len) = *starts.get(stage.round() as usize)?;
            let t = t0 + len * pos.clamp(0.0, 1.0);
            Some((t, crate::surface::runtime::plot::sample(&pts, t)?))
        })
        .collect();
    heads.sort_by(|p, q| p.0.total_cmp(&q.0));
    vec![
        Series::new("envelope", pts),
        Series::new("playheads", heads),
    ]
}

/// `filter.response`: one filter's magnitude (dB). `kind` 0 low-pass,
/// 1 high-pass, 2 band-pass, 3 notch, 4 bell (`gain`); `slope` dB/oct for
/// the low/high-pass (default 12).
#[must_use]
pub fn filter_response(inputs: &CurveInputs) -> Vec<Series> {
    let sr = inputs.or("sample_rate", 48_000.0);
    let freq = inputs.or("freq", 1000.0);
    let q = inputs.or("q", std::f64::consts::FRAC_1_SQRT_2);
    let shape = match inputs.or("kind", 0.0).round() as i64 {
        1 => Shape::LowCut,
        2 => Shape::BandPass,
        3 => Shape::Notch,
        4 => Shape::Bell,
        _ => Shape::HighCut,
    };
    let sections = band_sections(
        shape,
        freq,
        inputs.or("gain", 0.0),
        q,
        inputs.or("slope", 12.0),
        sr,
    );
    let pts = inputs
        .xs()
        .into_iter()
        .map(|f| (f, sections.iter().map(|s| s.db_at(f, sr)).sum()))
        .collect();
    vec![Series::new("response", pts)]
}
