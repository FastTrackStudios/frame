//! Control state → document ops on the control's slot nodes.
//!
//! The design is authored once (in frame, or imported from Figma); a
//! control only *adjusts* the nodes its slots name: it rotates a needle,
//! sweeps an arc, grows a fill, moves a thumb, writes a readout. The ops are
//! computed from the pristine design every frame and applied to a render
//! copy, so the authored scene is never mutated and nothing drifts.
//!
//! Conventions (documented in the authoring reference):
//! - A needle is drawn at the *center* of its sweep (pointing up for a
//!   standard knob) and rotates about the center of its parent.
//! - Fill/thumb/peak-hold nodes are drawn at *full* extent / *top* position
//!   and are scaled/moved along the control's axis within their parent. A
//!   gauge has no axis of its own: a fill grows along its long side, a thumb
//!   along its lane's.
//! - A gauge's or meter's `Led`s are a ladder: lamp `i` of `n` lights at
//!   position `(i + 1) / n`. An unlit `Led` also stops giving off light.
//! - A `Glow`'s opacity (and so its light) is the position.

use std::f64::consts::PI;

use crate::document::proto::{
    Node, NodeId, NodeKind, Op, Paint, PaintKind, Prop, Scene, Size, TextData, Transform,
};
use crate::surface::proto::{Control, ControlKind, Orientation, SlotRole};

use crate::surface::runtime::plot::Trace;

/// What a control currently shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ControlState {
    /// Control position, 0..1.
    pub position: f64,
    /// Neutral at center: arcs grow from the middle.
    pub bipolar: bool,
    /// Where the value arc starts (0..1), when it says.
    pub arc_from: Option<f64>,
    /// Formatted value for `Value` slots.
    pub value_text: Option<String>,
    /// Parameter name for `Label` slots.
    pub label_text: Option<String>,
    /// Peak-hold position (meters), 0..1.
    pub peak: Option<f64>,
    /// Modulation extent (positions) for `ModArc` slots.
    pub mod_range: Option<(f64, f64)>,
    /// Where what moves the value has it now (unit).
    pub moved_to: Option<f64>,
    /// The value's unit, for `Unit` slots; the text is then without it.
    pub unit_text: Option<String>,
    /// Overrides the on/off reading of `position` for `Led` slots (radio
    /// buttons are lit when *their* option is selected).
    pub lit: Option<bool>,
    /// A plot's or curve's points for `Trace` / `Area` / `Marker` slots.
    pub trace: Option<Trace>,
    /// A handle's place in its parent, unit space (`x` right, `y` up);
    /// `None` on an axis it doesn't move along.
    pub handle: Option<(Option<f64>, Option<f64>)>,
    /// Selection, hover, tint, text editing, marquee, menu highlight.
    pub ui: crate::surface::runtime::visual_ui::Interaction,
}

impl ControlState {
    fn on(&self) -> bool {
        self.lit.unwrap_or(self.position >= 0.5)
    }
}

