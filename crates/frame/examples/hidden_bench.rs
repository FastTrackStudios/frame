//! What a large face costs a frame when nearly all of it is out of sight:
//! loading it, a frame with nothing new, a move of the pointer, a feed, and
//! a part of it opened. CPU only: working the frame out and recording it.
//!
//! ```sh
//! cargo run --release -p frame --example hidden_bench
//! cargo run --release -p frame --example hidden_bench -- face.frame face.catalog.json [feed|*] [open=1+more=1 …]
//! ```
//!
//! It also prints a digest of the pixels in each state, to compare two
//! commits; `FRAME_SHOTS=<dir>` writes them as PNGs.

use std::time::Instant;

use frame::document::proto::Scene;
use frame::embed::cpu::{Rasterizer, snapshot};
use frame::embed::{DocumentView, Embed, EmbedHost, Pointer, Recording};
use frame::surface::proto::{Catalog, EntryId, ParamAddr, ParamKind, ParamValue, StreamFrame};
use frame::surface::runtime::Surface;

#[path = "../tests/support/big_face.rs"]
mod big_face;

struct Bench {
    embed: Embed,
    raster: Rasterizer,
    t: f64,
    feed: String,
}

impl Bench {
    fn paint(&mut self) {
        self.embed
            .paint(&mut Recording::new(), kurbo::Affine::IDENTITY, self.t);
    }

    fn feed(&mut self, i: u32) {
        let all: Vec<EntryId> = match self.feed.as_str() {
            "*" => {
                let streams = &self.embed.catalog().streams;
                streams.iter().map(|s| s.id.clone()).collect()
            }
            one => vec![EntryId::new(one)],
        };
        for id in all {
            let values = (0..128)
                .map(|k| -50.0 + f64::from((k * 7 + i * 3) % 29))
                .collect();
            self.embed.apply_frame(StreamFrame { id, values }, self.t);
        }
    }

    fn set(&mut self, addr: &str, real: f64) {
        let addr = ParamAddr::new(addr);
        let Some(p) = self.embed.catalog().param(&addr) else {
            eprintln!("no param {addr:?}");
            return;
        };
        let value = match &p.kind {
            ParamKind::Toggle => real,
            _ => p.range.to_normalized(real),
        };
        self.embed.apply_values([ParamValue { addr, value }]);
    }

    /// Run `f` and a frame, over and over: milliseconds, the middle one.
    fn time(&mut self, name: &str, n: u32, mut f: impl FnMut(&mut Self, u32)) {
        let mut each: Vec<f64> = (0..n)
            .map(|i| {
                self.t += 16.0;
                let at = Instant::now();
                f(self, i);
                self.embed.poll(self.t);
                self.paint();
                at.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        each.sort_by(f64::total_cmp);
        println!(
            "{name:<22} {:>8.2} ms (best {:.2}, worst {:.2})",
            each[each.len() / 2],
            each[0],
            each[each.len() - 1]
        );
    }

    fn digest(&mut self, name: &str) {
        for _ in 0..60 {
            self.t += 16.0;
            self.embed.poll(self.t);
            self.paint();
        }
        let px = snapshot(&mut self.raster, &mut self.embed, 1.0, self.t);
        println!("{name:<22} {}", &blake3::hash(&px.rgba).to_hex()[..16]);
        if let Ok(dir) = std::env::var("FRAME_SHOTS") {
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            px.save_png(path).expect("the picture");
        }
    }
}

fn read(face: &str, catalog: &str) -> (Scene, Catalog) {
    let text = std::fs::read_to_string(face).expect("the face");
    let scene = frame::document::text::parse(&text, Default::default()).expect("the markup");
    let json = std::fs::read_to_string(catalog).expect("the catalog");
    (scene, serde_json::from_str(&json).expect("a catalog"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (scene, catalog) = match args.as_slice() {
        [face, catalog, ..] => read(face, catalog),
        _ => (big_face::scene(), big_face::catalog()),
    };
    let feed = args.get(2).map_or("big/spectrum", String::as_str);
    let named = |a: &str| -> Vec<(String, f64)> {
        a.split('+')
            .filter_map(|a| a.split_once('='))
            .map(|(k, v)| (k.to_string(), v.parse().expect("a number")))
            .collect()
    };
    let opens: Vec<Vec<(String, f64)>> = if args.len() > 3 {
        args[3..].iter().map(|a| named(a)).collect()
    } else {
        let parts = ["big/open_3=1", "big/slots=1", "big/slots=1+big/pick_7=1"];
        parts.map(named).to_vec()
    };
    println!(
        "{} nodes in the document, {} params",
        scene.nodes.len(),
        catalog.params.len()
    );
    let size = scene
        .pages()
        .first()
        .and_then(|p| scene.node(*scene.node(*p)?.children.first()?))
        .map_or((800.0, 540.0), |n| (n.size.width, n.size.height));

    let at = Instant::now();
    let view = DocumentView::new(Surface::from_scene(scene), catalog, EmbedHost::Strip);
    let mut embed = Embed::new(view, EmbedHost::Strip);
    embed.set_size(size.0, size.1);
    println!(
        "{:<22} {:>8.2} ms (laid out twice)",
        "load",
        at.elapsed().as_secs_f64() * 1000.0
    );
    println!(
        "{} nodes and {} controls at rest",
        embed.runtime().surface().scene.nodes.len(),
        embed.runtime().surface().controls.len()
    );
    let mut b = Bench {
        embed,
        raster: Rasterizer::new(),
        t: 0.0,
        feed: feed.to_string(),
    };
    b.feed(0);
    b.paint();
    b.time("idle", 15, |_, _| {});
    b.digest("idle");
    b.time("pointer move", 15, |b, i| {
        let (x, y) = (300.0 + f64::from(i) * 3.0, 200.0 + f64::from(i) * 9.0);
        b.embed.pointer(Pointer::Move { x, y }, b.t);
    });
    b.digest("moved");
    b.time("one feed", 15, |b, i| b.feed(i));
    b.digest("fed");
    for params in &opens {
        let name = params.last().map_or("", |p| p.0.as_str());
        b.time(&format!("open {name}"), 1, |b, _| {
            for (addr, on) in params {
                b.set(addr, *on);
            }
        });
        b.time("  while open", 7, |_, _| {});
        b.digest(&name.replace('/', "_"));
        b.time("  close", 1, |b, _| {
            for (addr, _) in params {
                b.set(addr, 0.0);
            }
        });
    }
    b.digest("closed");
}
