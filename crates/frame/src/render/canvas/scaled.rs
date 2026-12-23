//! A page's recording as a function of its size: drawn at any width and
//! height without laying it out or recording it again.
//!
//! A host that draws one page at many sizes (an item on a lane at every
//! zoom, a row at every height) pays a layout and a recording for each new
//! size. Over a span of sizes where the page's structure doesn't change
//! (the same nodes shown, in the same order, with the same paints), every
//! number in its recording — a rect's edges, a path's points, a transform's
//! offset, where a line of text sits and how wide its box is — moves in
//! proportion to the size: a node pinned left stays put, one pinned right
//! moves with the width, one that stretches grows with it, one centred moves
//! at half the rate. [`Scaled::fit`] records the page at three sizes, checks
//! that the recordings have one structure, solves each number as
//! `a + b·width + c·height`, and checks the solution against a fourth
//! recording. [`Scaled::replay_at`] then draws the page at any size in the
//! span: arithmetic on the numbers, no layout, no text shaped.
//!
//! Text is the exception: a line cut to its box (`truncate`) is cut again
//! for the width it's drawn at, from its whole text ([`super::TextCut`]),
//! and its outlines come from the font's line cache, so a name stays crisp
//! and never stretches.

use std::sync::Arc;

use kurbo::{Affine, BezPath, PathEl, Point, Rect, RoundedRect, RoundedRectRadii, Stroke};
use peniko::{Brush, Fill};

use super::canvas::{Canvas, Cmd, Recording, TextAlign, TextRun};
use super::text::Font;

/// A number as a function of the size it's drawn at: `a + w·width + h·height`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lin {
    pub a: f64,
    pub w: f64,
    pub h: f64,
}

impl Lin {
    /// The number at `size`.
    #[must_use]
    pub fn at(&self, (width, height): (f64, f64)) -> f64 {
        self.a + self.w * width + self.h * height
    }

    /// The function that gives `n0` at `s0`, `n1` at `s1` (another width,
    /// the same height) and `n2` at `s2` (the first width, another height).
    #[must_use]
    pub fn fit(
        (n0, n1, n2): (f64, f64, f64),
        (s0, s1, s2): ((f64, f64), (f64, f64), (f64, f64)),
    ) -> Lin {
        let w = if (s1.0 - s0.0).abs() > f64::EPSILON {
            (n1 - n0) / (s1.0 - s0.0)
        } else {
            0.0
        };
        let h = if (s2.1 - s0.1).abs() > f64::EPSILON {
            (n2 - n0) / (s2.1 - s0.1)
        } else {
            0.0
        };
        // Constant where it didn't move: exactly, so it stays bit-equal.
        let (w, h) = (
            if w.abs() < 1e-9 { 0.0 } else { w },
            if h.abs() < 1e-9 { 0.0 } else { h },
        );
        Lin {
            a: n0 - w * s0.0 - h * s0.1,
            w,
            h,
        }
    }
}

/// How far a fitted number may miss the recording that checks it, pixels.
const TOLERANCE: f64 = 0.02;

/// The most inputs a page can be fitted over ([`Scaled::fit_with`]).
pub const INPUTS: usize = 4;

/// A number as a function of the inputs: `a + Σ k[i]·input[i]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinN {
    pub a: f64,
    pub k: [f64; INPUTS],
}

impl LinN {
    /// Whether it's the same at any inputs.
    #[must_use]
    pub fn constant(&self) -> bool {
        self.k.iter().all(|k| *k == 0.0)
    }

    /// The number at `inputs`.
    #[must_use]
    pub fn at(&self, inputs: &[f64]) -> f64 {
        self.a + self.k.iter().zip(inputs).map(|(k, x)| k * x).sum::<f64>()
    }
}

/// A page's recording over a span of sizes ([`Scaled::fit`]), or of any few
/// inputs ([`Scaled::fit_with`]: its width, height and fades).
#[derive(Debug, Clone)]
pub struct Scaled {
    /// The first recording: its structure and every value that isn't a
    /// number of the inputs.
    template: Vec<Cmd>,
    /// Each number in it, in visiting order, as a function of the inputs.
    numbers: Arc<[LinN]>,
}

impl Scaled {
    /// `samples` recorded at sizes `s0`, `s1` (another width) and `s2`
    /// (another height), checked against `check`: the recording as a
    /// function of its size, or none when their structures differ (a node
    /// shown at one size and not another, a path with other segments) or
    /// the numbers don't follow the size in proportion.
    #[must_use]
    pub fn fit(
        samples: [((f64, f64), &Recording); 3],
        check: ((f64, f64), &Recording),
    ) -> Option<Scaled> {
        let [(s0, r0), (s1, r1), (s2, r2)] = samples;
        let (s3, r3) = check;
        Scaled::fit_with(
            (&[s0.0, s0.1], r0),
            &[(&[s1.0, s1.1], r1), (&[s2.0, s2.1], r2)],
            (&[s3.0, s3.1], r3),
        )
    }

