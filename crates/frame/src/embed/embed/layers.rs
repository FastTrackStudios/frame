//! A panel in three layers: what stands still, what moves, and what stands
//! still over it. A host keeps a picture of each and puts them on top of
//! each other, so that while only a spectrum and a meter move, only they are
//! drawn: the light, the curves and the words around them cost nothing.
//!
//! [`Embed::sort_layers`] looks at the whole frame, and says by itself when
//! that is needed: a parameter moved, a menu opened. Between two of those,
//! [`Embed::paint_layer`] of [`PanelLayer::Moving`] draws just that part.
//!
//! The three put together are the picture [`Embed::paint`] gives. What is
//! painted after something that moves, and over it, is in the layer over it;
//! what would have to be both under and over goes along with what moves.

use std::collections::{HashMap, HashSet};

use kurbo::{Affine, Rect, Shape};

use super::Embed;
use crate::document::proto::NodeId;
use crate::embed::canvas::Canvas;
use crate::embed::paint::{affine, node_of, paint_each, parsed};
use crate::render::PaintPrimitive;
use crate::surface::proto::ControlKind;
use crate::surface::runtime::Part;

/// One of the three pictures a panel is made of, from the bottom up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelLayer {
    Under,
    Moving,
    Over,
}

/// The last frame looked at, and what of it is in which layer.
#[derive(Debug, Default)]
pub(super) struct Layers {
    primitives: Vec<PaintPrimitive>,
    under: Still,
    over: Still,
    moving: HashSet<NodeId>,
    /// What moves but had nothing to show at the last look (a trace of
    /// silence): it is looked for, and has no place yet.
    blank: HashSet<NodeId>,
    /// The way to what moves, and the tree it is good for.
    part: Option<(u64, Part)>,
    /// What moved as it was last drawn, and whether that was a change.
    drawn: Vec<PaintPrimitive>,
    changed: bool,
}

/// A layer that stands still.
#[derive(Debug, Default)]
struct Still {
    /// Which primitives are in it.
    at: Vec<usize>,
    /// It looks different from how it was last painted.
    stale: bool,
}

impl Still {
    fn of<'a>(
        &'a self,
        primitives: &'a [PaintPrimitive],
    ) -> impl Iterator<Item = &'a PaintPrimitive> {
        self.at.iter().filter_map(|i| primitives.get(*i))
    }
}

impl Embed {
    /// Look at the frame at `t` ms anew, if anything but a feed has changed
    /// it since the last look. Then [`Self::layer_stale`] says which of the
    /// two still layers to paint again.
    pub fn sort_layers(&mut self, t: f64) {
        self.settle();
        if !self.dirty && self.layers.part.is_some() {
            return;
        }
        let scene = self.frame(t);
        let primitives = crate::render::build_scene_primitives(&scene, self.page);
        // Something that moves may be anywhere in what holds it. A control
        // stays where it is, unless it is a handle: its slots move.
        let surface = self.runtime.surface();
        let slots: HashSet<NodeId> = surface
            .controls
            .values()
            .flat_map(|c| &c.slots)
            .map(|s| NodeId(s.node))
            .collect();
        let stays =
            |id: NodeId| {
                surface.controls.get(&id).is_some_and(|c| {
                    c.moved.is_none() && !matches!(c.kind, ControlKind::Handle { .. })
                }) && !slots.contains(&id)
                    && scene.node(id).is_some_and(|n| n.motion.is_empty())
            };
        // Where a node moves: in what holds the outermost of those it moves with.
        let room = |id: NodeId, places: &Places| {
            let up = |id: &NodeId| scene.node(*id)?.parent;
            let with = std::iter::successors(Some(id), up).take_while(|id| self.live.contains(id));
            let outermost = with.filter(|id| !stays(*id)).last()?;
            std::iter::successors(up(&outermost), up).find_map(|id| places.get(&id).copied())
        };
        let of = sort(&primitives, &self.live, &room);
        let layer = |l: PanelLayer| kept(&primitives, &|id| of.get(&id) == Some(&l));
        let (under, over) = (layer(PanelLayer::Under), layer(PanelLayer::Over));
        let blank: HashSet<NodeId> = self
            .live
            .iter()
            .filter(|id| !of.contains_key(id))
            .copied()
            .collect();
        let moving: HashSet<NodeId> = (of.iter())
            .filter(|(_, l)| **l == PanelLayer::Moving)
            .map(|(id, _)| *id)
            .chain(blank.iter().copied())
            .collect();

        let was = std::mem::take(&mut self.layers);
        let still = |was: &Still, then: &[PaintPrimitive], at: Vec<usize>| {
            let now = Still { at, stale: false };
            let same = was.of(then).eq(now.of(&primitives));
            Still {
                stale: was.stale || !same,
                ..now
            }
        };
        let under = still(&was.under, &was.primitives, under);
        let over = still(&was.over, &was.primitives, over);
        let part = was
            .part
            .filter(|(tree, _)| *tree == self.tree && was.moving == moving)
            .unwrap_or_else(|| (self.tree, self.runtime.part(&moving)));
        self.layers = Layers {
            primitives,
            under,
            over,
            moving,
            blank,
            part: Some(part),
            drawn: was.drawn,
            changed: was.changed,
        };
        self.runtime.keep(scene);
        self.dirty = false;
        self.transitioning = self.runtime.transitioning();
    }

