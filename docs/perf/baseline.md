# The theme runtime, measured

What `frame::theme::runtime` costs on the job a DAW host gives it, and what
to fix first. The plan it feeds is FastTrackStudios/frame#42.

## How it is measured

`just bench` (`cargo run --release --example theme_bench`) compiles the
bench pack (`crates/frame/benches/pack`: a track panel row, an item and a
lane, a mixer strip, a MIDI key and note, with shared controls and tokens in
two modes) and draws it the way a host does: one `Theme`, one schema of 28
fields, `Theme::record` and `Theme::live` per instance into a `Recording`
(the command list a host's scene holds). Times are the best of several runs;
allocation counts are exact, from a counting allocator.

The pack is written for this repository. It is shaped like Studio's FTS pack
(a row whose controls are placed by one band expression written out at each
use, components placed by `<Instance>`, `%slots`, `@targets`) but is not a
copy of it: Studio's packs carry their own licence.

Not covered yet: a plug-in face (faces are surfaces, drawn by `live` and
`embed`, measured by `examples/face_bench.rs` on a GPU); rasterising (the
figures stop at the command list); a real host's schema width (Studio's is
about 290 fields, filled per draw on the host's side); memory held per
instance (Frame holds none today: the host keeps its values and its scene).

## Baseline

`main` at `5989775`, rustc 1.99.1, release profile, THEBATTLESHIP (Ryzen 9
9950X3D) on 2026-12-01 **while other builds ran (load average 23 on 32
threads)**: read the times as within a few tens of percent, the allocation
counts as exact.

| What | Time | Per instance | Allocations | Per instance | Bytes asked for |
|---|---:|---:|---:|---:|---:|
| parse and compile the pack (6 files), cold | 1.60 ms |  | 10103 |  | 3158.7 KiB |
| parse and compile the pack again (a reload's compile) | 850.8 µs |  | 9946 |  | 3009.5 KiB |
| compile for the other mode (`with_mode("light")`) | 409.3 µs |  | 6225 |  | 1235.5 KiB |
| lay out `tcp.row` at one new size | 297.7 µs |  | 474 |  | 316.4 KiB |
| lay out `tcp.row` at 180 heights (a row dragged 20 → 200 px) | 24.85 ms | 138.06 µs | 92831 | 515.73 | 57177.0 KiB |
| record one `tcp.row` (what one changed field costs today) | 56.1 µs |  | 1042 |  | 234.3 KiB |
| record one `arr.item` (what one changed field costs today) | 17.2 µs |  | 262 |  | 92.9 KiB |
| record the arrangement: 100 rows, 100 lanes, 5,000 items | 121.76 ms | 23.42 µs | 1366226 | 262.74 | 635549.5 KiB |
| record the mixer: 64 strips | 2.16 ms | 33.70 µs | 40551 | 633.61 | 9871.6 KiB |
| live pass, the mixer: 64 strips (every frame at 60 Hz) | 146.8 µs | 2.29 µs | 1472 | 23.00 | 514.5 KiB |
| record the MIDI editor: 128 keys, 10,000 notes | 10.31 ms | 1.02 µs | 96413 | 9.52 | 29964.2 KiB |
| hit-test one point in each of 5,000 items | 1.09 ms | 0.22 µs | 5000 | 1.00 | 19.5 KiB |
| hit-test one point in each of 100 rows | 19.4 µs | 0.19 µs | 100 | 1.00 | 0.4 KiB |
| reload one edited file: compile, lay out, record the arrangement | 123.70 ms | 23.79 µs | 1377618 | 264.93 | 639539.4 KiB |
| switch mode: compile `light`, lay out, record the arrangement | 122.85 ms | 23.62 µs | 1373888 | 264.21 | 637556.9 KiB |

The arrangement's recording is 102,005 commands.

## What the figures say

1. **Recording an instance is the cost.** 23 µs and 263 allocations (122 KiB
   asked for) per instance; the arrangement of 5,200 instances takes 122 ms,
   seven frames at 60 Hz. One item is 17 µs and 262 allocations for a body,
   a title, a name and two fades. Nothing is kept between two records of the
   same instance, so one changed field costs the whole instance again
   (56 µs for a row), and a host must re-record everything it shows whenever
   it cannot tell what changed.
2. **A reload or a mode switch is that same record, not the compile.** The
   compile is under a millisecond (0.85 ms for the pack, 0.41 ms for another
   mode); the 123 ms is drawing every instance again. Hot reload "within a
   frame or two" needs record to be an order of magnitude cheaper, or
   unchanged pages left alone.
3. **A layout per exact size is expensive and never dropped.** 138 µs and
   516 allocations per new size of `tcp.row`; a row dragged through 180
   heights builds 180 layouts (25 ms, 57 MiB asked for) and keeps them all.
4. **The live pass is affordable, and allocates.** 64 strips cost 0.15 ms a
   frame (under 1% of a 60 Hz frame) with 23 allocations a strip. Fine
   today; it should allocate nothing.
5. **Not problems:** compiling (under 1 ms), hit testing (0.2 µs a point;
   one allocation, the name's `String`), a page with few bindings (a MIDI
   note records in 1 µs).

So the expectation that instancing matters most is confirmed; that the
expression language's evaluation or the compile is a bottleneck is not
shown by these figures (the repeated band expression is an authoring
problem first). What inside a record costs the 23 µs (cloning a unit's
primitives, parsing path data, shaping text, building commands) is the next
thing to measure, before the fix.

## Ranked

| # | Fix | Figure to move | Issue |
|---|---|---|---|
| 1 | Record without cloning and re-deriving: keep each unit's commands, patch only what a binding changed | record per instance: 23 µs, 263 allocations | #49 |
| 2 | Per-instance state: a changed field re-evaluates and re-records only the units that read it | one changed field: 56 µs (row), 17 µs (item) | #49, #47 |
| 3 | A reload or switch re-records only pages that changed; modes without a recompile | reload and switch: 123 ms | #50 |
| 4 | Layouts keyed by what the size changes, with a bounded cache | 138 µs per new size; 180 layouts kept | #48 |
| 5 | No allocation in the live pass | 23 allocations per strip per frame | #49 |
| 6 | The host's side: sparse fields per page, retained fragments, one paint node per view | not measured here | #46, #51 |

Authoring (named values, repetition, hug and measured text, declared slots
and regions, checks with file and line) is ranked by what the first host
asked for, not by these figures: see the report on #42.

## After fix 1: a record unit's picture kept by its values

`Theme::record` keeps what each record unit painted, by the values its
bindings came to, and replays it for the next instance (or the next record
of the same one) whose bindings come to the same values. A unit that fills
its 1,024 pictures with more misses than hits sits out the next 8,192
paints and is painted directly, as before. `Theme::keep_pictures(false)`
turns it off. The live pass is untouched. Same machine, same load, same
day; `tests/theme_pictures.rs` holds the kept picture to the fresh one,
command for command.

| What | Before | After | |
|---|---:|---:|---:|
| Record one `tcp.row` again (one changed field) | 56 µs, 1,042 allocations | 7.0 µs, 66 | 8× |
| Record one `arr.item` again | 17 µs, 262 | 4.5 µs, 71 | 3.8× |
| Record the mixer: 64 strips | 2.16 ms, 634 a strip | 0.28 ms, 33 | 7.7× |
| Record the MIDI editor: 128 keys, 10,000 notes | 10.3 ms, 9.5 each | 5.3 ms, 3.0 | 2× |
| Record the arrangement, 8 item names among 5,000 items | 122 ms, 263 each | 39 ms, 58 | 3.1× |
| Record the arrangement, every item its own name | 122 ms, 263 each | 100 ms, 212 | 1.2× |
| Reload or mode switch (new theme, nothing kept yet) | 123 ms | 126 ms | none |

What is left, in order:

1. **Text that does not repeat.** The two arrangement rows differ only in
   the items' names: a name drawn once costs about 12 µs and 150
   allocations (shaping, and the outlines built as the fallback for a
   canvas that does not draw text, whether or not the canvas does). 5,000
   names are 60 of the 100 ms.
2. **A new theme starts with nothing kept**, so a reload or a mode switch
   still pays the full record: fix 3 in the table above.
3. A hit still replays every command into the host's canvas (a `Recording`
   clones each path): 58 allocations an instance. A host that could take a
   shared fragment under a transform would pay none (#51).

The record bound in `just bench --check` is now 212 allocations an
instance.

## After rectangles as rectangles, and a page's clip opened once

`Canvas` has `fill_rounded`, `stroke_rounded` and `push_clip_rounded`
(each the path by default, so a canvas written before them draws what it
drew), a `Recording` keeps a rectangle as one (no path allocated for it),
and a record pass leaves a clip open when it is closed and at once opened
again the same. Asked for by the first host, whose canvas writes SVG: an
item page went out with seven identical clips and every rounded rectangle
as four cubic segments.

| What | Before | After |
|---|---:|---:|
| The arrangement's recording | 102,005 commands | 35,735 |
| Record the arrangement, 8 item names | 39 ms, 58 allocations each | 29 ms, 48 |
| Record the arrangement, every item its own name | 100 ms, 212 | 98 ms, 198 |
| Record the mixer: 64 strips | 0.28 ms, 33 a strip | 0.28 ms, 23 |
| Live pass, the mixer: 64 strips | 0.15 ms, 23 a strip | 0.07 ms, 11 |
| Record the MIDI editor: 128 keys, 10,000 notes | 5.3 ms, 3.0 each | 4.5 ms, 2.0 |

The bounds are now 11 allocations a strip's live pass and 199 an
arrangement instance's record.

## Bounds

`just bench --check` fails when a strip's live pass allocates more than 11
times (23 at the baseline) or an arrangement instance's record more than 199
times (263 at the baseline): exact
counts, so they hold on a busy machine. Lower them in the change that earns
it. It is not in CI yet (a release build of the example on the hosted
runner): say so in a PR that claims a figure, with the table before and
after.

## Sizing a page to its text

`<Text hug>` and `hug` frames are laid out for each instance's text, and
`Theme::measure` gives the host the size: a chip is as wide as its name
(Studio estimated 6 px a character). Measured on a band of 1,000 chord
chips (`benches/pack/band.frame`, 24 names repeating), same machine and
load as above, best of 10:

| What | Before the width cache | After |
|---|---:|---:|
| Measure a chip for its name | 3.9 µs, 89 allocations | 0.23 µs, 6 |
| Record a chip at its measured width | 5.7 µs, 89 | 0.78 µs, 6 |

`Font` keeps each width it measures (by spec, size, spacing and text; up
to 8,192, then it starts again). The other rows are unchanged. A page's
layouts are now forgotten all at once past 4,096 sizes a role, where they
grew without bound: a hugging chip makes one per distinct name.

## One page over a host's rows: `Batch`

`Theme::batch(role)` keeps a role's instances for the host: per instance
its values, size, transform and last recording; `set` marks one instance
only when the page reads the field in its record pass and the value
changed; `paint` culls to a viewport, records what is marked and replays
the rest. The MIDI editor's 10,000 notes as a batch, a 1,600 px view of
about 170 of them, into a `Tally` (which now counts rounded rectangles
without building their paths):

| What | Time | Allocations |
|---|---:|---:|
| `Theme::record` of every note (the host's way until now) | 4.2 ms | 2.0 a note |
| Batch, first paint of the ~170 in view | 0.16 ms | 513 |
| Batch, a steady frame | 10.6 µs | **0** |
| Batch, one note selected, the frame after | 11.5 µs | 2 |

`just bench --check` bounds the steady frame at 0 allocations.

## A virtualised list (#63)

`ListLayout` (row heights in a prefix-sum index, sticky headers),
`Selection` (click and keys) and `List` (the rows in view painted, each
row's commands kept by its key and values). 100,000 rows, a section header
every 50, a 900 px view, into a `Tally`:

| What | Time | Allocations |
|---|---:|---:|
| First paint (about 40 rows recorded) | 1.3 ms | 11,333 |
| A steady frame | 2.2 µs | **0** |
| Scrolled one row a frame (one row recorded each) | 24 µs | 259 |

`just bench --check` bounds the steady frame at 0 allocations.