/// Ops that make `scene` show `state` for the control on `control_node`, on
/// those of its slots that are `drawn`: one that colours a whole panel has
/// hundreds, and a reading of a meter draws a few.
#[must_use]
pub fn control_ops(
    scene: &Scene,
    control_node: NodeId,
    control: &Control,
    state: &ControlState,
    drawn: &dyn Fn(NodeId) -> bool,
) -> Vec<Op> {
    let mut ops = Vec::new();
    let axis = match control.kind {
        ControlKind::Fader { orientation } | ControlKind::Meter { orientation } => {
            Some(orientation)
        }
        _ => None,
    };
    // A gauge's lamps (Led slots, in order) light one by one: lamp i of n
    // at position (i + 1) / n. Its binding's curve puts each threshold there.
    let ladder = matches!(
        control.kind,
        ControlKind::Gauge { .. } | ControlKind::Meter { .. }
    );
    let lamps = control.slots_of(SlotRole::Led).count();
    let mut lamp = 0usize;
    let sweep = match control.kind {
        ControlKind::Knob { sweep_degrees } | ControlKind::Gauge { sweep_degrees, .. } => {
            sweep_degrees
        }
        _ => 270.0,
    };
    // A handle moves itself: centred on its point in its parent.
    if let (Some(uv), Some(node)) = (state.handle, scene.node(control_node)) {
        let parent = node
            .parent
            .and_then(|p| scene.node(p))
            .map_or(node.size, |p| p.size);
        let (tx, ty) = handle_offset(node, parent, uv);
        if (tx, ty) != (node.transform.tx, node.transform.ty) {
            ops.push(set(
                control_node,
                Prop::Transform(Transform {
                    tx,
                    ty,
                    ..node.transform
                }),
            ));
        }
    }
    for slot in &control.slots {
        let id = NodeId(slot.node);
        if !drawn(id) {
            // Every lamp has its number, seen or not.
            lamp += usize::from(slot.role == SlotRole::Led && scene.node(id).is_some());
            continue;
        }
        let Some(node) = scene.node(id) else { continue };
        let parent = node
            .parent
            .and_then(|p| scene.node(p))
            .map_or(node.size, |p| p.size);
        match slot.role {
            SlotRole::Trace | SlotRole::Area => {
                let d = state.trace.as_ref().filter(|t| !t.is_empty()).map(|t| {
                    let (w, h) = (node.size.width, node.size.height);
                    if slot.role == SlotRole::Trace {
                        let dot = (node.stroke.weight * 1.2).max(1.5);
                        t.line(w, h, dot)
                    } else {
                        t.area(w, h)
                    }
                });
                match d.filter(|d| !d.is_empty()) {
                    Some(d) => {
                        if !matches!(node.kind, NodeKind::Vector) {
                            ops.push(set(id, Prop::Kind(NodeKind::Vector)));
                        }
                        ops.push(set(id, Prop::FillGeometry(vec![d])));
                        if !node.stroke_geometry.is_empty() {
                            ops.push(set(id, Prop::StrokeGeometry(Vec::new())));
                        }
                    }
                    None => ops.push(set(id, Prop::Visible(false))),
                }
            }
            SlotRole::Marker => match state.trace.as_ref().and_then(|t| t.marker) {
                Some((u, v)) => {
                    let (tx, ty) = handle_offset(node, parent, (Some(u), Some(v)));
                    ops.push(set(
                        id,
                        Prop::Transform(Transform {
                            tx,
                            ty,
                            ..node.transform
                        }),
                    ));
                }
                None => ops.push(set(id, Prop::Visible(false))),
            },
            SlotRole::Needle => {
                let angle = (state.position - 0.5) * sweep.to_radians();
                let pivot = (parent.width * 0.5, parent.height * 0.5);
                ops.push(set(
                    id,
                    Prop::Transform(rotate_about(node.transform, angle, pivot)),
                ));
            }
            SlotRole::ValueArc => {
                let start = if state.bipolar { 0.5 } else { 0.0 };
                let from = state.arc_from.unwrap_or(start);
                arc_ops(&mut ops, node, sweep, from, state.position);
            }
            SlotRole::ModArc => match state.mod_range {
                Some((lo, hi)) => arc_ops(&mut ops, node, sweep, lo, hi),
                None => ops.push(set(id, Prop::Visible(false))),
            },
            SlotRole::ModNeedle => match state.moved_to {
                Some(at) => {
                    let angle = (at - 0.5) * sweep.to_radians();
                    let pivot = (parent.width * 0.5, parent.height * 0.5);
                    let turned = rotate_about(node.transform, angle, pivot);
                    ops.push(set(id, Prop::Transform(turned)));
                }
                None => ops.push(set(id, Prop::Visible(false))),
            },
            // Without a stated orientation (a gauge's bar, an LED row), a
            // fill grows along its own long side and a thumb travels along
            // its lane's.
            SlotRole::Fill => fill_ops(
                &mut ops,
                node,
                axis.unwrap_or_else(|| long_axis(node.size)),
                state.position,
            ),
            SlotRole::Uncovered => {
                let axis = axis.unwrap_or_else(|| long_axis(node.size));
                fill_ops(&mut ops, node, axis, state.position);
                uncover_ops(&mut ops, node, axis, state.position);
            }
            SlotRole::Thumb => {
                ops.push(set(
                    id,
                    Prop::Transform(along(
                        node,
                        parent,
                        axis.unwrap_or_else(|| long_axis(parent)),
                        state.position,
                    )),
                ));
            }
            SlotRole::PeakHold => match state.peak {
                Some(p) => ops.push(set(
                    id,
                    Prop::Transform(along(
                        node,
                        parent,
                        axis.unwrap_or_else(|| long_axis(parent)),
                        p,
                    )),
                )),
                None => ops.push(set(id, Prop::Visible(false))),
            },
            SlotRole::Glow => {
                let opacity = node.opacity * state.position.clamp(0.0, 1.0);
                ops.push(set(id, Prop::Opacity(opacity)));
            }
            SlotRole::Value => {
                // A text being edited shows its buffer; an empty text hides.
                if let Some(e) = &state.ui.edit {
                    text_ops(&mut ops, node, &e.text);
                } else if state.ui.empty {
                    ops.push(set(id, Prop::Visible(false)));
                } else if let Some(text) = &state.value_text {
                    text_ops(&mut ops, node, text);
                }
            }
            SlotRole::Unit => {
                if let Some(unit) = &state.unit_text {
                    text_ops(&mut ops, node, unit);
                }
            }
            SlotRole::Label => {
                // Authored labels win; empty or `{…}` placeholders get the name.
                let authored = node
                    .text()
                    .is_some_and(|t| !t.characters.is_empty() && !t.characters.starts_with('{'));
                if let (false, Some(text)) = (authored, &state.label_text) {
                    text_ops(&mut ops, node, text);
                }
            }
            SlotRole::Selected
            | SlotRole::Hovered
            | SlotRole::Caret
            | SlotRole::After
            | SlotRole::TextSelection
            | SlotRole::Placeholder
            | SlotRole::Marquee
            | SlotRole::Highlight
            | SlotRole::Tint
            | SlotRole::Pointer
            | SlotRole::Link
            | SlotRole::Takes
            | SlotRole::TakesOver
            | SlotRole::CarryLine
            | SlotRole::On
            | SlotRole::Off => crate::surface::runtime::visual_ui::slot_ops(
                &mut ops,
                node,
                slot.role,
                state.on(),
                &state.ui,
            ),
            // Placed with the canvas they are on (`runtime::peaks`).
            SlotRole::PeakMarker | SlotRole::PeakLabel => {}
            SlotRole::Led => {
                let on = if ladder && lamps > 0 {
                    let at = (lamp + 1) as f64 / lamps as f64;
                    lamp += 1;
                    state.position >= at - 1e-9
                } else {
                    state.on()
                };
                let opacity = if on { node.opacity } else { node.opacity * 0.2 };
                ops.push(set(id, Prop::Opacity(opacity)));
                // An unlit lamp is a dark lens, not a dim light.
                if !on && node.emission.is_some() {
                    ops.push(set(id, Prop::Emission(None)));
                }
            }
        }
    }
    ops
}