    /// Whether a layer that stands still looks different from how it was
    /// last painted; of what moves, whether it did when it was last painted.
    #[must_use]
    pub fn layer_stale(&self, layer: PanelLayer) -> bool {
        match layer {
            PanelLayer::Under => self.layers.under.stale,
            PanelLayer::Moving => self.layers.changed,
            PanelLayer::Over => self.layers.over.stale,
        }
    }

    /// Paint one of the layers [`Self::sort_layers`] made, as it is at `t`
    /// ms, into `canvas` under `at` (canvas ← strip space).
    pub fn paint_layer(
        &mut self,
        layer: PanelLayer,
        canvas: &mut (impl Canvas + ?Sized),
        at: Affine,
        t: f64,
    ) {
        let font = self.own_font();
        let at = at * Affine::scale(self.scale);
        let layers = &mut self.layers;
        let still = match layer {
            PanelLayer::Under => &mut layers.under,
            PanelLayer::Over => &mut layers.over,
            PanelLayer::Moving => return self.paint_moving(canvas, at, &font, t),
        };
        still.stale = false;
        paint_each(canvas, still.of(&layers.primitives), at, &font, &|_| true);
    }

    fn paint_moving(
        &mut self,
        canvas: &mut (impl Canvas + ?Sized),
        at: Affine,
        font: &crate::embed::text::Font,
        t: f64,
    ) {
        let Some((_, part)) = &self.layers.part else {
            return;
        };
        let mut scene = self.runtime.draw_part(part, t, self.page);
        self.derive(&mut scene);
        let all = crate::render::build_scene_primitives(&scene, self.page);
        part.keep(scene);
        let moving = &self.layers.moving;
        let at_these: HashSet<usize> = kept(&all, &|id| moving.contains(&id)).into_iter().collect();
        let drawn: Vec<PaintPrimitive> = (all.into_iter().enumerate())
            .filter(|(i, _)| at_these.contains(i))
            .map(|(_, p)| p)
            .collect();
        // Something to show at last: what is over it is seen at the next look.
        self.dirty |= drawn
            .iter()
            .filter_map(node_of)
            .any(|id| self.layers.blank.contains(&id));
        paint_each(canvas, &drawn, at, font, &|_| true);
        self.layers.changed = drawn != self.layers.drawn;
        self.layers.drawn = drawn;
    }
}

/// What one node paints (or a group of them faded as one).
struct Piece {
    /// Its first and last primitive.
    first: usize,
    last: usize,
    /// What it may cover, in the page's own space.
    room: Rect,
    layer: PanelLayer,
}

/// Where each node is painted, on the page.
type Places = HashMap<NodeId, Rect>;

/// Where a node that moves stays, given what was painted before it.
type Room<'a> = &'a dyn Fn(NodeId, &Places) -> Option<Rect>;

