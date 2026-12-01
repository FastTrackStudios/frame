# The bench pack

Frame documents shaped like the job a DAW host gives the theme runtime,
written for this repository (no pack is copied here: Studio's packs carry
their own licence). `examples/theme_bench.rs` measures them; the figures are
in `docs/perf/baseline.md`.

| File | Pages | Shaped like |
|---|---|---|
| `tokens.frame` | (tokens, modes `dark` and `light`) | a pack's tokens |
| `controls.frame` | components `button`, `knob`, `chip` | a pack's shared controls |
| `tcp.frame` | `tcp.row` | a track panel row: controls placed by one band expression written out at each use, hit areas, slots |
| `arrange.frame` | `arr.item`, `arr.lane` | an item (body, name, fades, a waveform slot) and a lane's ground |
| `strip.frame` | `mcp.strip` | a mixer strip: buttons, a fader and two meters that move every frame |
| `editor.frame` | `midi.key`, `midi.note` | a MIDI editor's key and one note |
