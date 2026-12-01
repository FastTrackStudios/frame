//! The theme runtime measured on the job a DAW host gives it: a track
//! panel, an arrangement of 100 tracks × 50 items, a mixer of 64 strips
//! with moving meters, a MIDI editor's keys and notes (`benches/pack`).
//!
//! ```sh
//! cargo run --release --example theme_bench            # the table
//! cargo run --release --example theme_bench -- --check # fail on a broken bound
//! ```
//!
//! Times are the best of several runs (the machine is shared); allocation
//! counts are exact. Everything is painted into a [`Recording`], the
//! command list a host's scene holds, so the figures include building the
//! commands and exclude rasterising them.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use frame::theme::runtime::{Recording, Rgba, Schema, Theme, Value};
use kurbo::{Affine, Point};

struct Counting;

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: defers to `System` for every operation; the counters are atomics.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller's contract is `System::alloc`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System` with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(new_size as u64, Ordering::Relaxed);
        // SAFETY: `ptr` came from `System` with this layout.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const SOURCES: &[(&str, &str)] = &[
    ("tokens.frame", include_str!("../benches/pack/tokens.frame")),
    (
        "controls.frame",
        include_str!("../benches/pack/controls.frame"),
    ),
    ("tcp.frame", include_str!("../benches/pack/tcp.frame")),
    (
        "arrange.frame",
        include_str!("../benches/pack/arrange.frame"),
    ),
    ("strip.frame", include_str!("../benches/pack/strip.frame")),
    ("editor.frame", include_str!("../benches/pack/editor.frame")),
    ("band.frame", include_str!("../benches/pack/band.frame")),
    ("list.frame", include_str!("../benches/pack/list.frame")),
];

const TRACKS: usize = 100;
const ITEMS_PER_TRACK: usize = 50;
const STRIPS: usize = 64;
const KEYS: usize = 128;
const NOTES: usize = 10_000;
const CHIPS: usize = 1_000;

/// A chord chart's names: a band of chips repeats a song's few chords.
const CHORDS: &[&str] = &[
    "C", "Am", "F", "G", "Em", "Dm7", "G7", "Cmaj7", "Fmaj7/A", "Bb", "Gsus4", "E7/G#", "Am/G",
    "D", "A7", "Bm7b5", "Ebmaj7", "Ab", "Db9", "F#m7", "B7", "Esus2", "C/E", "G/B",
];

/// The host's fields, in slot order. One schema for every page, as a host
/// has today.
const STATIC: &[&str] = &[
    "track.name",
    "track.color",
    "track.mute",
    "track.solo",
    "track.armed",
    "track.selected",
    "track.folder",
    "track.fx",
    "track.volume",
    "track.pan",
    "row.indent",
    "row.number",
    "ui.recording",
    "ui.hover",
    "item.name",
    "item.color",
    "item.selected",
    "item.muted",
    "item.fade_in",
    "item.fade_out",
    "key.black",
    "key.pressed",
    "key.name",
    "note.velocity",
    "note.selected",
    "mark.text",
    "mark.selected",
];
const LIVE: &[&str] = &["strip.fader", "meter.l", "meter.r"];

fn schema() -> Schema {
    let s = STATIC.iter().fold(Schema::new(), |s, f| s.field(f));
    LIVE.iter().fold(s, |s, f| s.live(f))
}

fn slot(name: &str) -> usize {
    STATIC
        .iter()
        .chain(LIVE)
        .position(|f| *f == name)
        .expect("a field of the schema")
}

fn color(i: usize) -> Value {
    const HUES: [&str; 6] = [
        "#3b82f6", "#22c55e", "#eab308", "#ef4444", "#a855f7", "#14b8a6",
    ];
    Value::Color(Rgba::from_hex(HUES[i % HUES.len()]).expect("a colour"))
}

