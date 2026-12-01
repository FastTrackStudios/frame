//! Glyph runs: a font's glyphs by id at positions the caller chose — a
//! music font's noteheads and clefs (SMuFL), text a host shaped itself.
//!
//! A canvas that draws glyphs ([`AnyRender`](super::AnyRender): anyrender's
//! `draw_glyphs`, Vello's glyph cache) takes the run as it is; any other
//! fills each glyph's outline, cached by (font, glyph, size).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use kurbo::{Affine, BezPath};
use peniko::{Brush, Fill, FontData};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::DrawSettings;
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::render::canvas::Canvas;

/// One glyph: its id in the font and where its origin goes, on the
/// baseline (y down), in the run's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

type Outlines = Mutex<HashMap<(u64, u32, u32, u32), Option<Arc<BezPath>>>>;

static OUTLINES: LazyLock<Outlines> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Glyph `id` of `font` at `size` px as a path, its origin at (0, 0) and y
/// down; `None` for an id the font lacks, or a font that does not parse.
#[must_use]
pub fn outline(font: &FontData, id: u32, size: f32) -> Option<Arc<BezPath>> {
    let key = (font.data.id(), font.index, id, size.to_bits());
    if let Some(hit) = OUTLINES.lock().ok()?.get(&key) {
        return hit.clone();
    }
    let drawn = (|| {
        let f = FontRef::from_index(font.data.data(), font.index).ok()?;
        let glyph = f.outline_glyphs().get(GlyphId::new(id))?;
        let mut pen = crate::render::font_book::Pen(BezPath::new());
        glyph
            .draw(
                DrawSettings::unhinted(Size::new(size), LocationRef::default()),
                &mut pen,
            )
            .ok()?;
        Some(Arc::new(pen.0))
    })();
    if let Ok(mut cache) = OUTLINES.lock() {
        if cache.len() > 16_384 {
            cache.clear();
        }
        cache.insert(key, drawn.clone());
    }
    drawn
}

/// A run drawn as outlines: what [`Canvas::glyphs`] does for a canvas that
/// has no glyphs of its own.
pub fn fill_outlines<C: Canvas + ?Sized>(
    canvas: &mut C,
    transform: Affine,
    font: &FontData,
    size: f32,
    glyphs: &[Glyph],
    brush: &Brush,
) {
    for g in glyphs {
        if let Some(path) = outline(font, g.id, size)
            && !path.elements().is_empty()
        {
            let at = transform * Affine::translate((f64::from(g.x), f64::from(g.y)));
            canvas.fill(at, Fill::NonZero, brush, None, &path);
        }
    }
}

/// The glyph `font` maps `ch` to (a SMuFL codepoint, `U+E0A4` a black
/// notehead), for callers that name glyphs by character.
#[must_use]
pub fn glyph_of(font: &FontData, ch: char) -> Option<u32> {
    let f = FontRef::from_index(font.data.data(), font.index).ok()?;
    f.charmap().map(ch).map(GlyphId::to_u32)
}

/// How far glyph `id` moves the pen at `size`.
#[must_use]
pub fn advance(font: &FontData, id: u32, size: f32) -> Option<f32> {
    let f = FontRef::from_index(font.data.data(), font.index).ok()?;
    f.glyph_metrics(Size::new(size), LocationRef::default())
        .advance_width(GlyphId::new(id))
}