    /// [`Scaled::fit`] over any few inputs (at most [`INPUTS`]): `base`
    /// recorded at its inputs; each of `moved` at the base's inputs with
    /// the one input of its place changed; checked against `check`, at any
    /// inputs. Each number in the recording solved as `a + Σ k·input`.
    #[must_use]
    pub fn fit_with(
        base: (&[f64], &Recording),
        moved: &[(&[f64], &Recording)],
        check: (&[f64], &Recording),
    ) -> Option<Scaled> {
        let (b, r0) = base;
        if b.len() > INPUTS || moved.len() != b.len() {
            return None;
        }
        let all: Vec<&Recording> = std::iter::once(r0)
            .chain(moved.iter().map(|(_, r)| *r))
            .chain(std::iter::once(check.1))
            .collect();
        if all.iter().any(|r| r.cmds.len() != r0.cmds.len()) {
            return None;
        }
        for i in 0..r0.cmds.len() {
            if all[1..]
                .iter()
                .any(|r| !same_shape(&r0.cmds[i], &r.cmds[i]))
            {
                return None;
            }
        }
        let numbers_of = |r: &Recording| {
            let mut out = Vec::new();
            for cmd in &r.cmds {
                visit(cmd, &mut |n| out.push(n));
            }
            out
        };
        let n0 = numbers_of(r0);
        let ns: Vec<Vec<f64>> = moved.iter().map(|(_, r)| numbers_of(r)).collect();
        let nc = numbers_of(check.1);
        if ns
            .iter()
            .map(Vec::len)
            .chain(std::iter::once(nc.len()))
            .any(|len| len != n0.len())
        {
            return None;
        }
        let numbers: Vec<LinN> = (0..n0.len())
            .map(|i| {
                let mut k = [0.0; INPUTS];
                for (d, ((inputs, _), n)) in moved.iter().zip(&ns).enumerate() {
                    let step = inputs[d] - b[d];
                    let slope = if step.abs() > f64::EPSILON {
                        (n[i] - n0[i]) / step
                    } else {
                        0.0
                    };
                    // Constant where it didn't move: exactly, so it stays bit-equal.
                    k[d] = if slope.abs() < 1e-9 { 0.0 } else { slope };
                }
                let a = n0[i] - k.iter().zip(b).map(|(k, x)| k * x).sum::<f64>();
                LinN { a, k }
            })
            .collect();
        if numbers
            .iter()
            .zip(&nc)
            .any(|(lin, seen)| (lin.at(check.0) - seen).abs() > TOLERANCE)
        {
            return None;
        }
        Some(Scaled {
            template: r0.cmds.clone(),
            numbers: numbers.into(),
        })
    }

    /// How many calls a replay makes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.template.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.template.is_empty()
    }

    /// The page drawn at `size` into `canvas` under `transform`, its lines
    /// of text set in `font` (cut again for the width they're drawn at).
    pub fn replay_at(
        &self,
        canvas: &mut (impl Canvas + ?Sized),
        transform: Affine,
        size: (f64, f64),
        font: &Font,
    ) {
        self.replay_with(canvas, transform, size, font, &mut |_, _| {});
    }

    /// [`Scaled::replay_at`], `slot` called where each slot mark
    /// ([`mark_slot`], made while the samples were recorded) was, with its
    /// number in order: what a host draws into its slots each frame, in
    /// its place among the page's drawing.
    pub fn replay_with<C: Canvas + ?Sized>(
        &self,
        canvas: &mut C,
        transform: Affine,
        size: (f64, f64),
        font: &Font,
        slot: &mut impl FnMut(&mut C, usize),
    ) {
        self.replay_inputs(canvas, transform, &[size.0, size.1], font, None, slot);
    }

    /// [`Scaled::replay_with`] at `inputs` (those it was fitted over,
    /// [`Scaled::fit_with`]), each line of text whose whole text is
    /// `rename.0` drawn as `rename.1` (pages fitted once with a stand-in
    /// name, drawn for every item with its own).
    pub fn replay_inputs<C: Canvas + ?Sized>(
        &self,
        canvas: &mut C,
        transform: Affine,
        inputs: &[f64],
        font: &Font,
        rename: Option<(&str, &str)>,
        slot: &mut impl FnMut(&mut C, usize),
    ) {
        let mut next = self.numbers.iter().map(|lin| lin.at(inputs));
        let (mut slots, mut marked) = (0, false);
        for cmd in &self.template {
            let cmd = rebuild(cmd, &mut || next.next().unwrap_or(0.0));
            match &cmd {
                Cmd::PushOpacity { alpha, .. } if *alpha == SLOT_MARK => {
                    slot(canvas, slots);
                    (slots, marked) = (slots + 1, true);
                }
                Cmd::Pop if marked => marked = false,
                Cmd::Text {
                    transform: t, run, ..
                } => match rename {
                    Some((from, to)) => text(canvas, transform * *t, &renamed(run, from, to), font),
                    None => text(canvas, transform * *t, run, font),
                },
                cmd => cmd.replay(canvas, transform),
            }
        }
    }
}