/// One instance's values: every field of the schema, as a host fills it.
fn values(i: usize) -> Vec<Value> {
    let mut v = vec![Value::Missing; STATIC.len() + LIVE.len()];
    let mut set = |name: &str, value: Value| v[slot(name)] = value;
    set("track.name", Value::text(&format!("Track {}", i + 1)));
    set("track.color", color(i));
    set("track.mute", Value::Bool(i.is_multiple_of(5)));
    set("track.solo", Value::Bool(i.is_multiple_of(11)));
    set("track.armed", Value::Bool(i.is_multiple_of(7)));
    set("track.selected", Value::Bool(i.is_multiple_of(9)));
    set("track.folder", Value::Bool(i.is_multiple_of(10)));
    set("track.fx", Value::Num((i % 4) as f64));
    set("track.volume", Value::Num((i % 10) as f64 / 10.0));
    set("track.pan", Value::Num((i % 7) as f64 / 7.0));
    set("row.indent", Value::Num((i % 3) as f64 * 12.0));
    set("row.number", Value::text(&format!("{}", i + 1)));
    set("ui.recording", Value::Bool(true));
    set("ui.hover", Value::text(""));
    set("item.name", Value::text(&format!("Take {}", i + 1)));
    set("item.color", color(i / 3));
    set("item.selected", Value::Bool(i.is_multiple_of(13)));
    set("item.muted", Value::Bool(i.is_multiple_of(17)));
    set("item.fade_in", Value::Num((i % 4) as f64 * 3.0));
    set("item.fade_out", Value::Num((i % 5) as f64 * 3.0));
    set(
        "key.black",
        Value::Bool(matches!(i % 12, 1 | 3 | 6 | 8 | 10)),
    );
    set("key.pressed", Value::Bool(i.is_multiple_of(19)));
    set(
        "key.name",
        Value::text(&if i.is_multiple_of(12) {
            format!("C{}", i / 12)
        } else {
            String::new()
        }),
    );
    set("note.velocity", Value::Num((i % 127) as f64 / 127.0));
    set("note.selected", Value::Bool(i.is_multiple_of(23)));
    set("strip.fader", Value::Num(0.7));
    set("meter.l", Value::Num(0.5));
    set("meter.r", Value::Num(0.4));
    v
}

/// What one measured thing cost.
struct Cost {
    /// Best wall time of the runs, µs.
    micros: f64,
    /// Allocations in one run.
    allocs: u64,
    /// Bytes asked for in one run.
    bytes: u64,
}

/// `work` run `runs` times: its best time, and what one run allocates.
fn measure(runs: usize, mut work: impl FnMut()) -> Cost {
    // Once unmeasured: layouts are built on first use.
    work();
    let (a0, b0) = (
        ALLOCS.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
    );
    work();
    let allocs = ALLOCS.load(Ordering::Relaxed) - a0;
    let bytes = BYTES.load(Ordering::Relaxed) - b0;
    let mut best = f64::MAX;
    for _ in 0..runs {
        let t = Instant::now();
        work();
        best = best.min(t.elapsed().as_secs_f64() * 1e6);
    }
    Cost {
        micros: best,
        allocs,
        bytes,
    }
}

/// `work` run once, cold.
fn once(work: impl FnOnce()) -> Cost {
    let (a0, b0) = (
        ALLOCS.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
    );
    let t = Instant::now();
    work();
    Cost {
        micros: t.elapsed().as_secs_f64() * 1e6,
        allocs: ALLOCS.load(Ordering::Relaxed) - a0,
        bytes: BYTES.load(Ordering::Relaxed) - b0,
    }
}

struct Row {
    what: String,
    count: usize,
    cost: Cost,
}

fn row(rows: &mut Vec<Row>, what: &str, count: usize, cost: Cost) {
    rows.push(Row {
        what: what.to_owned(),
        count,
        cost,
    });
}

/// The whole scene a host shows: which page, at what size, where.
struct View {
    role: &'static str,
    size: (f64, f64),
    at: Affine,
    values: Vec<Value>,
}

fn arrangement() -> Vec<View> {
    let mut views = Vec::new();
    for t in 0..TRACKS {
        let y = t as f64 * 70.0;
        views.push(View {
            role: "tcp.row",
            size: (343.0, 70.0),
            at: Affine::translate((0.0, y)),
            values: values(t),
        });
        views.push(View {
            role: "arr.lane",
            size: (6400.0, 70.0),
            at: Affine::translate((343.0, y)),
            values: values(t),
        });
        for i in 0..ITEMS_PER_TRACK {
            // Four widths, as items snapped to a grid have.
            let w = 60.0 + (i % 4) as f64 * 20.0;
            views.push(View {
                role: "arr.item",
                size: (w, 68.0),
                at: Affine::translate((343.0 + i as f64 * 128.0, y + 1.0)),
                values: values(t * ITEMS_PER_TRACK + i),
            });
        }
    }
    views
}