/// Ops that lay the sweeps of colour in `control`'s arcs, as they are in
/// `drawn` (another control may have tinted them), along the arcs shown.
/// Their first and last colours go on past the ends, up to the far side of
/// the circle.
pub(super) fn sweep_ops(drawn: &Scene, control: &Control, state: &ControlState) -> Vec<Op> {
    let (ControlKind::Knob { sweep_degrees } | ControlKind::Gauge { sweep_degrees, .. }) =
        control.kind
    else {
        return Vec::new();
    };
    let low = if state.bipolar { 0.5 } else { 0.0 };
    let angle = |at: f64| (at.clamp(0.0, 1.0) - 0.5) * sweep_degrees;
    let (from, to) = (angle(state.arc_from.unwrap_or(low)), angle(state.position));
    let start = (from + to) / 2.0 - 180.0;
    let along = |fill: &Paint| {
        let mut fill = fill.clone();
        if let PaintKind::AngularGradient { stops, transform } = &mut fill.kind {
            *transform = Some(crate::surface::kit::draw::sweep_from(start));
            for s in stops.iter_mut() {
                s.position = (from + s.position * (to - from) - start) / 360.0;
            }
            if to < from {
                stops.reverse();
            }
        }
        fill
    };
    let arcs = control
        .slots_of(SlotRole::ValueArc)
        .filter_map(|n| drawn.node(NodeId(n)));
    arcs.map(|node| set(node.id, Prop::Fills(node.fills.iter().map(along).collect())))
        .collect()
}

/// Where a node centred on unit point `(u, v)` of its parent (`v` up) sits:
/// its translation. An axis given as `None` keeps the authored offset.
#[must_use]
pub fn handle_offset(node: &Node, parent: Size, (u, v): (Option<f64>, Option<f64>)) -> (f64, f64) {
    let tx = u.map_or(node.transform.tx, |u| {
        u.clamp(0.0, 1.0) * parent.width - node.size.width / 2.0
    });
    let ty = v.map_or(node.transform.ty, |v| {
        (1.0 - v.clamp(0.0, 1.0)) * parent.height - node.size.height / 2.0
    });
    (tx, ty)
}