/// A call of a fitted page with each of its numbers as a function of the
/// inputs ([`Scaled::lowered`]): what a host that draws many instances of
/// the page (on a GPU, one instance a item) evaluates for each instance
/// itself. Paths keep their segments; each point is a pair of numbers.
#[derive(Debug, Clone)]
pub enum Lowered<'a> {
    Fill {
        transform: [LinN; 6],
        rule: Fill,
        brush: &'a Brush,
        brush_transform: Option<[LinN; 6]>,
        shape: &'a BezPath,
        points: Vec<[LinN; 2]>,
    },
    Stroke {
        transform: [LinN; 6],
        style: &'a Stroke,
        width: LinN,
        brush: &'a Brush,
        shape: &'a BezPath,
        points: Vec<[LinN; 2]>,
    },
    PushClip {
        transform: [LinN; 6],
        shape: &'a BezPath,
        points: Vec<[LinN; 2]>,
    },
    /// A layer at `alpha`; a slot's mark ([`mark_slot`]) is one at a negative alpha.
    PushOpacity {
        transform: [LinN; 6],
        alpha: f32,
        shape: &'a BezPath,
        points: Vec<[LinN; 2]>,
    },
    Pop,
    /// A rounded rect's edges (x0, y0, x1, y1) and radii (top left, top
    /// right, bottom right, bottom left).
    FillRect {
        transform: [LinN; 6],
        brush: &'a Brush,
        brush_transform: Option<[LinN; 6]>,
        rect: [LinN; 8],
    },
    StrokeRect {
        transform: [LinN; 6],
        style: &'a Stroke,
        width: LinN,
        brush: &'a Brush,
        rect: [LinN; 8],
    },
    PushClipRect {
        transform: [LinN; 6],
        rect: [LinN; 8],
    },
    /// A line of text in its box (left, top, width).
    Text {
        transform: [LinN; 6],
        run: &'a TextRun,
        left: LinN,
        top: LinN,
        width: LinN,
    },
    Glyphs {
        transform: [LinN; 6],
        cmd: &'a Cmd,
        positions: Vec<[LinN; 2]>,
    },
}

impl Lowered<'_> {
    /// Whether this is a slot's mark ([`mark_slot`]): the slot is drawn here.
    #[must_use]
    pub fn is_slot(&self) -> bool {
        matches!(self, Lowered::PushOpacity { alpha, .. } if *alpha == SLOT_MARK)
    }
}

impl Scaled {
    /// Each call with its numbers as functions of the inputs, in order
    /// ([`Lowered`]).
    #[must_use]
    pub fn lowered(&self) -> Vec<Lowered<'_>> {
        let mut numbers = self.numbers.iter().copied();
        let mut next = || {
            numbers.next().unwrap_or(LinN {
                a: 0.0,
                k: [0.0; INPUTS],
            })
        };
        let affine =
            |next: &mut dyn FnMut() -> LinN| [next(), next(), next(), next(), next(), next()];
        let points = |path: &BezPath, next: &mut dyn FnMut() -> LinN| {
            let mut out = Vec::new();
            for el in path.elements() {
                let count = match el {
                    PathEl::MoveTo(_) | PathEl::LineTo(_) => 1,
                    PathEl::QuadTo(..) => 2,
                    PathEl::CurveTo(..) => 3,
                    PathEl::ClosePath => 0,
                };
                for _ in 0..count {
                    out.push([next(), next()]);
                }
            }
            out
        };
        let rounded = |next: &mut dyn FnMut() -> LinN| {
            [
                next(),
                next(),
                next(),
                next(),
                next(),
                next(),
                next(),
                next(),
            ]
        };
        self.template
            .iter()
            .map(|cmd| match cmd {
                Cmd::Fill {
                    rule,
                    brush,
                    brush_transform,
                    shape,
                    ..
                } => {
                    let transform = affine(&mut next);
                    let brush_transform = brush_transform.map(|_| affine(&mut next));
                    Lowered::Fill {
                        transform,
                        rule: *rule,
                        brush,
                        brush_transform,
                        shape,
                        points: points(shape, &mut next),
                    }
                }
                Cmd::Stroke {
                    style,
                    brush,
                    shape,
                    ..
                } => {
                    let transform = affine(&mut next);
                    let width = next();
                    Lowered::Stroke {
                        transform,
                        style,
                        width,
                        brush,
                        shape,
                        points: points(shape, &mut next),
                    }
                }
                Cmd::PushClip { shape, .. } => {
                    let transform = affine(&mut next);
                    Lowered::PushClip {
                        transform,
                        shape,
                        points: points(shape, &mut next),
                    }
                }
                Cmd::PushOpacity { alpha, shape, .. } => {
                    let transform = affine(&mut next);
                    Lowered::PushOpacity {
                        transform,
                        alpha: *alpha,
                        shape,
                        points: points(shape, &mut next),
                    }
                }
                Cmd::Pop => Lowered::Pop,
                Cmd::FillRect {
                    brush,
                    brush_transform,
                    ..
                } => {
                    let transform = affine(&mut next);
                    let brush_transform = brush_transform.map(|_| affine(&mut next));
                    Lowered::FillRect {
                        transform,
                        brush,
                        brush_transform,
                        rect: rounded(&mut next),
                    }
                }
                Cmd::StrokeRect { style, brush, .. } => {
                    let transform = affine(&mut next);
                    let width = next();
                    Lowered::StrokeRect {
                        transform,
                        style,
                        width,
                        brush,
                        rect: rounded(&mut next),
                    }
                }
                Cmd::PushClipRect { .. } => {
                    let transform = affine(&mut next);
                    Lowered::PushClipRect {
                        transform,
                        rect: rounded(&mut next),
                    }
                }
                Cmd::Text { run, .. } => {
                    let transform = affine(&mut next);
                    let (left, top, width) = (next(), next(), next());
                    Lowered::Text {
                        transform,
                        run,
                        left,
                        top,
                        width,
                    }
                }
                Cmd::Glyphs { glyphs, .. } => {
                    let transform = affine(&mut next);
                    let positions = glyphs.iter().map(|_| [next(), next()]).collect();
                    Lowered::Glyphs {
                        transform,
                        cmd,
                        positions,
                    }
                }
            })
            .collect()
    }
}

