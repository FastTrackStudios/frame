//! A panel in three layers is the panel painted whole, whatever is done to
//! it, and while only its feeds move only what they move is painted.

use frame::document::proto::Scene;
use frame::document::proto::motion::{Motion, Target};
use frame::embed::cpu::Rasterizer;
use frame::embed::{
    Button, DocumentView, Embed, EmbedHost, Modifiers, PanelLayer, Pointer, Recording,
};
use frame::surface::proto::*;
use frame::surface::runtime::Surface;
use kurbo::Affine;
use peniko::Color;

#[path = "support/big_face.rs"]
mod big_face;

const STILL: [PanelLayer; 2] = [PanelLayer::Under, PanelLayer::Over];

/// The same panel twice, played the same: one painted whole, one in layers
/// that are painted again only when they say so.
struct Pair {
    whole: Embed,
    layered: Embed,
    under: Recording,
    over: Recording,
    t: f64,
}

impl Pair {
    fn new() -> Self {
        let mut pair = Self::unfed();
        pair.feed(0);
        pair
    }

    fn unfed() -> Self {
        Self::of(&big_face::scene())
    }

    fn of(scene: &Scene) -> Self {
        let embed = || {
            let surface = Surface::from_scene(scene.clone());
            let view = DocumentView::new(surface, big_face::catalog(), EmbedHost::Strip);
            let mut embed = Embed::new(view, EmbedHost::Strip);
            embed.set_size(big_face::W, big_face::H);
            embed
        };
        Self {
            whole: embed(),
            layered: embed(),
            under: Recording::new(),
            over: Recording::new(),
            t: 0.0,
        }
    }

    fn both(&mut self, act: impl Fn(&mut Embed, f64)) {
        act(&mut self.whole, self.t);
        act(&mut self.layered, self.t);
    }

    fn feed(&mut self, i: u32) {
        let values: Vec<f64> = (0..128)
            .map(|k| -50.0 + f64::from((k * 7 + i * 3) % 29))
            .collect();
        let id = EntryId::new("big/spectrum");
        self.both(|e, t| {
            let (id, values) = (id.clone(), values.clone());
            e.apply_frame(StreamFrame { id, values }, t);
        });
    }

    fn set(&mut self, addr: &str, value: f64) {
        let addr = ParamAddr::new(addr);
        self.both(|e, _| {
            let addr = addr.clone();
            e.apply_values([ParamValue { addr, value }]);
        });
    }

    fn pointer(&mut self, event: Pointer) {
        self.both(|e, t| {
            e.pointer(event, t);
        });
    }

    /// 16 ms on: which still layers were painted, once both pictures are
    /// found to be the same.
    fn frame(&mut self, what: &str) -> Vec<PanelLayer> {
        self.t += 16.0;
        self.both(|e, t| {
            e.set_clock(t / 1000.0);
            e.poll(t);
        });
        self.layered.sort_layers(self.t);
        let mut painted = Vec::new();
        for layer in STILL {
            if !self.layered.layer_stale(layer) {
                continue;
            }
            let kept = match layer {
                PanelLayer::Over => &mut self.over,
                _ => &mut self.under,
            };
            kept.clear();
            self.layered
                .paint_layer(layer, kept, Affine::IDENTITY, self.t);
            painted.push(layer);
        }
        let mut moving = Recording::new();
        (self.layered).paint_layer(PanelLayer::Moving, &mut moving, Affine::IDENTITY, self.t);

        let (w, h) = (big_face::W as u32, big_face::H as u32);
        let mut raster = Rasterizer::new();
        let whole = raster.render(w, h, 1.0, Color::BLACK, |c, at| {
            self.whole.paint(c, at, self.t);
        });
        let stacked = raster.render(w, h, 1.0, Color::BLACK, |c, at| {
            for layer in [&self.under, &moving, &self.over] {
                layer.replay(c, at);
            }
        });
        let off = (whole.rgba.iter().zip(&stacked.rgba))
            .filter(|(a, b)| a.abs_diff(**b) > 1)
            .count();
        assert_eq!(
            off, 0,
            "{what}, at {} ms: the layers make another picture",
            self.t
        );
        painted
    }
}