fn mixer() -> Vec<View> {
    (0..STRIPS)
        .map(|i| View {
            role: "mcp.strip",
            size: (86.0, 400.0),
            at: Affine::translate((i as f64 * 87.0, 0.0)),
            values: values(i),
        })
        .collect()
}

fn editor() -> Vec<View> {
    let keys = (0..KEYS).map(|i| View {
        role: "midi.key",
        size: (64.0, 12.0),
        at: Affine::translate((0.0, i as f64 * 12.0)),
        values: values(i),
    });
    let notes = (0..NOTES).map(|i| View {
        role: "midi.note",
        size: (20.0 + (i % 6) as f64 * 10.0, 12.0),
        at: Affine::translate((64.0 + i as f64 * 9.0, (i % KEYS) as f64 * 12.0)),
        values: values(i),
    });
    keys.chain(notes).collect()
}

/// A chord band: each chip's values, unsized (the host measures them).
fn chips() -> Vec<Vec<Value>> {
    (0..CHIPS)
        .map(|i| {
            let mut v = vec![Value::Missing; STATIC.len() + LIVE.len()];
            v[slot("mark.text")] = Value::text(CHORDS[i % CHORDS.len()]);
            v[slot("mark.selected")] = Value::Bool(i % 50 == 0);
            v
        })
        .collect()
}

fn record(theme: &Theme, views: &[View], rec: &mut Recording) {
    rec.clear();
    for v in views {
        theme.record(v.role, v.size, &v.values, rec, v.at);
    }
}