/// `run` with its text `from` (whole, or as it reads uncut) as `to`.
fn renamed(run: &TextRun, from: &str, to: &str) -> TextRun {
    let mut run = run.clone();
    match &mut run.cut {
        Some(cut) if cut.whole == from => cut.whole = to.to_owned(),
        None if run.text == from => run.text = to.to_owned(),
        _ => {}
    }
    run
}

/// The opacity a slot's mark is made with: no layer is ever this.
const SLOT_MARK: f32 = -1.0;

/// Mark where a slot is drawn, in a recording made to be fitted: a host's
/// slot fill calls it in the slot's place ([`Scaled::replay_with`]).
pub fn mark_slot(canvas: &mut (impl Canvas + ?Sized)) {
    canvas.push_opacity(Affine::IDENTITY, SLOT_MARK, &BezPath::new());
    canvas.pop();
}

/// One line of text at its box: cut again for its box's width, from the
/// font's line cache. The canvas's own text when it draws text.
fn text(canvas: &mut (impl Canvas + ?Sized), transform: Affine, run: &TextRun, font: &Font) {
    let spec = run.cut.as_ref().map_or_else(
        || crate::render::font_book::FontSpec {
            family: run.family.clone(),
            weight: run.weight,
            ..Default::default()
        },
        |cut| cut.spec.clone(),
    );
    let line: Arc<str> = match &run.cut {
        Some(cut) => font.fit_cached(
            &spec,
            &cut.whole,
            run.size,
            run.letter_spacing,
            run.width - 2.0,
            cut.how,
        ),
        None => Arc::from(run.text.as_str()),
    };
    if line.is_empty() {
        return;
    }
    if canvas.handles_text() {
        let run = TextRun {
            text: line.to_string(),
            ..run.clone()
        };
        if canvas.text(transform, &run) {
            return;
        }
    }
    let laid = font.line_cached(&spec, &line, run.size, run.letter_spacing);
    let dx = match run.align {
        TextAlign::Left => 0.0,
        TextAlign::Center => ((run.width - laid.width) / 2.0).max(0.0),
        TextAlign::Right => (run.width - laid.width).max(0.0),
    };
    let at = transform
        * Affine::translate((run.left + dx, run.top + font.ascent_cached(&spec, run.size)));
    canvas.fill(
        at,
        Fill::NonZero,
        &Brush::Solid(run.color),
        None,
        &laid.path,
    );
}

// ── the numbers in a call ────────────────────────────────────────────────

fn affine_numbers(a: &Affine, f: &mut impl FnMut(f64)) {
    for n in a.as_coeffs() {
        f(n);
    }
}

fn affine_from(next: &mut impl FnMut() -> f64) -> Affine {
    Affine::new([next(), next(), next(), next(), next(), next()])
}

fn rounded_numbers(r: &RoundedRect, f: &mut impl FnMut(f64)) {
    let (rect, radii) = (r.rect(), r.radii());
    for n in [
        rect.x0,
        rect.y0,
        rect.x1,
        rect.y1,
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
    ] {
        f(n);
    }
}

fn rounded_from(next: &mut impl FnMut() -> f64) -> RoundedRect {
    let rect = Rect::new(next(), next(), next(), next());
    let radii = RoundedRectRadii::new(next(), next(), next(), next());
    RoundedRect::from_rect(rect, radii)
}