/// Which layer each painted node goes in.
fn sort(
    primitives: &[PaintPrimitive],
    live: &HashSet<NodeId>,
    room: Room<'_>,
) -> HashMap<NodeId, PanelLayer> {
    let (mut pieces, of) = pieces(primitives, live, room);
    // What is over something that moves is in the layer over it, and what is
    // under something that moves can't be: until neither says anything new.
    loop {
        let mut again = false;
        for i in 0..pieces.len() {
            let on = |j: usize, pieces: &[Piece]| {
                let (a, b) = (&pieces[i], &pieces[j]);
                let both = a.room.intersect(b.room);
                j != i
                    && b.first < a.last.max(a.first + 1)
                    && both.width() > 0.0
                    && both.height() > 0.0
            };
            match pieces[i].layer {
                PanelLayer::Moving => {
                    for j in 0..pieces.len() {
                        if pieces[j].layer == PanelLayer::Over && on(j, &pieces) {
                            pieces[j].layer = PanelLayer::Moving;
                            again = true;
                        }
                    }
                }
                PanelLayer::Under => {
                    if (0..pieces.len())
                        .any(|j| pieces[j].layer != PanelLayer::Under && on(j, &pieces))
                    {
                        pieces[i].layer = PanelLayer::Over;
                    }
                }
                PanelLayer::Over => {}
            }
        }
        if !again {
            break;
        }
    }
    of.into_iter()
        .map(|(id, i)| (id, pieces[i].layer))
        .collect()
}

fn pieces(
    primitives: &[PaintPrimitive],
    live: &HashSet<NodeId>,
    room: Room<'_>,
) -> (Vec<Piece>, HashMap<NodeId, usize>) {
    let mut pieces: Vec<Piece> = Vec::new();
    // By each node's first primitive: what holds others comes before them.
    let mut places = Places::new();
    let mut of: HashMap<NodeId, usize> = HashMap::new();
    let mut groups = vec![Affine::IDENTITY];
    let mut clips: Vec<Rect> = Vec::new();
    // What is faded as one stays together: its piece, and how deep in it.
    let mut faded: Option<(usize, usize)> = None;
    for (i, p) in primitives.iter().enumerate() {
        let at = groups.last().copied().unwrap_or_default();
        match p {
            PaintPrimitive::GroupStart { transform, .. } => groups.push(at * affine(transform)),
            PaintPrimitive::GroupEnd { .. } => {
                groups.pop();
            }
            PaintPrimitive::ClipStart {
                x,
                y,
                width,
                height,
                ..
            } => {
                let clip = at.transform_rect_bbox(Rect::new(*x, *y, x + width, y + height));
                clips.push(clips.last().map_or(clip, |c| c.intersect(clip)));
            }
            PaintPrimitive::ClipEnd { .. } => {
                clips.pop();
            }
            PaintPrimitive::LayerStart { .. } => {
                faded = Some(faded.map_or_else(
                    || {
                        pieces.push(Piece {
                            first: i,
                            last: i,
                            room: Rect::ZERO,
                            layer: PanelLayer::Under,
                        });
                        (pieces.len() - 1, 1)
                    },
                    |(piece, deep)| (piece, deep + 1),
                ));
            }
            PaintPrimitive::LayerEnd { .. } => {
                faded = faded.and_then(|(piece, deep)| (deep > 1).then(|| (piece, deep - 1)));
            }
            _ => {
                let (Some(id), Some(mut covers)) = (node_of(p), covered(p)) else {
                    continue;
                };
                covers = at.transform_rect_bbox(covers);
                places.entry(id).or_insert(covers);
                let moves = live.contains(&id);
                // A frame that only holds others is nowhere itself.
                if !moves && paints_nothing(p) {
                    continue;
                }
                if let Some(room) = moves.then(|| room(id, &places)).flatten() {
                    covers = covers.union(room);
                }
                if let Some(clip) = clips.last() {
                    covers = covers.intersect(*clip);
                }
                let piece = faded
                    .map(|(piece, _)| piece)
                    .or_else(|| of.get(&id).copied());
                let piece = piece.unwrap_or_else(|| {
                    pieces.push(Piece {
                        first: i,
                        last: i,
                        room: covers,
                        layer: PanelLayer::Under,
                    });
                    pieces.len() - 1
                });
                of.insert(id, piece);
                let piece = &mut pieces[piece];
                piece.last = i;
                piece.room = match piece.room.area() > 0.0 {
                    true => piece.room.union(covers),
                    false => covers,
                };
                if moves {
                    piece.layer = PanelLayer::Moving;
                }
            }
        }
    }
    (pieces, of)
}

