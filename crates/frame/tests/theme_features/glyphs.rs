//! Glyph runs: kept whole by a recording, drawn as outlines by a canvas
//! with no glyphs of its own.

use std::sync::Arc;

use frame::render::canvas::glyphs::{advance, glyph_of, outline};
use frame::render::canvas::{Canvas, Cmd, Glyph, Recording};
use kurbo::{Affine, BezPath, Shape, Stroke};
use peniko::{Blob, Brush, Color, Fill, FontData};

fn inter() -> FontData {
    FontData::new(
        Blob::new(Arc::new(frame::render::canvas::text::INTER.to_vec())),
        0,
    )
}

/// Keeps every fill: a canvas that has no glyphs of its own.
#[derive(Default)]
struct Fills(Vec<(Affine, BezPath)>);

impl Canvas for Fills {
    fn fill(&mut self, t: Affine, _: Fill, _: &Brush, _: Option<Affine>, p: &BezPath) {
        self.0.push((t, p.clone()));
    }
    fn stroke(&mut self, _: Affine, _: &Stroke, _: &Brush, _: &BezPath) {}
    fn push_clip(&mut self, _: Affine, _: &BezPath) {}
    fn push_opacity(&mut self, _: Affine, _: f32, _: &BezPath) {}
    fn pop(&mut self) {}
}

#[test]
fn a_run_is_kept_whole_and_falls_back_to_outlines() {
    let font = inter();
    let a = glyph_of(&font, 'A').expect("Inter has an A");
    let v = glyph_of(&font, 'V').expect("and a V");
    let space = glyph_of(&font, ' ').expect("and a space");
    let wa = advance(&font, a, 24.0).expect("an advance");
    assert!(wa > 5.0);
    let run = [
        Glyph {
            id: a,
            x: 0.0,
            y: 30.0,
        },
        Glyph {
            id: space,
            x: wa,
            y: 30.0,
        },
        Glyph {
            id: v,
            x: wa * 2.0,
            y: 30.0,
        },
        Glyph {
            id: 65_000,
            x: 99.0,
            y: 30.0,
        },
    ];
    let brush = Brush::Solid(Color::WHITE);
    let mut rec = Recording::new();
    rec.glyphs(Affine::translate((10.0, 0.0)), &font, 24.0, &run, &brush);
    assert!(
        matches!(rec.cmds.as_slice(), [Cmd::Glyphs { glyphs, size, .. }] if glyphs.len() == 4 && *size == 24.0)
    );

    // Replayed into a canvas with no glyphs: one outline per inked glyph
    // (the space has none, the unknown id is skipped), each at its place.
    let mut fills = Fills::default();
    rec.replay(&mut fills, Affine::translate((0.0, 5.0)));
    assert_eq!(fills.0.len(), 2);
    let (t, path) = &fills.0[1];
    assert_eq!(*path, *outline(&font, v, 24.0).unwrap());
    assert_eq!(
        t.translation(),
        kurbo::Vec2::new(10.0 + f64::from(wa) * 2.0, 35.0)
    );
    // Outlines are y down: the A's ink sits above its baseline.
    let ink = outline(&font, a, 24.0).unwrap().bounding_box();
    assert!(ink.y1 <= 0.5 && ink.y0 < -10.0, "{ink:?}");
}
