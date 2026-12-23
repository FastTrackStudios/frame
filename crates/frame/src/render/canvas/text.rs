//! Text as outlines.
//!
//! A host scene may have no text of its own (a LICE bitmap, a CPU
//! rasteriser without a glyph cache), and a glyph run's font handle does
//! not survive being replayed into a different anyrender version. Paths
//! do: every glyph is drawn as its outline — from the face frame's
//! [`FontBook`] resolves for the text's family, weight, italic and width,
//! instanced on its axes — cached per (face, glyph, size, instance), so an
//! embed's labels cost a few fills and replay anywhere.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use crate::render::fonts::Resolved;
pub use crate::render::fonts::{FontBook, FontSpec};
use kurbo::{Affine, BezPath};

/// frame's UI face (Inter, variable). Hosts may hand in their own book.
pub static INTER: &[u8] = crate::render::font_book::INTER;

type Cache = Mutex<HashMap<(u64, u32, u32, u64), Arc<BezPath>>>;

/// Widths measured, by a hash of (spec, size, spacing) and then the text.
type Widths = Mutex<HashMap<u64, Vec<(Box<str>, f64)>>>;

/// How many widths a font keeps before it forgets them all: names repeat
/// (a track's, a chord's), so a few thousand hold a session's.
const WIDTHS_CAP: usize = 8192;

/// A font book and its outline cache.
#[derive(Clone)]
pub struct Font {
    book: Cow<'static, FontBook>,
    cache: Arc<Cache>,
    widths: Arc<Widths>,
    /// Lines laid out, by their text, face, size and spacing
    /// ([`Font::line_cached`]).
    lines: Arc<Lines>,
    fits: Arc<Fits>,
    ascents: Arc<Ascents>,
}

type Lines = Mutex<HashMap<(String, u64, u64, u64), Arc<Line>>>;

/// Text cut to a width, by its whole text, face, size, spacing, the width
/// (to a quarter pixel) and the rule ([`Font::fit_cached`]).
type Fits = Mutex<HashMap<(String, u64, u64, u64, u64, u8), Arc<str>>>;

/// A face's ascent by its face and size ([`Font::ascent_cached`]).
type Ascents = Mutex<HashMap<(u64, u64), f64>>;

/// How many lines [`Font::line_cached`] keeps before it starts again.
const LINES_CAP: usize = 4096;

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font")
            .field("families", &self.book.families())
            .finish()
    }
}

impl Default for Font {
    /// frame's bundled book.
    fn default() -> Self {
        Self::from_book(Cow::Borrowed(FontBook::bundled()))
    }
}

/// One line laid out: each glyph's outline, already placed.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub path: BezPath,
    pub width: f64,
}

fn spec_of(weight: f64) -> FontSpec {
    FontSpec {
        weight: Some(weight),
        ..FontSpec::default()
    }
}

impl Font {
    /// One font file (every face in it) as the whole book.
    #[must_use]
    pub fn new(bytes: Vec<u8>, _index: u32) -> Self {
        Self::from_book(Cow::Owned(FontBook::single(bytes)))
    }

    #[must_use]
    pub fn from_book(book: Cow<'static, FontBook>) -> Self {
        Self {
            book,
            cache: Arc::new(Mutex::new(HashMap::new())),
            widths: Arc::new(Mutex::new(HashMap::new())),
            lines: Arc::new(Mutex::new(HashMap::new())),
            fits: Arc::new(Mutex::new(HashMap::new())),
            ascents: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    #[must_use]
    pub fn book(&self) -> &FontBook {
        &self.book
    }

    /// This font with the fonts `scene` carries registered over it (the
    /// outline cache is shared).
    #[must_use]
    pub fn for_scene(&self, scene: &crate::document::proto::Scene) -> Cow<'_, Font> {
        match crate::render::book_for_scene(&self.book, scene) {
            Cow::Borrowed(_) => Cow::Borrowed(self),
            Cow::Owned(book) => Cow::Owned(Self {
                book: Cow::Owned(book),
                cache: self.cache.clone(),
                // Another book sets text differently.
                widths: Arc::new(Mutex::new(HashMap::new())),
                lines: Arc::new(Mutex::new(HashMap::new())),
                fits: Arc::new(Mutex::new(HashMap::new())),
                ascents: Arc::new(Mutex::new(HashMap::new())),
            }),
        }
    }

    /// Ascent of regular text at `size`, px.
    #[must_use]
    pub fn ascent(&self, size: f64) -> f64 {
        self.ascent_of(&FontSpec::default(), size)
    }

    /// Ascent of `spec` at `size`, px.
    #[must_use]
    pub fn ascent_of(&self, spec: &FontSpec, size: f64) -> f64 {
        self.book
            .resolve(&spec.query())
            .map_or(size * 0.8, |r| r.ascent(size))
    }

    /// How wide regular `text` sets at `size` with `spacing` px between
    /// letters.
    #[must_use]
    pub fn width(&self, text: &str, size: f64, spacing: f64) -> f64 {
        self.width_of(&FontSpec::default(), text, size, spacing)
    }

    /// How wide `text` sets in `spec`.
    #[must_use]
    pub fn width_of(&self, spec: &FontSpec, text: &str, size: f64, spacing: f64) -> f64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            &spec.family,
            spec.weight.map(f64::to_bits),
            &spec.style,
            spec.width.map(f64::to_bits),
        )
            .hash(&mut h);
        (size.to_bits(), spacing.to_bits()).hash(&mut h);
        let style = h.finish();
        let lock = || {
            self.widths
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        if let Some(w) = lock()
            .get(&style)
            .and_then(|b| b.iter().find(|(t, _)| &**t == text))
            .map(|(_, w)| *w)
        {
            return w;
        }
        let w = crate::render::text_advance(&self.book, spec, text, size, spacing);
        let mut widths = lock();
        if widths.values().map(Vec::len).sum::<usize>() >= WIDTHS_CAP {
            widths.clear();
        }
        widths.entry(style).or_default().push((text.into(), w));
        w
    }