fn paints_nothing(p: &PaintPrimitive) -> bool {
    matches!(p, PaintPrimitive::Rect { fills, stroke: None, effects, .. } if fills.is_empty() && effects.is_empty())
}

/// What a primitive may paint on, with room for its line and its light.
fn covered(p: &PaintPrimitive) -> Option<Rect> {
    let edge = |stroke: &Option<crate::render::anyrender_renderer::StrokeStyle>,
                effects: &[crate::render::anyrender_renderer::NodeEffect]| {
        let line = stroke.as_ref().map_or(0.0, |s| s.width * 2.0);
        let light = effects
            .iter()
            .map(|e| e.radius * 2.0 + e.spread.abs() + e.offset_x.abs().max(e.offset_y.abs()));
        light.fold(line, f64::max) + 1.0
    };
    let turned = |r: Rect, by: f64| {
        if by.abs() < 1e-9 {
            return r;
        }
        let turn = Affine::translate((r.x0, r.y0))
            * Affine::rotate(by)
            * Affine::translate((-r.x0, -r.y0));
        turn.transform_rect_bbox(r)
    };
    Some(match p {
        PaintPrimitive::Rect {
            x,
            y,
            width,
            height,
            stroke,
            effects,
            rotation,
            ..
        } => {
            let edge = edge(stroke, effects);
            turned(Rect::new(*x, *y, x + width, y + height), *rotation).inflate(edge, edge)
        }
        PaintPrimitive::Path {
            x,
            y,
            width,
            height,
            fill_paths,
            stroke_paths,
            stroke,
            effects,
            rotation,
            ..
        } => {
            let edge = edge(stroke, effects);
            // Authored paths may leave their node's box.
            let boxed = Rect::new(0.0, 0.0, *width, *height);
            let drawn = (fill_paths.iter().chain(stroke_paths))
                .filter_map(|d| parsed(d))
                .fold(boxed, |r, path| r.union(path.bounding_box()));
            let place = Affine::translate((*x, *y)) * Affine::rotate(*rotation);
            place.transform_rect_bbox(drawn).inflate(edge, edge)
        }
        PaintPrimitive::Text {
            x,
            y,
            text,
            font_size,
            line_height,
            width,
            letter_spacing,
            effects,
            ..
        } => {
            let edge = edge(&None, effects);
            let line = line_height.unwrap_or(font_size * 1.2).max(*font_size) * 1.3;
            // A line longer than its box runs out of it.
            let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
            let set = longest as f64 * (font_size * 0.8 + letter_spacing.max(0.0));
            let (wide, tall) = (width.max(set), line * text.lines().count().max(1) as f64);
            Rect::new(*x, *y, x + wide, y + tall).inflate(edge, edge)
        }
        _ => return None,
    })
}

/// The primitives of the nodes `keep` says yes to, with the groups and clips
/// they are in.
fn kept(primitives: &[PaintPrimitive], keep: &dyn Fn(NodeId) -> bool) -> Vec<usize> {
    let mut out = Vec::new();
    // What is open here, and whether it is in `out`.
    let mut open: Vec<(usize, bool)> = Vec::new();
    for (i, p) in primitives.iter().enumerate() {
        match p {
            PaintPrimitive::GroupStart { .. }
            | PaintPrimitive::ClipStart { .. }
            | PaintPrimitive::LayerStart { .. }
            | PaintPrimitive::MaskDefStart { .. }
            | PaintPrimitive::MaskApplyStart { .. } => open.push((i, false)),
            PaintPrimitive::GroupEnd { .. }
            | PaintPrimitive::ClipEnd { .. }
            | PaintPrimitive::LayerEnd { .. }
            | PaintPrimitive::MaskDefEnd { .. }
            | PaintPrimitive::MaskApplyEnd { .. } => {
                if let Some((_, true)) = open.pop() {
                    out.push(i);
                }
            }
            _ => {
                if node_of(p).is_some_and(keep) {
                    for (at, _) in open.iter_mut().filter(|(_, kept)| !kept) {
                        out.push(*at);
                    }
                    open.iter_mut().for_each(|(_, kept)| *kept = true);
                    out.push(i);
                }
            }
        }
    }
    out
}