fn path_numbers(path: &BezPath, f: &mut impl FnMut(f64)) {
    for el in path.elements() {
        let points: &[Point] = match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => std::slice::from_ref(p),
            PathEl::QuadTo(a, b) => &[*a, *b],
            PathEl::CurveTo(a, b, c) => &[*a, *b, *c],
            PathEl::ClosePath => &[],
        };
        for p in points {
            f(p.x);
            f(p.y);
        }
    }
}

fn path_from(path: &BezPath, next: &mut impl FnMut() -> f64) -> BezPath {
    let mut point = || Point::new(next(), next());
    let mut out = BezPath::new();
    for el in path.elements() {
        out.push(match el {
            PathEl::MoveTo(_) => PathEl::MoveTo(point()),
            PathEl::LineTo(_) => PathEl::LineTo(point()),
            PathEl::QuadTo(_, _) => PathEl::QuadTo(point(), point()),
            PathEl::CurveTo(_, _, _) => PathEl::CurveTo(point(), point(), point()),
            PathEl::ClosePath => PathEl::ClosePath,
        });
    }
    out
}

fn stroke_numbers(s: &Stroke, f: &mut impl FnMut(f64)) {
    f(s.width);
}

fn stroke_from(s: &Stroke, next: &mut impl FnMut() -> f64) -> Stroke {
    Stroke {
        width: next(),
        ..s.clone()
    }
}

/// Every number in `cmd` that a size may move, in a fixed order.
fn visit(cmd: &Cmd, f: &mut impl FnMut(f64)) {
    match cmd {
        Cmd::Fill {
            transform,
            brush_transform,
            shape,
            ..
        } => {
            affine_numbers(transform, f);
            if let Some(b) = brush_transform {
                affine_numbers(b, f);
            }
            path_numbers(shape, f);
        }
        Cmd::Stroke {
            transform,
            style,
            shape,
            ..
        } => {
            affine_numbers(transform, f);
            stroke_numbers(style, f);
            path_numbers(shape, f);
        }
        Cmd::PushClip { transform, shape }
        | Cmd::PushOpacity {
            transform, shape, ..
        } => {
            affine_numbers(transform, f);
            path_numbers(shape, f);
        }
        Cmd::Pop => {}
        Cmd::FillRect {
            transform,
            brush_transform,
            rect,
            ..
        } => {
            affine_numbers(transform, f);
            if let Some(b) = brush_transform {
                affine_numbers(b, f);
            }
            rounded_numbers(rect, f);
        }
        Cmd::StrokeRect {
            transform,
            style,
            rect,
            ..
        } => {
            affine_numbers(transform, f);
            stroke_numbers(style, f);
            rounded_numbers(rect, f);
        }
        Cmd::PushClipRect { transform, rect } => {
            affine_numbers(transform, f);
            rounded_numbers(rect, f);
        }
        Cmd::Text { transform, run, .. } => {
            affine_numbers(transform, f);
            f(run.left);
            f(run.top);
            f(run.width);
        }
        Cmd::Glyphs {
            transform, glyphs, ..
        } => {
            affine_numbers(transform, f);
            for g in glyphs {
                f(f64::from(g.x));
                f(f64::from(g.y));
            }
        }
    }
}

/// `cmd` with its numbers taken from `next`, in [`visit`]'s order.
fn rebuild(cmd: &Cmd, next: &mut impl FnMut() -> f64) -> Cmd {
    match cmd {
        Cmd::Fill {
            rule,
            brush,
            brush_transform,
            shape,
            ..
        } => {
            let transform = affine_from(next);
            let brush_transform = brush_transform.map(|_| affine_from(next));
            Cmd::Fill {
                transform,
                rule: *rule,
                brush: brush.clone(),
                brush_transform,
                shape: path_from(shape, next),
            }
        }
        Cmd::Stroke {
            style,
            brush,
            shape,
            ..
        } => {
            let transform = affine_from(next);
            let style = stroke_from(style, next);
            Cmd::Stroke {
                transform,
                style,
                brush: brush.clone(),
                shape: path_from(shape, next),
            }
        }
        Cmd::PushClip { shape, .. } => {
            let transform = affine_from(next);
            Cmd::PushClip {
                transform,
                shape: path_from(shape, next),
            }
        }
        Cmd::PushOpacity { alpha, shape, .. } => {
            let transform = affine_from(next);
            Cmd::PushOpacity {
                transform,
                alpha: *alpha,
                shape: path_from(shape, next),
            }
        }
        Cmd::Pop => Cmd::Pop,
        Cmd::FillRect {
            brush,
            brush_transform,
            ..
        } => {
            let transform = affine_from(next);
            let brush_transform = brush_transform.map(|_| affine_from(next));
            Cmd::FillRect {
                transform,
                brush: brush.clone(),
                brush_transform,
                rect: rounded_from(next),
            }
        }
        Cmd::StrokeRect { style, brush, .. } => {
            let transform = affine_from(next);
            let style = stroke_from(style, next);
            Cmd::StrokeRect {
                transform,
                style,
                brush: brush.clone(),
                rect: rounded_from(next),
            }
        }
        Cmd::PushClipRect { .. } => {
            let transform = affine_from(next);
            Cmd::PushClipRect {
                transform,
                rect: rounded_from(next),
            }
        }
        Cmd::Text { run, .. } => {
            let transform = affine_from(next);
            let (left, top, width) = (next(), next(), next());
            // Its outlines are made again where it's drawn.
            Cmd::Text {
                transform,
                run: TextRun {
                    left,
                    top,
                    width,
                    ..run.clone()
                },
                fallback: Recording::new(),
            }
        }
        Cmd::Glyphs {
            font,
            size,
            glyphs,
            brush,
            ..
        } => {
            let transform = affine_from(next);
            let glyphs = glyphs
                .iter()
                .map(|g| crate::render::canvas::glyphs::Glyph {
                    id: g.id,
                    x: next() as f32,
                    y: next() as f32,
                })
                .collect();
            Cmd::Glyphs {
                transform,
                font: font.clone(),
                size: *size,
                glyphs,
                brush: brush.clone(),
            }
        }
    }
}