fn live(theme: &Theme, views: &[View], rec: &mut Recording) {
    rec.clear();
    for v in views {
        theme.live(v.role, v.size, &v.values, rec, v.at);
    }
}

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    let mut rows = Vec::new();

    // ── load ──
    let mut theme = None;
    let cold = once(|| {
        theme = Some(Theme::from_sources(SOURCES, schema(), None).expect("the pack compiles"));
    });
    row(
        &mut rows,
        "parse and compile the pack (8 files), cold",
        1,
        cold,
    );
    let theme = theme.expect("compiled");
    row(
        &mut rows,
        "parse and compile the pack again (a reload's compile)",
        1,
        measure(10, || {
            let _ = Theme::from_sources(SOURCES, schema(), None).expect("compiles");
        }),
    );
    row(
        &mut rows,
        "compile for the other mode (`with_mode(\"light\")`)",
        1,
        measure(10, || {
            let _ = theme.with_mode("light").expect("compiles");
        }),
    );

    let arrangement = arrangement();
    let mixer = mixer();
    let editor = editor();
    let rows_only: Vec<&View> = arrangement.iter().filter(|v| v.role == "tcp.row").collect();
    let items = arrangement.iter().filter(|v| v.role == "arr.item").count();
    let mut rec = Recording::new();

    // ── layout ──
    row(
        &mut rows,
        "lay out `tcp.row` at one new size",
        1,
        once(|| theme.prepare("tcp.row", (343.0, 70.0), &arrangement[0].values)),
    );
    // A row dragged from 20 to 200 px tall: a layout per pixel.
    let fresh = Theme::from_sources(SOURCES, schema(), None).expect("compiles");
    row(
        &mut rows,
        "lay out `tcp.row` at 180 heights (a row dragged 20 → 200 px)",
        180,
        once(|| {
            for h in 20..200 {
                fresh.prepare("tcp.row", (343.0, f64::from(h)), &arrangement[0].values);
            }
        }),
    );

    // ── record ──
    row(
        &mut rows,
        "record one `tcp.row` (what one changed field costs today)",
        1,
        measure(200, || {
            rec.clear();
            let v = rows_only[1];
            theme.record(v.role, v.size, &v.values, &mut rec, v.at);
        }),
    );
    row(
        &mut rows,
        "record one `arr.item` (what one changed field costs today)",
        1,
        measure(200, || {
            rec.clear();
            let v = &arrangement[3];
            theme.record(v.role, v.size, &v.values, &mut rec, v.at);
        }),
    );
    row(
        &mut rows,
        "record the arrangement: 100 rows, 100 lanes, 5,000 items",
        arrangement.len(),
        measure(10, || record(&theme, &arrangement, &mut rec)),
    );
    let arrangement_cmds = rec.len();
    // The same arrangement with eight take names among its items, where
    // every item above has its own: what unrepeated text costs.
    let few_theme = Theme::from_sources(SOURCES, schema(), None).expect("compiles");
    let mut few_names = self::arrangement();
    for (i, v) in few_names.iter_mut().enumerate() {
        v.values[slot("item.name")] = Value::text(&format!("Take {}", i % 8));
    }
    row(
        &mut rows,
        "the same, with 8 item names in place of 5,000",
        few_names.len(),
        measure(10, || record(&few_theme, &few_names, &mut rec)),
    );
    theme.keep_pictures(false);
    row(
        &mut rows,
        "the same, pictures not kept (`keep_pictures(false)`)",
        arrangement.len(),
        measure(10, || record(&theme, &arrangement, &mut rec)),
    );
    theme.keep_pictures(true);
    row(
        &mut rows,
        "record the mixer: 64 strips",
        STRIPS,
        measure(30, || record(&theme, &mixer, &mut rec)),
    );
    row(
        &mut rows,
        "live pass, the mixer: 64 strips (every frame at 60 Hz)",
        STRIPS,
        measure(100, || live(&theme, &mixer, &mut rec)),
    );
    row(
        &mut rows,
        "record the MIDI editor: 128 keys, 10,000 notes",
        editor.len(),
        measure(10, || record(&theme, &editor, &mut rec)),
    );

    // ── a batch: the notes as instances the theme keeps ──
    let notes: Vec<&View> = editor.iter().filter(|v| v.role == "midi.note").collect();
    let mut batch = theme.batch("midi.note").expect("a role");
    for v in &notes {
        batch.push(v.size, v.at, v.values.clone());
    }
    // A view of the editor: 1,600 px of time, every key.
    let viewport = kurbo::Rect::new(0.0, 0.0, 1600.0, KEYS as f64 * 12.0);
    let mut tally = frame::render::canvas::Tally::default();
    let mut shown = 0;
    row(
        &mut rows,
        "batch of 10,000 notes: first paint of the ~180 in view",
        1,
        once(|| shown = batch.paint(&theme, &mut tally, viewport)),
    );
    row(
        &mut rows,
        "batch of 10,000 notes: a steady frame (nothing changed)",
        shown,
        measure(30, || {
            batch.paint(&theme, &mut tally, viewport);
        }),
    );
    let selected = slot("note.selected") as u32;
    let mut on = false;
    row(
        &mut rows,
        "batch of 10,000 notes: one note selected, the frame after",
        shown,
        measure(30, || {
            on = !on;
            batch.set(3, selected, Value::Bool(on));
            batch.paint(&theme, &mut tally, viewport);
        }),
    );

    // ── a list of 100,000 rows, a section header every 50 ──
    const LIST: usize = 100_000;
    let list_rows: Vec<Vec<Value>> = (0..LIST).map(|i| values(i)[..6].to_vec()).collect();
    let mut layout = frame::theme::runtime::ListLayout::new(
        (0..LIST).map(|i| if i.is_multiple_of(50) { 26.0 } else { 22.0 }),
    );
    layout.set_headers((0..LIST).step_by(50).collect());
    let view = kurbo::Rect::new(0.0, 0.0, 280.0, 900.0);
    let mut list = frame::theme::runtime::List::new();
    let row_of = |i: usize| frame::theme::runtime::Row {
        key: i as u64,
        role: if i.is_multiple_of(50) {
            "list.header"
        } else {
            "list.row"
        },
        values: &list_rows[i],
    };
    let mut scroll = 1_000_000.0;
    row(
        &mut rows,
        "list of 100,000 rows: first paint of a 900 px view",
        1,
        once(|| {
            list.paint(&theme, &mut tally, &layout, scroll, view, row_of);
        }),
    );
    row(
        &mut rows,
        "list of 100,000 rows: a steady frame",
        1,
        measure(30, || {
            list.paint(&theme, &mut tally, &layout, scroll, view, row_of);
        }),
    );
    row(
        &mut rows,
        "list of 100,000 rows: scrolled one row (22 px) a frame",
        1,
        measure(30, || {
            scroll += 22.0;
            list.paint(&theme, &mut tally, &layout, scroll, view, row_of);
        }),
    );

    // ── hit testing ──
    row(
        &mut rows,
        "hit-test one point in each of 5,000 items",
        items,
        measure(10, || {
            for v in arrangement.iter().filter(|v| v.role == "arr.item") {
                let _ = theme.hit(v.role, v.size, &v.values, Point::new(30.0, 30.0));
            }
        }),
    );
    row(
        &mut rows,
        "hit-test one point in each of 100 rows",
        TRACKS,
        measure(30, || {
            for v in &rows_only {
                let _ = theme.hit(v.role, v.size, &v.values, Point::new(305.0, 20.0));
            }
        }),
    );

    // ── a band of chips sized to their names ──
    let band = chips();
    row(
        &mut rows,
        "measure 1,000 chord chips, each to its name",
        CHIPS,
        measure(10, || {
            for v in &band {
                let _ = theme.measure("band.chord", v);
            }
        }),
    );
    let sized: Vec<(f64, f64)> = band
        .iter()
        .map(|v| theme.measure("band.chord", v).expect("a role"))
        .collect();
    row(
        &mut rows,
        "record 1,000 chord chips at their measured widths",
        CHIPS,
        measure(10, || {
            rec.clear();
            let mut x = 0.0;
            for (v, size) in band.iter().zip(&sized) {
                theme.record(
                    "band.chord",
                    *size,
                    v,
                    &mut rec,
                    Affine::translate((x, 0.0)),
                );
                x += size.0 + 2.0;
            }
        }),
    );

    // ── reload and switch: compile, then everything is drawn again ──
    row(
        &mut rows,
        "reload one edited file: compile, lay out, record the arrangement",
        arrangement.len(),
        measure(5, || {
            let reloaded = Theme::from_sources(SOURCES, schema(), None).expect("compiles");
            record(&reloaded, &arrangement, &mut rec);
        }),
    );
    row(
        &mut rows,
        "switch mode: compile `light`, lay out, record the arrangement",
        arrangement.len(),
        measure(5, || {
            let light = theme.with_mode("light").expect("compiles");
            record(&light, &arrangement, &mut rec);
        }),
    );

    println!("| What | Time | Per instance | Allocations | Per instance | Bytes asked for |");
    println!("|---|---:|---:|---:|---:|---:|");
    for r in &rows {
        let n = r.count as f64;
        let time = if r.cost.micros >= 1000.0 {
            format!("{:.2} ms", r.cost.micros / 1000.0)
        } else {
            format!("{:.1} µs", r.cost.micros)
        };
        let per = |v: f64, unit: &str| {
            if r.count > 1 {
                format!("{v:.2}{unit}")
            } else {
                String::new()
            }
        };
        println!(
            "| {} | {} | {} | {} | {} | {:.1} KiB |",
            r.what,
            time,
            per(r.cost.micros / n, " µs"),
            r.cost.allocs,
            per(r.cost.allocs as f64 / n, ""),
            r.cost.bytes as f64 / 1024.0,
        );
    }
    println!();
    println!(
        "The arrangement's recording is {arrangement_cmds} commands; the host keeps {} values per instance.",
        STATIC.len() + LIVE.len()
    );

    if check {
        // Exact, so they hold on a busy machine: a change that makes a
        // steady frame allocate more fails here. Lower them as the runtime
        // improves (docs/perf/baseline.md).
        let bound = |what: &str, most: f64| {
            let r = rows
                .iter()
                .find(|r| r.what.starts_with(what))
                .expect("a measured row");
            let per = r.cost.allocs as f64 / r.count as f64;
            assert!(
                per <= most,
                "{}: {per:.1} allocations per instance, the bound is {most}",
                r.what
            );
        };
        bound("live pass, the mixer", LIVE_ALLOCS_PER_STRIP);
        bound("record the arrangement", RECORD_ALLOCS_PER_INSTANCE);
        bound("batch of 10,000 notes: a steady frame", 0.0);
        bound("list of 100,000 rows: a steady frame", 0.0);
        println!("bounds hold");
    }
}

/// The most a strip's live pass may allocate (the baseline, rounded up).
const LIVE_ALLOCS_PER_STRIP: f64 = 11.0;
/// The most an arrangement instance's record may allocate.
const RECORD_ALLOCS_PER_INSTANCE: f64 = 199.0;