    /// `text` cut to fit `max` px wide in `spec`, `…` where it was cut
    /// (`how`: which part gives way). Borrowed when it fits whole; empty
    /// when not even the ellipsis fits.
    #[must_use]
    pub fn fit<'a>(
        &self,
        spec: &FontSpec,
        text: &'a str,
        size: f64,
        spacing: f64,
        max: f64,
        how: crate::document::proto::TextTruncate,
    ) -> Cow<'a, str> {
        use crate::document::proto::TextTruncate;
        const ELLIPSIS: &str = "\u{2026}";
        // The whole text is measured through the cache (it is drawn again
        // each frame); the cuts tried are not kept.
        let width = |s: &str| crate::render::text_advance(&self.book, spec, s, size, spacing);
        if self.width_of(spec, text, size, spacing) <= max {
            return Cow::Borrowed(text);
        }
        let chars: Vec<char> = text.chars().collect();
        let keep = |n: usize| -> String {
            let (head, tail) = match how {
                TextTruncate::End => (n, 0),
                TextTruncate::Start => (0, n),
                TextTruncate::Middle => (n.div_ceil(2), n / 2),
            };
            let mut s: String = chars[..head]
                .iter()
                .collect::<String>()
                .trim_end()
                .to_owned();
            s.push_str(ELLIPSIS);
            s.extend(chars[chars.len() - tail..].iter());
            s
        };
        // The most characters kept that still fit: widths grow with n.
        let (mut lo, mut hi) = (0, chars.len());
        if width(&keep(0)) > max {
            return Cow::Owned(String::new());
        }
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if width(&keep(mid)) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        Cow::Owned(keep(lo))
    }

    /// `text` at `weight` as one path, its pen starting at the origin on
    /// the baseline.
    #[must_use]
    pub fn line(&self, text: &str, size: f64, spacing: f64, weight: f64) -> Line {
        self.line_of(&spec_of(weight), text, size, spacing)
    }

    /// A number for a face, as the caches key it.
    fn face_key(spec: &FontSpec) -> u64 {
        use std::hash::{Hash as _, Hasher as _};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        spec.family.hash(&mut h);
        spec.weight.map(f64::to_bits).hash(&mut h);
        spec.style.hash(&mut h);
        spec.width.map(f64::to_bits).hash(&mut h);
        h.finish()
    }

    /// [`Font::fit`], kept by the width to a quarter pixel: a name drawn
    /// again at its width (every frame) is cut once.
    #[must_use]
    pub fn fit_cached(
        &self,
        spec: &FontSpec,
        text: &str,
        size: f64,
        spacing: f64,
        max: f64,
        how: crate::document::proto::TextTruncate,
    ) -> Arc<str> {
        let key = (
            text.to_owned(),
            Self::face_key(spec),
            size.to_bits(),
            spacing.to_bits(),
            ((max * 4.0).round() as i64) as u64,
            how as u8,
        );
        if let Some(hit) = self
            .fits
            .lock()
            .ok()
            .and_then(|fits| fits.get(&key).cloned())
        {
            return hit;
        }
        let cut: Arc<str> = Arc::from(
            self.fit(spec, text, size, spacing, (max * 4.0).round() / 4.0, how)
                .as_ref(),
        );
        if let Ok(mut fits) = self.fits.lock() {
            if fits.len() >= LINES_CAP * 4 {
                fits.clear();
            }
            fits.insert(key, cut.clone());
        }
        cut
    }

    /// [`Font::ascent_of`], kept by face and size.
    #[must_use]
    pub fn ascent_cached(&self, spec: &FontSpec, size: f64) -> f64 {
        let key = (Self::face_key(spec), size.to_bits());
        if let Some(hit) = self
            .ascents
            .lock()
            .ok()
            .and_then(|ascents| ascents.get(&key).copied())
        {
            return hit;
        }
        let ascent = self.ascent_of(spec, size);
        if let Ok(mut ascents) = self.ascents.lock() {
            // A size on its way (a zoom) asks for a new one every frame.
            if ascents.len() >= LINES_CAP {
                ascents.clear();
            }
            ascents.insert(key, ascent);
        }
        ascent
    }

    /// [`Font::line_of`], kept: a line drawn again (an item's name each
    /// frame) is laid out once.
    #[must_use]
    pub fn line_cached(&self, spec: &FontSpec, text: &str, size: f64, spacing: f64) -> Arc<Line> {
        let face = {
            use std::hash::{Hash as _, Hasher as _};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            spec.family.hash(&mut h);
            spec.weight.map(f64::to_bits).hash(&mut h);
            spec.style.hash(&mut h);
            spec.width.map(f64::to_bits).hash(&mut h);
            h.finish()
        };
        let key = (text.to_owned(), face, size.to_bits(), spacing.to_bits());
        if let Some(hit) = self
            .lines
            .lock()
            .ok()
            .and_then(|lines| lines.get(&key).cloned())
        {
            return hit;
        }
        let line = Arc::new(self.line_of(spec, text, size, spacing));
        if let Ok(mut lines) = self.lines.lock() {
            if lines.len() >= LINES_CAP {
                lines.clear();
            }
            lines.insert(key, line.clone());
        }
        line
    }

    /// `text` set in `spec` as one path, pen from the origin on the
    /// baseline.
    #[must_use]
    pub fn line_of(&self, spec: &FontSpec, text: &str, size: f64, spacing: f64) -> Line {
        let chain = self.book.chain(&spec.query());
        let mut path = BezPath::new();
        let mut pen_x = 0.0;
        for ch in text.chars().filter(|c| *c != '\n') {
            let Some((face, gid)) = chain.pick(ch) else {
                continue;
            };
            if let Some(glyph) = self.glyph(face, gid, size) {
                path.extend(
                    (Affine::translate((pen_x, 0.0)) * (*glyph).clone())
                        .elements()
                        .iter()
                        .copied(),
                );
            }
            pen_x += face.advance(gid, size) + spacing;
        }
        Line { path, width: pen_x }
    }

    /// [`Font::line_of`] glyph by glyph: each glyph's key (its face, id,
    /// size and variation: the same key is the same outline), where its pen
    /// is, and its outline at the origin; and the line's width. What a host
    /// that draws text from an atlas of glyphs places.
    #[must_use]
    pub fn glyphs_of(
        &self,
        spec: &FontSpec,
        text: &str,
        size: f64,
        spacing: f64,
    ) -> (Vec<(u64, f64, Arc<BezPath>)>, f64) {
        let chain = self.book.chain(&spec.query());
        let mut glyphs = Vec::new();
        let mut pen_x = 0.0;
        for ch in text.chars().filter(|c| *c != '\n') {
            let Some((face, gid)) = chain.pick(ch) else {
                continue;
            };
            if let Some(glyph) = self.glyph(face, gid, size) {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (face.face.id(), gid.to_u32(), (size * 64.0).round() as u32).hash(&mut h);
                face.coords.hash(&mut h);
                (face.synthetic_bold, face.synthetic_italic).hash(&mut h);
                glyphs.push((h.finish(), pen_x, glyph));
            }
            pen_x += face.advance(gid, size) + spacing;
        }
        (glyphs, pen_x)
    }

    fn glyph(&self, face: &Resolved, gid: skrifa::GlyphId, size: f64) -> Option<Arc<BezPath>> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        face.coords.hash(&mut h);
        (face.synthetic_bold, face.synthetic_italic).hash(&mut h);
        let key = (
            face.face.id(),
            gid.to_u32(),
            (size * 64.0).round() as u32,
            h.finish(),
        );
        if let Some(hit) = self.cache.lock().ok()?.get(&key) {
            return Some(hit.clone());
        }
        let path = Arc::new(face.outline(gid, size)?);
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() > 4096 {
                cache.clear();
            }
            cache.insert(key, path.clone());
        }
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascents_are_kept_and_not_for_ever() {
        let font = Font::default();
        let spec = FontSpec::default();
        for i in 0..LINES_CAP * 2 + 10 {
            let size = 8.0 + i as f64 * 1e-3;
            assert_eq!(font.ascent_cached(&spec, size), font.ascent_of(&spec, size));
        }
        assert!(font.ascents.lock().unwrap().len() <= LINES_CAP);
    }
}