/// The axis along a box's longer side (vertical for a square).
fn long_axis(size: Size) -> Orientation {
    if size.width > size.height {
        Orientation::Horizontal
    } else {
        Orientation::Vertical
    }
}

fn set(id: NodeId, prop: Prop) -> Op {
    Op::Set { id, prop }
}

/// `R(angle)` about `pivot` (parent space), applied after `t`.
fn rotate_about(t: Transform, angle: f64, (px, py): (f64, f64)) -> Transform {
    let (s, c) = angle.sin_cos();
    // M = T(p) · R · T(-p) · t
    let r = |x: f64, y: f64| (c * x - s * y, s * x + c * y);
    let (a, cc) = r(t.a, t.c);
    let (b, d) = r(t.b, t.d);
    let (rx, ry) = r(t.tx - px, t.ty - py);
    Transform {
        a,
        b,
        tx: rx + px,
        c: cc,
        d,
        ty: ry + py,
    }
}

/// Where a thumb/marker sits for `position` along the axis of its parent.
fn along(node: &Node, parent: Size, axis: Orientation, position: f64) -> Transform {
    let p = position.clamp(0.0, 1.0);
    let mut t = node.transform;
    match axis {
        Orientation::Vertical => t.ty = (parent.height - node.size.height).max(0.0) * (1.0 - p),
        Orientation::Horizontal => t.tx = (parent.width - node.size.width).max(0.0) * p,
    }
    t
}

/// Grow a fill from the axis origin (bottom / left).
fn fill_ops(ops: &mut Vec<Op>, node: &Node, axis: Orientation, position: f64) {
    let p = position.clamp(0.0, 1.0);
    let mut size = node.size;
    let mut t = node.transform;
    match axis {
        Orientation::Vertical => {
            size.height = node.size.height * p;
            t.ty = node.transform.ty + node.size.height - size.height;
        }
        Orientation::Horizontal => size.width = node.size.width * p,
    }
    ops.push(set(node.id, Prop::Size(size)));
    ops.push(set(node.id, Prop::Transform(t)));
    ops.push(set(node.id, Prop::Visible(p > 0.0 && node.visible)));
}

/// Put `node`'s gradients where they would be were it drawn in full, on what
/// [`fill_ops`] leaves of it.
fn uncover_ops(ops: &mut Vec<Op>, node: &Node, axis: Orientation, position: f64) {
    let p = position.clamp(0.0, 1.0);
    if p <= 0.0 {
        return;
    }
    // From the whole node's unit square to that of the part that is left.
    let onto = match axis {
        Orientation::Vertical => Transform {
            d: 1.0 / p,
            ty: (p - 1.0) / p,
            ..Transform::IDENTITY
        },
        Orientation::Horizontal => Transform {
            a: 1.0 / p,
            ..Transform::IDENTITY
        },
    };
    let put = |t: Transform| Transform {
        a: onto.a * t.a,
        b: onto.a * t.b,
        tx: onto.a * t.tx + onto.tx,
        c: onto.d * t.c,
        d: onto.d * t.d,
        ty: onto.d * t.ty + onto.ty,
    };
    ops.push(set(
        node.id,
        Prop::Fills(node.fills.iter().map(|f| regradient(f, put)).collect()),
    ));
}

/// `paint` with its gradient's transform through `put`; a flat one as it is.
pub(super) fn regradient(paint: &Paint, put: impl Fn(Transform) -> Transform) -> Paint {
    let mut paint = paint.clone();
    if let PaintKind::LinearGradient { transform, .. }
    | PaintKind::RadialGradient { transform, .. }
    | PaintKind::AngularGradient { transform, .. } = &mut paint.kind
    {
        *transform = Some(put(transform.unwrap_or(Transform::IDENTITY)));
    }
    paint
}