/// Whether two calls are one call at two sizes: the same kind, paint and
/// rule, paths of the same segments, the same text (or the same whole text
/// cut by one rule), the same glyphs.
fn same_shape(a: &Cmd, b: &Cmd) -> bool {
    fn same_path(a: &BezPath, b: &BezPath) -> bool {
        a.elements().len() == b.elements().len()
            && a.elements()
                .iter()
                .zip(b.elements())
                .all(|(x, y)| std::mem::discriminant(x) == std::mem::discriminant(y))
    }
    fn same_stroke(a: &Stroke, b: &Stroke) -> bool {
        Stroke {
            width: 0.0,
            ..a.clone()
        } == Stroke {
            width: 0.0,
            ..b.clone()
        }
    }
    match (a, b) {
        (
            Cmd::Fill {
                rule: r1,
                brush: b1,
                brush_transform: t1,
                shape: s1,
                ..
            },
            Cmd::Fill {
                rule: r2,
                brush: b2,
                brush_transform: t2,
                shape: s2,
                ..
            },
        ) => r1 == r2 && b1 == b2 && t1.is_some() == t2.is_some() && same_path(s1, s2),
        (
            Cmd::Stroke {
                style: y1,
                brush: b1,
                shape: s1,
                ..
            },
            Cmd::Stroke {
                style: y2,
                brush: b2,
                shape: s2,
                ..
            },
        ) => same_stroke(y1, y2) && b1 == b2 && same_path(s1, s2),
        (Cmd::PushClip { shape: s1, .. }, Cmd::PushClip { shape: s2, .. }) => same_path(s1, s2),
        (
            Cmd::PushOpacity {
                alpha: a1,
                shape: s1,
                ..
            },
            Cmd::PushOpacity {
                alpha: a2,
                shape: s2,
                ..
            },
        ) => a1 == a2 && same_path(s1, s2),
        (Cmd::Pop, Cmd::Pop) => true,
        (
            Cmd::FillRect {
                brush: b1,
                brush_transform: t1,
                ..
            },
            Cmd::FillRect {
                brush: b2,
                brush_transform: t2,
                ..
            },
        ) => b1 == b2 && t1.is_some() == t2.is_some(),
        (
            Cmd::StrokeRect {
                style: y1,
                brush: b1,
                ..
            },
            Cmd::StrokeRect {
                style: y2,
                brush: b2,
                ..
            },
        ) => same_stroke(y1, y2) && b1 == b2,
        (Cmd::PushClipRect { .. }, Cmd::PushClipRect { .. }) => true,
        (Cmd::Text { run: a, .. }, Cmd::Text { run: b, .. }) => {
            let same_style = a.align == b.align
                && a.size == b.size
                && a.weight == b.weight
                && a.family == b.family
                && a.letter_spacing == b.letter_spacing
                && a.color == b.color;
            let same_text = match (&a.cut, &b.cut) {
                (Some(x), Some(y)) => x == y,
                (None, None) => a.text == b.text,
                _ => false,
            };
            same_style && same_text
        }
        (
            Cmd::Glyphs {
                font: f1,
                size: z1,
                glyphs: g1,
                brush: b1,
                ..
            },
            Cmd::Glyphs {
                font: f2,
                size: z2,
                glyphs: g2,
                brush: b2,
                ..
            },
        ) => {
            f1 == f2
                && z1 == z2
                && b1 == b2
                && g1.len() == g2.len()
                && g1.iter().zip(g2).all(|(x, y)| x.id == y.id)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peniko::Color;

    /// A page's recording at `w × h`: a ground the whole size, a button
    /// pinned to the right, a line centred.
    fn page(w: f64, h: f64) -> Recording {
        let mut r = Recording::new();
        r.fill_rounded(
            Affine::IDENTITY,
            &Brush::Solid(Color::BLACK),
            None,
            &RoundedRect::new(0.0, 0.0, w, h, 4.0),
        );
        r.fill_rounded(
            Affine::translate((w - 20.0, 2.0)),
            &Brush::Solid(Color::WHITE),
            None,
            &RoundedRect::new(0.0, 0.0, 16.0, h - 4.0, 2.0),
        );
        let mut line = BezPath::new();
        line.move_to((w / 2.0, 0.0));
        line.line_to((w / 2.0, h));
        r.stroke(
            Affine::IDENTITY,
            &Stroke::new(1.0),
            &Brush::Solid(Color::WHITE),
            &line,
        );
        r
    }

    fn fitted() -> Scaled {
        Scaled::fit(
            [
                ((100.0, 40.0), &page(100.0, 40.0)),
                ((300.0, 40.0), &page(300.0, 40.0)),
                ((100.0, 80.0), &page(100.0, 80.0)),
            ],
            ((200.0, 60.0), &page(200.0, 60.0)),
        )
        .expect("one structure, in proportion")
    }

    #[test]
    fn a_page_fitted_at_three_sizes_draws_any_size_as_its_recording_there() {
        let scaled = fitted();
        let mut drawn = Recording::new();
        scaled.replay_at(
            &mut drawn,
            Affine::IDENTITY,
            (517.0, 23.0),
            &Font::default(),
        );
        assert_eq!(drawn, page(517.0, 23.0));
    }

    #[test]
    fn a_slot_marked_while_recording_is_handed_back_in_its_place() {
        let marked = |w: f64, h: f64| {
            let mut r = page(w, h);
            r.cmds.insert(1, Cmd::Pop);
            r.cmds.insert(
                1,
                Cmd::PushOpacity {
                    transform: Affine::IDENTITY,
                    alpha: SLOT_MARK,
                    shape: BezPath::new(),
                },
            );
            r
        };
        let scaled = Scaled::fit(
            [
                ((100.0, 40.0), &marked(100.0, 40.0)),
                ((300.0, 40.0), &marked(300.0, 40.0)),
                ((100.0, 80.0), &marked(100.0, 80.0)),
            ],
            ((200.0, 60.0), &marked(200.0, 60.0)),
        )
        .expect("fitted");
        let mut drawn = Recording::new();
        let mut seen = Vec::new();
        scaled.replay_with(
            &mut drawn,
            Affine::IDENTITY,
            (150.0, 30.0),
            &Font::default(),
            &mut |canvas: &mut Recording, n| {
                seen.push((n, canvas.cmds.len()));
            },
        );
        assert_eq!(seen, [(0, 1)], "after the ground, before the button");
        assert_eq!(
            drawn,
            page(150.0, 30.0),
            "and the mark itself drawn as nothing"
        );
    }

    /// A page with a fade handle `fade` px in from the left, `w × h`, and
    /// a name cut to its box.
    fn faded(w: f64, h: f64, fade: f64, name: &str) -> Recording {
        let mut r = page(w, h);
        let mut handle = BezPath::new();
        handle.move_to((0.0, 0.0));
        handle.line_to((fade, h));
        r.stroke(
            Affine::IDENTITY,
            &Stroke::new(1.0),
            &Brush::Solid(Color::WHITE),
            &handle,
        );
        let spec = crate::render::font_book::FontSpec::default();
        let cut = Font::default()
            .fit(
                &spec,
                name,
                11.0,
                0.0,
                w - 10.0,
                crate::document::proto::TextTruncate::End,
            )
            .into_owned();
        r.cmds.push(Cmd::Text {
            transform: Affine::IDENTITY,
            run: TextRun {
                text: cut,
                left: 4.0,
                top: 2.0,
                width: w - 8.0,
                align: TextAlign::Left,
                size: 11.0,
                weight: None,
                family: None,
                letter_spacing: 0.0,
                color: Color::WHITE,
                cut: Some(crate::render::canvas::canvas::TextCut {
                    whole: name.into(),
                    how: crate::document::proto::TextTruncate::End,
                    spec,
                }),
            },
            fallback: Recording::new(),
        });
        r
    }

    #[test]
    fn a_page_fitted_over_its_fades_and_a_stand_in_name_draws_any_item_with_its_own() {
        let stand_in = "Item";
        let scaled = Scaled::fit_with(
            (&[100.0, 40.0, 2.0], &faded(100.0, 40.0, 2.0, stand_in)),
            &[
                (&[300.0, 40.0, 2.0], &faded(300.0, 40.0, 2.0, stand_in)),
                (&[100.0, 80.0, 2.0], &faded(100.0, 80.0, 2.0, stand_in)),
                (&[100.0, 40.0, 9.0], &faded(100.0, 40.0, 9.0, stand_in)),
            ],
            (&[210.0, 55.0, 5.0], &faded(210.0, 55.0, 5.0, stand_in)),
        )
        .expect("fitted over width, height and fade");
        let mut drawn = Recording::new();
        let font = Font::default();
        scaled.replay_inputs(
            &mut drawn,
            Affine::IDENTITY,
            &[150.0, 30.0, 7.0],
            &font,
            Some((stand_in, "Snare Top 260906_1808-01")),
            &mut |_, _| {},
        );
        let mut want = Recording::new();
        // Its own page drawn through the same text path: its outlines, cut at 150.
        Scaled::fit_with(
            (
                &[100.0, 40.0, 2.0],
                &faded(100.0, 40.0, 2.0, "Snare Top 260906_1808-01"),
            ),
            &[
                (
                    &[300.0, 40.0, 2.0],
                    &faded(300.0, 40.0, 2.0, "Snare Top 260906_1808-01"),
                ),
                (
                    &[100.0, 80.0, 2.0],
                    &faded(100.0, 80.0, 2.0, "Snare Top 260906_1808-01"),
                ),
                (
                    &[100.0, 40.0, 9.0],
                    &faded(100.0, 40.0, 9.0, "Snare Top 260906_1808-01"),
                ),
            ],
            (
                &[210.0, 55.0, 5.0],
                &faded(210.0, 55.0, 5.0, "Snare Top 260906_1808-01"),
            ),
        )
        .expect("its own")
        .replay_inputs(
            &mut want,
            Affine::IDENTITY,
            &[150.0, 30.0, 7.0],
            &font,
            None,
            &mut |_, _| {},
        );
        assert_eq!(
            drawn, want,
            "the stand-in's page with its name is its own page"
        );
    }

    #[test]
    fn recordings_of_another_structure_or_out_of_proportion_are_not_fitted() {
        let mut other = page(300.0, 40.0);
        other.pop();
        assert!(
            Scaled::fit(
                [
                    ((100.0, 40.0), &page(100.0, 40.0)),
                    ((300.0, 40.0), &other),
                    ((100.0, 80.0), &page(100.0, 80.0))
                ],
                ((200.0, 60.0), &page(200.0, 60.0))
            )
            .is_none(),
            "a node more at one size"
        );
        let mut bent = page(200.0, 60.0);
        if let Cmd::FillRect { rect, .. } = &mut bent.cmds[0] {
            *rect = RoundedRect::new(0.0, 0.0, 250.0, 60.0, 4.0);
        }
        assert!(
            Scaled::fit(
                [
                    ((100.0, 40.0), &page(100.0, 40.0)),
                    ((300.0, 40.0), &page(300.0, 40.0)),
                    ((100.0, 80.0), &page(100.0, 80.0))
                ],
                ((200.0, 60.0), &bent)
            )
            .is_none(),
            "the check doesn't follow"
        );
    }

    #[test]
    fn a_line_cut_to_its_box_is_cut_again_for_the_width_drawn() {
        let font = Font::default();
        let spec = crate::render::font_book::FontSpec::default();
        let whole = "Kick In 260906_1808-01";
        let run = |width: f64| {
            let cut = font
                .fit(
                    &spec,
                    whole,
                    11.0,
                    0.0,
                    width - 2.0,
                    crate::document::proto::TextTruncate::End,
                )
                .into_owned();
            TextRun {
                text: cut,
                left: 4.0,
                top: 2.0,
                width,
                align: TextAlign::Left,
                size: 11.0,
                weight: None,
                family: None,
                letter_spacing: 0.0,
                color: Color::WHITE,
                cut: Some(crate::render::canvas::canvas::TextCut {
                    whole: whole.into(),
                    how: crate::document::proto::TextTruncate::End,
                    spec: spec.clone(),
                }),
            }
        };
        let rec = |w: f64| Recording {
            cmds: vec![Cmd::Text {
                transform: Affine::IDENTITY,
                run: run(w - 8.0),
                fallback: Recording::new(),
            }],
        };
        let scaled = Scaled::fit(
            [
                ((60.0, 20.0), &rec(60.0)),
                ((400.0, 20.0), &rec(400.0)),
                ((60.0, 30.0), &rec(60.0)),
            ],
            ((230.0, 25.0), &rec(230.0)),
        )
        .expect("one line whatever its cut");
        // Drawn at 90 px: its outlines are those of the cut that fits 80.
        let mut drawn = Recording::new();
        scaled.replay_at(&mut drawn, Affine::IDENTITY, (90.0, 20.0), &font);
        let fits = font.fit(
            &spec,
            whole,
            11.0,
            0.0,
            80.0,
            crate::document::proto::TextTruncate::End,
        );
        assert!(fits.ends_with('\u{2026}'), "cut at 90: {fits}");
        let Some(Cmd::Fill {
            shape, transform, ..
        }) = drawn.cmds.first()
        else {
            panic!("its outlines: {:?}", drawn.cmds)
        };
        assert_eq!(*shape, font.line_of(&spec, &fits, 11.0, 0.0).path);
        assert_eq!(transform.translation().x, 4.0);
    }
}