#[test]
fn the_layers_put_together_are_the_panel() {
    let mut pair = Pair::new();
    // The dots are over the spectrum.
    assert_eq!(pair.frame("first"), STILL);
    pair.set("big/b2_freq", 0.71);
    pair.set("big/b2_level", 0.2);
    pair.frame("a band moved");
    pair.set("big/open_3", 1.0);
    pair.frame("an editor over the display");
    pair.feed(5);
    pair.frame("fed under the editor");
    pair.set("big/pick_9", 1.0);
    pair.frame("a picker over both");
    pair.set("big/open_3", 0.0);
    pair.set("big/slots", 1.0);
    pair.frame("another page");
    pair.set("big/slots", 0.0);
    pair.set("big/pick_9", 0.0);
    pair.frame("back");
    pair.pointer(Pointer::Move { x: 40.0, y: 340.0 });
    for _ in 0..4 {
        pair.frame("a knob under the pointer");
    }
    let (button, mods) = (Button::Left, Modifiers::default());
    let (x, y) = (40.0, 340.0);
    pair.pointer(Pointer::Down { x, y, button, mods });
    for k in 1..5 {
        let y = y - 6.0 * f64::from(k);
        pair.pointer(Pointer::Move { x, y });
        pair.frame("the knob turned");
    }
    pair.pointer(Pointer::Up { x, y, button });
    pair.frame("and let go");
}

#[test]
fn what_stands_still_is_not_painted_while_the_sound_moves() {
    let mut pair = Pair::new();
    pair.frame("first");
    // (Until the motions have come to rest.)
    for _ in 0..80 {
        pair.t += 16.0;
        let t = pair.t;
        pair.both(|e, _| {
            e.poll(t);
        });
    }
    pair.frame("at rest");
    for i in 1..7 {
        pair.feed(i);
        assert_eq!(pair.frame("only fed"), []);
        assert!(
            pair.layered.layer_stale(PanelLayer::Moving),
            "the spectrum moved"
        );
    }
    pair.frame("fed nothing new");
    assert!(!pair.layered.layer_stale(PanelLayer::Moving));
}

#[test]
fn what_had_nothing_to_show_is_painted_as_soon_as_it_has() {
    let mut pair = Pair::unfed();
    pair.frame("silence");
    pair.frame("still");
    for i in 0..3 {
        pair.feed(i);
        pair.frame("music");
    }
}

#[test]
fn what_a_value_fades_stands_still_until_the_value_is_set() {
    let mut scene = big_face::scene();
    for node in scene.nodes.values_mut() {
        if node.name == "area {n}" {
            node.motion
                .push(Motion::new(Target::Opacity).input("norm(big/b{n}_k0)"));
        }
    }
    let mut pair = Pair::of(&scene);
    pair.set("big/b2_k0", 0.5);
    pair.feed(0);
    // The dots stand on the spectrum, and are not drawn again with it.
    assert_eq!(pair.frame("first"), STILL);
    for i in 1..4 {
        pair.feed(i);
        assert_eq!(pair.frame("only fed"), []);
    }
    pair.set("big/b2_k0", 0.9);
    assert_eq!(pair.frame("faded"), [PanelLayer::Over]);
}

#[test]
fn a_colour_of_the_whole_panel_is_on_what_moves_too() {
    // Over the spectrum stands a mark, so every layer has something of it.
    let mark = "<Frame id=\"00000000-0000-0000-0000-00000000f00d\" name=\"mark\" x=300 y=100 w=40 h=20 \
                fill=\"#ffffff\"></Frame></Frame></Page>";
    let markup = big_face::markup().replacen("</Frame></Page>", mark, 1);
    let parsed = |markup: &str| {
        frame::document::text::parse(markup, Default::default()).expect("the markup")
    };
    let plain = parsed(&markup);
    let mut tint = Control::new(ControlKind::Readout).bound(Binding::param("big/b1_k0"));
    tint.tint = vec!["#ff4000".into(), "#0040ff".into()];
    for name in ["line", "ground", "display", "slots", "face", "mark"] {
        let node = plain.nodes.values().find(|n| n.name == name).expect(name);
        tint = tint.slot(SlotRole::Tint, node.id.0);
    }
    let control = serde_json::to_string(&tint).unwrap();
    let markup = markup.replacen(
        "name=\"face\"",
        &format!("name=\"face\" control={{{control}}}"),
        1,
    );
    let mut pair = Pair::of(&parsed(&markup));
    pair.feed(0);
    pair.frame("first");
    for (i, at) in [0.2, 0.9].into_iter().enumerate() {
        pair.set("big/b1_k0", at);
        assert_eq!(pair.frame("another colour"), STILL);
        pair.feed(i as u32 + 1);
        assert_eq!(pair.frame("only fed"), []);
    }
    pair.set("big/slots", 1.0);
    pair.frame("a page of the panel opened");
}