/// Replace a node's outline with an annular sector for positions `from..to`.
/// The node's `dash_offset` (px) takes both ends that much further along (a
/// blurred line's light goes past its ends), its corner radius rounds them.
fn arc_ops(ops: &mut Vec<Op>, node: &Node, sweep_degrees: f64, from: f64, to: f64) {
    let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
    let start = -sweep_degrees.to_radians() * 0.5;
    let a0 = start + lo.clamp(0.0, 1.0) * sweep_degrees.to_radians();
    let a1 = start + hi.clamp(0.0, 1.0) * sweep_degrees.to_radians();
    if a1 - a0 < 1e-4 {
        ops.push(set(node.id, Prop::Visible(false)));
        return;
    }
    let (w, h) = (node.size.width, node.size.height);
    let outer = w.min(h) * 0.5;
    let thickness = if node.stroke.paints.iter().any(|p| p.visible) && node.stroke.weight > 0.0 {
        node.stroke.weight
    } else {
        (outer * 0.14).max(2.0)
    };
    let inner = (outer - thickness).max(0.0);
    let past = node.stroke.dash_offset / ((inner + outer) * 0.5).max(1.0);
    let (a0, a1) = (a0 - past, a1 + past);
    if a1 - a0 < 1e-4 {
        ops.push(set(node.id, Prop::Visible(false)));
        return;
    }
    let round = node.corner_radii.top_left;
    let d = annular_sector((w * 0.5, h * 0.5), (inner, outer), (a0, a1), round);
    if !matches!(node.kind, NodeKind::Vector) {
        ops.push(set(node.id, Prop::Kind(NodeKind::Vector)));
    }
    ops.push(set(node.id, Prop::FillGeometry(vec![d])));
    ops.push(set(node.id, Prop::StrokeGeometry(Vec::new())));
    ops.push(set(node.id, Prop::Visible(node.visible)));
}

/// SVG path of a ring sector, its four corners rounded by `round`; angles in
/// radians, 0 = up, clockwise.
fn annular_sector(
    (cx, cy): (f64, f64),
    (r_in, r_out): (f64, f64),
    (a0, a1): (f64, f64),
    round: f64,
) -> String {
    let pt = |r: f64, a: f64| (cx + r * a.sin(), cy - r * a.cos());
    let round = round.min((r_out - r_in) * 0.5).min((a1 - a0) * r_in * 0.5);
    if round < 0.05 {
        let large = i32::from(a1 - a0 > PI);
        let (x0, y0) = pt(r_out, a0);
        let (x1, y1) = pt(r_out, a1);
        let (x2, y2) = pt(r_in, a1);
        let (x3, y3) = pt(r_in, a0);
        return format!(
            "M {x0:.3} {y0:.3} A {r_out:.3} {r_out:.3} 0 {large} 1 {x1:.3} {y1:.3} L {x2:.3} {y2:.3} A {r_in:.3} {r_in:.3} 0 {large} 0 {x3:.3} {y3:.3} Z"
        );
    }
    let (far, near) = (round / r_out, round / r_in);
    let large = |turn: f64| i32::from(a1 - a0 - 2.0 * turn > PI);
    let (x0, y0) = pt(r_out, a0 + far);
    let (x1, y1) = pt(r_out, a1 - far);
    let (x2, y2) = pt(r_out - round, a1);
    let (x3, y3) = pt(r_in + round, a1);
    let (x4, y4) = pt(r_in, a1 - near);
    let (x5, y5) = pt(r_in, a0 + near);
    let (x6, y6) = pt(r_in + round, a0);
    let (x7, y7) = pt(r_out - round, a0);
    let ((ax, ay), (bx, by)) = (pt(r_out, a1), pt(r_in, a1));
    let ((cx, cy), (dx, dy)) = (pt(r_in, a0), pt(r_out, a0));
    let (out, back) = (large(far), large(near));
    format!(
        "M {x0:.3} {y0:.3} A {r_out:.3} {r_out:.3} 0 {out} 1 {x1:.3} {y1:.3} \
         Q {ax:.3} {ay:.3} {x2:.3} {y2:.3} L {x3:.3} {y3:.3} Q {bx:.3} {by:.3} {x4:.3} {y4:.3} \
         A {r_in:.3} {r_in:.3} 0 {back} 0 {x5:.3} {y5:.3} \
         Q {cx:.3} {cy:.3} {x6:.3} {y6:.3} L {x7:.3} {y7:.3} Q {dx:.3} {dy:.3} {x0:.3} {y0:.3} Z"
    )
}

/// Swap a text node's characters (keeping its style; dropping exported
/// glyph outlines so the new text is shaped live).
fn text_ops(ops: &mut Vec<Op>, node: &Node, text: &str) {
    let mut data: TextData = node.text().cloned().unwrap_or_default();
    if data.characters == text && node.fill_geometry.is_empty() {
        return;
    }
    data.characters = text.to_string();
    if let Some(first) = data.runs.first().cloned() {
        data.runs = vec![crate::document::proto::TextRun {
            text: text.to_string(),
            ..first
        }];
    }
    ops.push(set(node.id, Prop::Kind(NodeKind::Text(data))));
    if !node.fill_geometry.is_empty() {
        ops.push(set(node.id, Prop::FillGeometry(Vec::new())));
    }
}
