# frame markup: authoring reference

frame markup is a JSX-like text form of a frame design. Each element is one node, and child elements are nested in paint order: the first child is painted first, so it sits at the back. Write the whole tree in one go.

## Syntax

```
<Tag attr=value attr=value>children</Tag>      <Tag attr=value />
```

- **Values** come in four forms:
  - `"string"` uses JSON string escapes (`\"`, `\\`, `\n`).
  - Bare numbers: `12`, `-4.5`, `1e3`.
  - `true` / `false`.
  - `{json}`: any JSON value in braces, e.g. `fill={["#ff0000"]}`.
- A bare attribute name means `true`, so `clip` is the same as `clip=true`.
- Comments are written `<!-- … -->`.
- Only `<Text>` may contain text. Write `&lt;`, `&amp;` and `&lbrace;` for `<`, `&` and `{`.
  - If the body is on one line, it is kept verbatim.
  - If the body spans several lines, each line is trimmed and the lines are joined with single spaces (JSX rules).
  - For real line breaks, use `text="line 1\nline 2"`.
- **Colors** are `"#rrggbb"`, `"#rrggbbaa"`, `"#rgb"` or `"#rgba"` (straight alpha).
- **Units** are px. Angles are in degrees.
- **Coordinates:** `x`/`y` are relative to the parent's top-left, and y points down.

A document has exactly one root, `<Document>`, whose children are `<Page>`s. A fragment is one or more elements without `<Document>`/`<Page>`, and is what you send to insert into an existing page or frame.

## Elements

| Element | Use |
|---|---|
| `Document` | Root. Children are pages. |
| `Page` | A canvas. Children are top-level frames. |
| `Frame` | Container: background, clipping, auto layout. The main building block. |
| `Group` | Plain grouping, no own paint. |
| `Rectangle`, `Ellipse`, `Line`, `Polygon`, `Star` | Shapes sized by `w`/`h`. A `Line` is drawn by its stroke along its width. |
| `Vector` | Arbitrary outline given by `geometry` (SVG path data). |
| `BooleanOperation` | Combines its children's shapes. `op="union\|subtract\|intersect\|exclude"`. |
| `Text` | Text. The content goes in the body. |
| `Component`, `ComponentSet` | Reusable main component, or a set of variants. |
| `Instance` | A use of a component. `component="<component id>"`. |
| `Utility` | Non-rendering helper (slice, widget). |
| `Other` | Unknown imported type. `tag="…"` is required. |

## Attributes (all elements)

Every attribute is optional; if you leave one out, it takes the default shown.

| Attribute | Value | Default |
|---|---|---|
| `name` | string | the element name (`"Frame"`, `"Text"`, …) |
| `id` | UUID string. Leave it out on new elements; one is generated. Keep existing ids when editing. | new |
| `visible`, `locked` | bool | `true`, `false` |
| `x`, `y` | position in the parent | `0` |
| `rotation` | degrees, clockwise, about the node's top-left | `0` |
| `transform` | `{{"a":…,"b":…,"c":…,"d":…,"tx":…,"ty":…}}`: full 2×3 matrix, `x' = a·x + b·y + tx`, `y' = c·x + d·y + ty`. Missing keys come from the identity. Use it instead of `rotation`, not together with it. `x`/`y` override `tx`/`ty`. | identity |
| `w`, `h` | size | `0` |
| `opacity` | 0–1 | `1` |
| `blend` | `normal pass-through multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity linear-burn linear-dodge` | `normal` |
| `radius` | `8`, or `"tl tr br bl"` | `0` |
| `clip` | bool: clip children to the bounds | `false` |
| `mask` | `alpha`, `vector` or `luminance`: this node masks the siblings painted after it | none |
| `fill` | a color, or `{[paint, …]}` (see Paints). `"none"` means no fill. | no fill |
| `stroke` | same forms as `fill` | no stroke |
| `stroke-weight` | number | `1` |
| `stroke-align` | `inside`, `center` or `outside` | `center` |
| `stroke-cap` | `none round square line-arrow triangle-arrow diamond-filled circle-filled triangle-filled` | `none` |
| `stroke-join` | `miter`, `bevel` or `round` | `miter` |
| `stroke-miter` | number | `4` |
| `stroke-dash` | `"dash gap …"` | solid |
| `stroke-dash-offset` | number | `0` |
| `effects` | `{[effect, …]}` (see Effects) | none |
| `geometry` | SVG path data in node-local px: `"M0 0 L10 0 Z"`, or `{["…","…"]}` for several. Drawn exactly as written (it may reach outside `w`×`h`). A `stroke` strokes it; open subpaths (no `Z`) are stroked as lines and never filled. Shadows and glows follow the outline. | none |
| `stroke-geometry` | same, for pre-outlined strokes (filled with the stroke paint instead of stroking `geometry`) | none |
| `svg-snapshot` | asset id of a pre-rendered SVG | none |
| `source` | `"tool/TYPE/id"` (import provenance). Don't invent it. | none |

### Auto layout (containers)

With `layout` set, a container places its children like CSS flexbox and ignores their `x`/`y`. The other attributes in this group only work together with `layout`.

| Attribute | Value | Default |
|---|---|---|
| `layout` | `row` or `column` | none (children use `x`/`y`) |
| `gap` | space between children | `0` |
| `padding` | `12`, `"v h"`, `"t h b"` or `"t r b l"` | `0` |
| `wrap` | bool | `false` |
| `justify` | main axis: `start`, `center`, `end` or `space-between` | unset (start) |
| `align` | cross axis: `start`, `center`, `end` or `baseline` | unset (start) |
| `hug` | size from the children: `hug` (both axes), `hug="main"` or `hug="cross"`. A theme's page whose root hugs is as big as its content for each instance's data (`Theme::measure`). | off |

### Inside an auto-layout parent

| Attribute | Value | Default |
|---|---|---|
| `grow` | share of the free main-axis space (`1` fills it) | unset |
| `align-self` | `start`, `center`, `end` or `stretch` | unset |
| `absolute` | bool: out of flow, placed at its own `x`/`y` | `false` |
| `min-w`, `min-h`, `max-w`, `max-h` | size limits | unset |

## Text attributes (`<Text>` only)

| Attribute | Value | Default |
|---|---|---|
| body, or `text` | the characters | `""` |
| `font` | family, e.g. `"Oswald"` (see [Fonts](#fonts)) | `"Inter"` |
| `size` | font size | `14` |
| `weight` | 100–900 (400 regular, 700 bold) | regular |
| `style` | `"italic"`, or a style name such as `"Bold Italic"` or `"Condensed"` | upright |
| `stretch` | width in percent: `75` condensed, `125` extended | `100` |
| `line-height` | px | natural |
| `letter-spacing` | px | `0` |
| `case` | `original upper lower title small-caps small-caps-forced` | `original` |
| `text-align` | `left`, `center`, `right` or `justified` | `left` |
| `hug` | bool: as wide as its characters on one line (in a theme, for each instance's text); an auto-layout row around it that hugs grows and shrinks with it | `false` |
| `truncate` | `end`, `middle` or `start`: text wider than its box is cut there, `…` in its place (one plain line; `middle` keeps both ends, for file names) | none: it runs past the box |
| `runs` | `{[{"text":"Bold","font_weight":700,"fills":["#ff0000"]}, …]}`: styled spans in order. Their `text` values concatenate to the characters. Span keys: `text`, `fills`, `font_family`, `font_size`, `font_weight`, `font_style`, `font_width`, `letter_spacing`. A span inherits the keys it leaves out. | none |

The text color is `fill`.

### Fonts

Every renderer bundles these families. Write `font`, `weight`, `style` and `stretch` rather than faking weight with overlapping copies or outlines:

| Family | What it is — use it for | Weights | Italic / width |
|---|---|---|---|
| `Inter` | UI sans (the default): labels, values, legends | 100–900 | italic |
| `Oswald` | condensed display sans: model names, big legends, amp badges | 200–700 | slanted |
| `Saira` | technical sans with a width axis: condensed to extended rack lettering | 100–900 | `stretch` 50–125 |
| `Michroma` | wide engraved/geometric caps: brushed-metal panels, hi-fi faceplates | 400 | slanted |
| `Orbitron` | geometric tech caps: synth and modern-metal logos | 400–900 | slanted |
| `Dancing Script` | flowing script: signature logos, boutique and vintage badges | 400–700 | — |
| `Pacifico` | fat retro brush script: surf, funk and 50s logos | 400 | — |
| `Caveat Brush` | marker handwriting: scribbled labels, tape strips | 400 | — |
| `Knewave` | heavy brush marker: punk, funk and graffiti logos | 400 | — |
| `Playfair Display` | high-contrast serif: boutique, hi-fi, valve-era plates | 400–900 | slanted |
| `DSEG7 Classic` | 7-segment LCD/LED digits: tuners, BPM, time (digits and a few letters) | 300, 400, 700 | italic |
| `DSEG14 Classic` | 14-segment alphanumeric LCD: preset and patch names | 400, 700 | italic |
| `Doto` | dot matrix: VFD and LED-matrix displays | 100–900 | — |
| `VT323` | pixel terminal: CRT readouts, retro digital units | 400 | — |
| `JetBrains Mono` | monospace: readouts that must not jitter, tables | 100–800 | slanted |
| `UnifrakturCook` | blackletter: metal and gothic logos | 700 | — |
| `Pirata One` | condensed gothic display: metal logos | 400 | — |

Generic names work too: `sans-serif`/`system-ui` (Inter), `serif` (Playfair Display), `monospace` (JetBrains Mono), `cursive` (Dancing Script), `fantasy` (Pirata One), and `DSEG7`, `DSEG14`, `lcd`, `dot-matrix`, `marker`, `blackletter`. Names ignore case, spaces and hyphens (`jetbrains-mono`). An unknown family, or a character a family lacks (DSEG has no accents), falls back to Inter. Weights a static family doesn't have are emboldened, and italics it doesn't have are slanted. A document can bring its own fonts as `font/ttf` or `font/otf` assets: their families can then be named like the bundled ones.

```jsx
<Text name="Logo" w=300 h=60 size=44 font="Pirata One" fill="#e8e2d0">Blackout</Text>
<Text name="Model" w=200 h=30 size=22 font="Oswald" weight=600 case="upper" letter-spacing=2 fill="#f2f2f0">Mk II</Text>
<Text name="Badge" w=200 h=40 size=30 font="Dancing Script" weight=700 fill="#ffd27a">Funk Works</Text>
<Text name="Rack" w=200 h=20 size=14 font="Saira" weight=700 stretch=62.5 fill="#c7c7cc">STEREO DELAY</Text>
<Text name="Tuner" w=120 h=40 size=32 font="DSEG7 Classic" style="italic" fill="#ff3b30">440.0</Text>
```

## Paints (`fill={[…]}` / `stroke={[…]}`)

The list is painted bottom to top. Each entry is one of the following:

- `"#rrggbb"`: a plain solid color.
- `{"kind":{"Solid":{"color":"#ff000080"}}, "opacity":0.5}`
- `{"kind":{"LinearGradient":{"stops":[{"position":0,"color":"#ffffff"},{"position":1,"color":"#000000"}]}}}`. `RadialGradient` and `AngularGradient` take the same form. An optional `"transform":{…}` (a 2×3 matrix in unit space) re-orients the gradient; leave it out for the default orientation.
- `{"kind":{"Image":{"asset":"<asset id>","scale_mode":"Fit"}}}`. `scale_mode` is `Fill`, `Fit`, `Crop`, `Tile` or `Stretch`. Markup names assets by id only; a `.frame` file's image and font bytes live next to it in `<file>.frame.assets/` (`<asset id>.<ext>` plus `manifest.json`), so keep an id you copy and don't invent one.

Optional paint keys:
- `"opacity"`: 0–1, default `1`.
- `"blend"`: PascalCase (for example `"Multiply"`), default `"Normal"`.
- `"visible"`: default `true`.

## Effects (`effects={[…]}`)

```
{"kind":"DropShadow","color":"#00000040","offset_x":0,"offset_y":2,"radius":4,"spread":0,"visible":true}
```

- `kind` is `DropShadow`, `InnerShadow`, `LayerBlur` or `BackgroundBlur`.
- `kind`, `color` and `radius` are required. `offset_x`, `offset_y` and `spread` default to `0`, and `visible` defaults to `true`.

## Named values (themes)

`<Let name="band_h" value="h >= 58 ? 24 : min(24, max(h - 2, 1))" />` inside a `Page`, `Frame`, `Group` or `Component` names an expression for that element's subtree: bindings and arguments below read it by bare name (`bind:y="band_y + (band_h - btn_h) / 2"`), as if it were written out there. Lets of an element apply in order, each reading the ones before it and its ancestors'. A let may read tokens, the box (`w`, `h`), host fields and, in a component, `arg.*`; not `pw`/`ph` (they are the bound node's parent's). Its name cannot be a host field's or a built-in's. It draws nothing.

## Components and instances (themes)

A `<Component>` is a control drawn once; an `<Instance of="name">` places
it. Arguments are `arg:<name>="<expr>"` — the defaults on the component,
the values on an instance — and the component's bindings read them as
`arg.<name>`:

```
<Component name="button" w=21 h=20 arg:on="false" arg:control="\"\"">
  <Rectangle w=21 h=20 bind:fill="arg.on ? $mute : (ui.hover == arg.control ? $hover : $off)" />
</Component>

<Instance name="@mute" of="button" x=30 y=60 arg:on="track.mute" arg:control="\"mute\"" />
```

`of` names the component, not its id, so a theme can swap what an
instance draws. The theme runtime replaces each instance by a copy of its
component when the theme compiles: the copy keeps the instance's name
(`@mute` stays a hit target), position, size and own `bind:*`. A page of
components alone draws nothing itself. Instances may sit inside
components; an argument's value is read where its instance is.

## Errors

Parse errors look like `line:col: message`, e.g. `3:16: unknown attribute `colour` on <Rectangle> — did you mean `fill`?`. Fix the named spot and send the markup again.

## Examples

### 1. A card (auto layout)

```jsx
<Frame name="Card" w=240 h=120 fill="#ffffff" radius=12 stroke="#e0e0e0" layout="column" gap=4 padding=16 effects={[{"kind":"DropShadow","color":"#0000001f","offset_y":2,"radius":8}]}>
  <Text name="Title" size=16 weight=600 fill="#111111">Master Bus</Text>
  <Text name="Subtitle" size=12 fill="#777777">-3.2 dB · stereo</Text>
</Frame>
```

### 2. An audio control panel (knobs, faders, labels)

Each knob is a fixed-size frame with the pointer placed by `x`/`y` and `rotation`. Each fader is a track plus a thumb positioned inside a column cell. Labels are centred text.

```jsx
<Document>
  <Page name="Surface">
    <Frame name="Channel Strip" w=360 h=260 fill="#1c1c1e" radius=10 layout="row" gap=24 padding=20 align="start">
      <Frame name="Gain" w=64 h=90 layout="column" gap=8 align="center">
        <Frame name="Knob" w=64 h=64>
          <Ellipse name="Body" w=64 h=64 fill={[{"kind":{"RadialGradient":{"stops":[{"position":0,"color":"#4a4a4e"},{"position":1,"color":"#2a2a2d"}]}}}]} stroke="#000000" stroke-weight=2 />
          <Rectangle name="Pointer" x=30 y=6 w=4 h=22 radius=2 fill="#ff5a36" />
        </Frame>
        <Text name="Label" w=64 h=16 size=11 text-align="center" fill="#c7c7cc">GAIN</Text>
      </Frame>
      <Frame name="Pan" w=64 h=90 layout="column" gap=8 align="center">
        <Frame name="Knob" w=64 h=64>
          <Ellipse name="Body" w=64 h=64 fill="#2a2a2d" stroke="#000000" stroke-weight=2 />
          <Rectangle name="Pointer" x=48.97 y=12.2 w=4 h=22 radius=2 fill="#ffffff" rotation=45 />
        </Frame>
        <Text name="Label" w=64 h=16 size=11 text-align="center" fill="#c7c7cc">PAN</Text>
      </Frame>
      <Frame name="Volume" w=40 h=220 layout="column" gap=8 align="center">
        <Frame name="Fader" w=40 h=196>
          <Rectangle name="Track" x=17 y=0 w=6 h=196 radius=3 fill="#0e0e10" />
          <Rectangle name="Thumb" x=0 y=120 w=40 h=18 radius=3 fill="#d1d1d6" stroke="#8e8e93" stroke-align="inside" />
        </Frame>
        <Text name="Label" w=40 h=16 size=11 text-align="center" fill="#c7c7cc">VOL</Text>
      </Frame>
    </Frame>
  </Page>
</Document>
```

### 3. A fragment to insert: meter with a gradient and a mixed-style label

A gradient without a `transform` runs left to right across the node, so this meter is horizontal.

```jsx
<Frame name="Meter" w=160 h=16 fill="#0e0e10" radius=2 clip>
  <Rectangle name="Level" w=112 h=16 fill={[{"kind":{"LinearGradient":{"stops":[{"position":0,"color":"#34c759"},{"position":0.7,"color":"#ffcc00"},{"position":1,"color":"#ff3b30"}]}}}]} />
</Frame>
<Text name="Readout" w=80 h=16 size=12 fill="#ffffff" runs={[{"text":"-6.0"},{"text":" dB","fills":["#8e8e93"]}]}>-6.0 dB</Text>
```

## Light and shader effects (optional)

- `emission={{"color":"#ff5a2a","intensity":1.4,"radius":12}}` — the node gives
  off light (VU lamps, jewels, lit buttons, LEDs). GPU renderers bloom it onto
  what's around it; others draw a soft glow. It scales with the node's opacity,
  so a control's `Led` slot dimming a lamp dims its light.
- `shader={{"shader":"glass","params":{"strength":0.6}}}` — a post-effect on the
  node's subtree. Built-ins: `glass`, `crt`, `lighting`, `flicker`;
  `"asset:<id>"` runs custom WGSL from the document's assets (the contract:
  `features/render/render/src/fx/CONTRACT.md`). Optional: a surface must read
  correctly without it (non-GPU renderers skip shaders).


## Controls and interactions

`control={{…}}` makes a node do something: its `kind`, its `binding` to an
engine's catalog, the `slots` it drives, and rules on top. Everything below is
optional; a control without it behaves as it always has. Times are
milliseconds, `easing` is one of `linear`, `ease_in`, `ease_out`, `ease_in_out`,
`cosine`, `step`, ids are node uuids, and `{n}` in an address is the item's
index inside a `Repeat` (and in a popover or menu with a `context`).

### Popovers over time (`presence`)

```jsx
<Frame name="Band panel" w=200 h=60 control={{"kind":{"Popover":{"anchor":"…","placement":"DockBottom","gap":0,"show":"Active","context":"…"}},"slots":[],"presence":{"hold_ms":1500,"ease_ms":200,"fade_in_ms":120,"leave_delay_ms":300,"fade_out_ms":200}}}>…</Frame>
```

- `hold_ms`: while one of its own controls is dragged, and this long after one
  was last touched, the popover stays where it is (docked: its x), then eases
  to its anchor over `ease_ms`. Going to another item it moves at once.
- `enter_delay_ms`, `fade_in_ms`: how it comes.
- `leave_delay_ms`, `fade_out_ms`: how it goes. Until it is gone the pointer
  can go onto it and bring it back, for the item it showed.

- `placement`: `DockBottom` and `DockTop` keep to an edge of the anchor's area,
  under its handles; `DockBottomOver` is over them, and they are out of reach
  where it covers them.

### Filling between two curves (`between`)

A `Curve`'s `Area` slots fill down to its baseline; with `between` they fill
up to another curve over the same axes. `between` may name a `provider`,
`inputs` and a `series`; what it leaves out is the control's own.

```jsx
<Frame name="Dynamic reach" w=800 h=300 control={{"kind":{"Curve":{"provider":"eq.response","inputs":[{"name":"b1_freq","source":{"Param":{"addr":"eq/b1_freq"}}},{"name":"b1_gain","source":{"Param":{"addr":"eq/b1_gain"}}},{"name":"b1_dyn_range","source":{"Param":{"addr":"eq/b1_dyn_range"}}}],"series":"b1","style":"Line","x":{"Log":{"f_min":20,"f_max":20000}},"y":{"min":-12,"max":12,"curve":"Linear"}}},"slots":[{"role":"Area","node":"…"}],"between":{"series":"b1_dyn"}}}>…</Frame>
```

`eq.response` draws where a band's gain is now, too: feed it
`b{n}_live_gain` (a stream: the dB the band's gain is moved by) and read the
series `b{n}_live` (that band) or `live` (the sum).

### A range that eases and grows (`zoom`)

`zoom` spans a control's vertical axis ± the span its choice param picks.
`ease_ms` (with `easing`) moves it from one span to the next. `grow` widens it
while a handle is dragged past the top or bottom: the param goes to the next
wider span and the handle stays under the pointer. Give every control of the
plot (handles, curves, canvas) the same zoom.

```jsx
"zoom":{"param":"eq/range","spans":[3,6,12,30],"ease_ms":250,"easing":"cosine","grow":{"margin":0.05}}
```

- `top`, `bottom`: where the edges are when they aren't the plot's own, as
  fractions of its height (it goes on under a bar).
- `margin`: how far past the edge the pointer goes first, as a fraction of the
  height; each further step takes as much again.

With `across` a curve's horizontal axis spans the same: a compressor's transfer
curve, level against level. A gauge with a zoom keeps its end nearest 0 dB and
reaches as far as the span the other way: a meter's 30, 60 or 90 dB.

### Drawing on a canvas (`draw`)

A `Canvas` with a `draw` rule takes a freehand path. While `when` holds (a
"draw" toggle) a press anywhere on it starts one; so does a press on its empty
space with `chord`. Its `Trace` slots show the path as it is drawn; Escape
drops it. Let go, the path leaves as one edit, in the canvas's axis units.

```jsx
"slots":[{"role":"Trace","node":"…"}],
"draw":{"when":{"addr":"eq/drawing","at_least":0.5},"mode":"Function","action":"eq/draw","dim":[{"node":"…","opacity":0.2}],"fade_ms":150,"then":[{"Set":{"addr":"eq/drawing","value":0}}]}
```

- `mode`: `Function` (one height per x; drawing back takes back what is past
  the pointer) or `Free`.
- `action`: the engine action the path goes to (`SurfaceEngine::draw`).
- `fit`: turns the path into items of a `Repeat` instead (or as well):
  `{"provider":"eq.bands","repeat":"…","max":8,"replace":true,"fields":[{"name":"freq","addr":"eq/b{n}_freq"},…],"set":[…]}`.
  Fitters: `eq.bands` (fields `freq`, `gain`, `q`, `shape`, `slope_index`;
  input `tolerance`, dB) and `points` (`x`, `y`). An engine may register more.
- `dim`: nodes that fade to a share of their opacity while a path is drawn
  (`dim_armed`: as long as `when` holds). `then`: commands run after.
- `max_points` (1024): a longer path is thinned.

### Grabbing a spectrum's peaks (`peaks`)

On a `Canvas` with an `add` rule: while the pointer rests on its empty space,
the peaks of a spectrum feed get markers. Each `PeakMarker` slot (a node drawn
on the canvas) takes one; the `PeakLabel` text of the same order says where it
is. Dragging a marker adds an item at the peak and drags it.

```jsx
"slots":[{"role":"PeakMarker","node":"…"},{"role":"PeakLabel","node":"…"}],
"peaks":{"feed":"eq/spectrum","min":-90,"max":0,"delay_ms":600,"fade_ms":200,"y":0,"dim":[{"node":"…","opacity":0.4}],"others":0.5}
```

- `min`, `max`: the feed's dB at the bottom and top (as its plot has them).
- `floor` (-90 dB), `prominence` (6 dB), `spacing` (0.03 of the width): what
  counts as a peak. As many are shown as there are markers, the tallest first.
- `y`: the new item's value (left out: the marker's height); `set`: more
  params set on it. `reach_px` (12): how near the pointer takes one.
- `others`: the other markers' share of their opacity while one is pointed at.

### Curves that read whole feeds

A curve input's source is `{"Param":{"addr":"…"}}`, `{"Stream":{"id":"…","channel":null}}`
(one reading), `{"Const":{"value":1}}`, or `{"Feed":{"id":"…"}}`: a feed's
whole latest frame. `spectrum.collision` shades where two spectra fight:

```jsx
<Frame name="Collision" w=800 h=300 control={{"kind":{"Curve":{"provider":"spectrum.collision","inputs":[{"name":"a","source":{"Feed":{"id":"eq/spectrum"}}},{"name":"b","source":{"Feed":{"id":"eq/sidechain"}}},{"name":"margin","source":{"Const":{"value":9}}}],"series":"overlap","style":"Line","x":{"Log":{"f_min":20,"f_max":20000}},"y":{"min":-90,"max":0,"curve":"Linear"}}},"slots":[{"role":"Area","node":"…"}]}}>…</Frame>
```

Its series: `overlap` (the quieter spectrum, only where both reach `threshold`
and are within `margin` dB), `upper` (the louder one there), `amount` (0–1).

`spectrum.decay` shows a spectrum's tail dying away, each frequency at its own
rate (a reverb's decay over its spectrum). Draw one `Curve` per line, all with
the same inputs and each with its own `series`, stroke and opacity, under the
live `Plot`:

```jsx
<Frame name="Tail 1" w=800 h=300 control={{"kind":{"Curve":{"provider":"spectrum.decay","inputs":[{"name":"spectrum","source":{"Feed":{"id":"verb/spectrum"}}},{"name":"decay","source":{"Feed":{"id":"verb/decay"}}},{"name":"lines","source":{"Const":{"value":4}}},{"name":"every","source":{"Const":{"value":0.25}}},{"name":"floor","source":{"Const":{"value":-90}}}],"series":"tail1","style":"Line","x":{"Log":{"f_min":20,"f_max":20000}},"y":{"min":-90,"max":0,"curve":"Linear"}}},"slots":[{"role":"Trace","node":"…"}]}}>…</Frame>
```

- `decay`: seconds to fall 60 dB, as a feed declared like a spectrum (log-spaced
  bins, seconds for values), or one number (a param or a constant; 1 without it).
- `d{n}_freq`, `d{n}_time`: the same as points from params, `d1_…` up, joined
  over log frequency (a reverb's low and high decay).
- Series: `held` (the highest the tail still is; the live level while it
  sounds) and `tail1`…`tail{lines}` (where it will be `every`, 2 × `every`, …
  seconds later). When the sound stops they fall together, keeping their
  distance, down to `floor` (−120 without it; at or under the plot's bottom).
- A tail that still falls keeps the surface drawing (`Runtime::transitioning`);
  at rest its curves are not evaluated again. An engine's own provider gets the falling levels
  too when registered with `CurveRegistry::register_ringing`.

### One part going into another's place (`Transition`)

A wrapper whose subtree moves and scales into the box of `into` while `when`
holds, and back when it does not, with other nodes fading on their own times:

```jsx
<Frame name="card" x={20} y={20} w={400} h={240} control={{"kind":{"Transition":{"when":{"addr":"ui/mini","at_least":0.5},"into":"…chip…","ms":180,"easing":"ease_out","fade":[{"node":"…chip…","from":0,"to":1,"delay_ms":120,"ms":80},{"node":"…card…","delay_ms":120,"ms":80}]}}}}>
```

- `delay_ms`, `ms`, `easing`: the move. `stretch`: fill the other's box
  (otherwise it keeps its proportions, centred in it).
- `fade`: `from` (1) → `to` (0) of a node's opacity, `ms` long after
  `delay_ms`. At 0 the node is neither drawn nor pressed. Without `into`, only
  the fades run: a cross-fade.
- Turned half-way it goes back from where it is. Away from home the moving
  part can't be pressed; what stands in its place can. Place the wrapper
  absolutely, not by an auto layout.

### Keys, menus and the feel of a drag (`interact`)

```jsx
"interact":{"selectable":true,
  "keys":[{"key":"b","commands":[{"Set":{"addr":"eq/b{n}_listen","value":1}}],"release":[{"Set":{"addr":"eq/b{n}_listen","value":0}}]}],
  "fine":{"chord":{"command":true},"scale":0.25},
  "sweep":{"slow_px":2000,"fast_px":200},
  "opens":"…menu…"}
```

- `keys[].release`: run when the key comes up again: something heard, shown or
  switched only while a key is held. Space and Enter hold a momentary button
  or a footswitch the same way. Both need a host that sends key-ups
  (`Runtime::set_key_ups(true)`, then `key_up`); on any other they do nothing,
  so nothing is ever left on.
- `fine`: the keys of a fine drag, wheel or arrow key and the share of the
  travel that counts, instead of Shift and a tenth.
- `sweep` (knobs): px for a full turn when dragged slowly (`slow_px`, up to
  `slow` px/ms, 0.05) and quickly (`fast_px`, from `fast` px/ms, 1).
- `opens`: the `Menu` a press opens under the control. Click it and pick a
  row, or press, drag onto a row and let go; Space or Enter opens it too. The
  popover it is on stays up meanwhile.
- `slop`: px a press moves before it drags; less is a click and changes
  nothing.
- `group`: how the rest of a selection goes along. `"Travel"` (without it): by
  the same distance. `"Scale"`: sideways the same, their height by proportion,
  so two gains keep their ratio; one at 0 stays, and one grabbed at 0 moves all
  by the same distance.
- `links`: `[{"target":"comp/drive","by":-1,"chord":{"option":true},"when":{…}}]`,
  params that go along while the control is dragged, or turned by the wheel or
  a key: from where they stood, `by` times as far as its own value moved (in
  its units; -1: the opposite way). A handle leads by its height. Selected
  handles dragged along bring their own links. A reset leaves them alone.
- `add` (a canvas): `[{"chord":{"option":true},"set":[{"addr":"eq/b{n}_dyn_range","value":-6}]}]`,
  what else a double-click with those keys held sets on the item it adds.
- A menu row's `each: true`: opened on an item that is selected, it runs for
  every selected one. A toggle or a choice puts them all where it puts the one
  it was opened on; `Remove` takes all of them away.
- A menu row's `enabled` (a condition): dimmed and not to be picked while it
  does not hold.

### A part of a frequency axis (`window`)

An axis that zooms and pans: from the value of `low` to that of `high`, two
params in the axis's units. Give it to every control over the axis: the canvas,
its curves, plots and handles.

```jsx
"window":{"low":"eq/view_low","high":"eq/view_high","least":0.05,"wheel":{},"pan":{"shift":true},"drag":{"option":true}}
```

- `wheel`, `pan`, `drag` (canvases): the keys (`{}`: none) with which the wheel
  zooms about the pointer, the wheel moves along, and a drag does both: what was
  pressed stays under the pointer, up is closer. A double-click with the keys of
  `drag` shows all of it. A strip under the plot with `"drag":{}` is a ruler.
- `least`: the narrowest, as a share of the axis (of its octaves).
- Curves are worked out over the part shown; lines are cut at its edges. A
  handle outside it is not there; one in the hand stops at the edge.
- The lines of a grid that go along: a `Handle` with no bindings, its
  frequency as `x_map.shift` and the same `window`. It takes no presses.

### Items that are there by their values (`uses`)

A `Repeat` whose items have no switch of their own: an item is there while any
of `when` holds.

```jsx
"kind":{"Repeat":{"first":1,"count":8,"used":null}},
"uses":{"when":[{"addr":"eq/b{n}_gain","any_of":[0],"not":true}],"make":[{"addr":"eq/b{n}_gain","value":3}],"clear":[{"addr":"eq/b{n}_gain","value":0}]}
```

- `"none":true`: the other way round, there while none of them holds: what
  stands in until one does.
- `make`: set when an item is added (a double-click on a canvas, a peak, a
  fitted drawing), before the place and values the add itself gives it.
- `clear`: set when one is removed. Lint warns where that leaves it there.
- With a `used` as well, either will do; adding and removing switch it too.

`{"addr":"comp/shown","place":true}` holds for the item at the param's value,
the first at 0: one shows at a time, the one a choice picks (a tab's page).

### Dragging one control onto another (`carries`, `takes`)

A source pulled onto a knob connects the two: the next free item of a `Repeat`
of connections gets the source's number and the knob's.

```jsx
"interact":{"carries":{"kind":"source","value":"{n}"}}
"interact":{"takes":[{"kind":"source","repeat":"…slots…","set":[{"addr":"mod/s{item}_source"},{"addr":"mod/s{item}_target","value":4}],"then":[{"addr":"mod/s{item}_depth","value":0.5}]}]}
```

- `carries.value`: a number, or `{n}` for the item's own. Pressed and let go
  without a drag, the control does what it always does.
- `takes[].set`: the values that make the connection, `value` left out for the
  one carried. A connection that is there already is not made twice. `then`:
  what a new one starts with. In addresses `{item}` is the item taken,
  `{carried}` the value carried. Without `repeat` the values are just set.
- `when` (a condition): takes it only while that holds.
- Slots: `Takes` (shown on every control that would take what is in the hand),
  `TakesOver` (on the one under the pointer) and, on the source, `CarryLine` (a
  stroked vector that becomes the line to the pointer; draw it above the rest).
- Escape, or letting go elsewhere, drops it.

### A mark behind a value (`After`)

The node in slot `After` stands where the text in the control's `Value` slot
ends, as far behind it as it is drawn from that text's left edge: the little
triangle of a button that opens a menu, whatever its value is called. A
format's `minus` prints `−` before a negative number instead of a hyphen; its
`short` prints two figures (`9.0`, `13`) where no `decimals` are given.

### A value and its unit apart (`Unit`)

The text in slot `Unit` becomes the unit the value is printed with, and the
`Value` text is then only the number: `850` over `Hz`, `3.90` over `kHz`.

### A value that is moved by itself (`moved`)

Beside what a control is set to, where something else takes its value: an EQ
band's gain that follows the music, a cutoff under an LFO.

```jsx
"moved":{"by":"eq/b1_dyn_range","now":"eq/b1_gain_now"}
```

- `by`: the param that says how far it may go from the value. The `ModArc`
  slots are the arc between the two.
- `now`: the feed that says where it is. The `ModNeedle` slots turn there.

### Something of the active item only (`while_active`)

`"while_active":"…repeat…"` on a control in an item of a `Repeat`: it is drawn
only while the item with the same number of that repeat is the active one,
picked or under the pointer. The curves of an EQ's bands are under its handles,
in a repeat of their own; the picked band's is brighter.

### A popover that points at its anchor (`Pointer`, `Link`)

A popover near the edge of its area stands beside what it is for. A `Pointer`
slot's gradients (fills and stroke) are moved along the popover until their
middle, where they are drawn, stands at the anchor: light on the panel's edge
under the band it belongs to. A `Link` slot is a line from that edge to the
anchor, as wide as it is drawn; its first end (a gradient's) is the anchor's.

### A bar that is uncovered (`Uncovered`)

Slot `Uncovered` grows with the value as `Fill` does, but its gradients stay as
they are drawn at its full length, so a colour stands for a level.

### A reading that is held (`hold`)

A meter, a gauge, a readout or a plot on a feed that shows the furthest reading
there has been: in its `Value` text and at its `PeakHold` slot. Its bar or
needle goes on as it is.

```jsx
"binding":{…stream…},"hold":{"hold_ms":2000,"fall":12,"lowest":false}
```

- `hold_ms`: how long it stays; `fall`: how much it then falls in a second, in
  the feed's units, down to what is read. `fall` 0: it stays until let go.
- `lowest`: the lowest reading (a gain reduction below 0).
- `{"Restart":{"node":"…"}}`, a command, lets go of what that control holds: put
  it in the `press` of the readout itself to clear it with a click.

### Small things controls take

- A `Handle` axis's `scale`: `[{"when":{"addr":"eq/b{n}_shape","any_of":[1,2]},"by":0.5}]`,
  the share of its value it stands at (a shelf's dot at half its gain). Its
  drag, and an item added under the pointer, follow.
- A `Curve`'s `samples`: how many points it is drawn with (256). With it every
  `…freq` input is one of them, so a narrow band is drawn to its tip.
- A `Plot`'s `to_edges`: a spectrum goes on at its first and last level to the
  edges of a wider axis.
- `tint_shades: true` beside a `tint`: its `Tint` slots' gradients take the
  colour too, every stop as bright next to the brightest as it was, with its
  alpha. Without it only solid paints are tinted.
- `arc_from`: where a `ValueArc` starts, in the param's units.
- `arc_sweeps: true`: an `AngularGradient` in a `ValueArc` runs along the arc
  that is shown (its first stop where the arc starts, its last at the value),
  not round the circle.
- The ends of a `ValueArc` or `ModArc`: the node's corner radius rounds them,
  its stroke's `dash_offset` takes them that many px further along. Rings on
  top of each other, each further out and past the ends, are a blurred arc.
- `peaks.range`: `{"param":"eq/analyser_range","spans":[[-60,0],[-90,0]]}`, the
  canvas's dB by a choice param, instead of `min` and `max`.
- `{"CycleBack":{"addr":"…"}}`: a choice's previous option.
- `"SelectNext"`, `"SelectBefore"`: the item after (before) this one is
  selected instead, round and round: a selected band's panel steps through the
  bands.
- `{n}` works in the motions of a `Repeat`'s nodes.
- A press finds a control where it is drawn: on a panel that a motion moves,
  turns or scales, on a handle, and a handle in a popover. One that is dragged
  stays where it was pressed, whatever it moves.
- What is out of sight costs next to nothing: put rarely seen parts in a
  `Repeat` with `used`, a popover, or under a `show_if`. An item is made when it
  is first shown.

## Motion (animation)

`motion={[…]}` (or one `motion={{…}}`) animates a node. Each motion writes
one **target** from an **input** expression through **dynamics**, output
0..1 mapped onto `from`..`to`:

```jsx
<Frame name="Reel" w=60 h=60 motion={{"target":"rotate","input":"0.3 + 1.2*norm(tape/speed)","dynamics":"spin","to":360}} />
<Rectangle name="Needle" w=2 h=40 motion={{"target":"rotate","input":"norm(wah/position)","dynamics":{"spring":{"stiffness":260,"damping":14}},"from":-20,"to":20,"pivot":{"x":0.5,"y":1}}} />
<Ellipse name="Lamp" w=12 h=12 motion={{"target":"opacity","dynamics":{"lfo":{"rate":"param(chorus/rate)"}},"from":0.2}} />
<Frame name="Coil" w=400 h=60 motion={[{"name":"ring","target":"none","dynamics":{"oscillator":{"freq":5,"decay":"param(spring/decay)","excite":"level(spring/in)"}}},{"target":"y","input":"motion(ring)","to":8}]} />
```

- **target**: `none` (a named signal for `motion(name)`), `x`, `y` (px),
  `rotate` (°), `scale`, `stretch_x`, `stretch_y`, `skew_x`, `skew_y`,
  `opacity`, `emission`, `dash_offset`, `{"fill":{"colors":["#…","#…"]}}`,
  `{"stroke":{"colors":[…]}}`, `{"morph":{"shapes":["M…","M…"]}}`,
  `{"shape":{"provider":"coil|reverb.room|wave","part":"…","inputs":{…}}}`.
  Rotate/scale/stretch/skew turn about `pivot` (fractions of the node's box,
  default centre). Rotating containers must be `Frame`s.
- **input**: `norm(addr)`, `param(addr)`, `level(feed[,ch])`, `gr(feed)`,
  `scalar(feed)`, `band(feed,lo,hi)`, `feed(feed,i)`, `motion(name)`, `time`,
  `hover`, `press`, numbers, `+ - * / ( )`, `clamp min max abs lerp smoothstep
  step pow sqrt sin cos floor fract sign curve or`. A feed with no data is
  missing and makes the sum missing — wrap optional ones: `or(level(x/out), 0)`.
- **dynamics**: `"follow"` (default), `{"spring":{stiffness,damping,mass}}`,
  `{"oscillator":{freq,decay|damping,excite,gain}}` (rings when `excite`
  rises), `{"lfo":{rate,shape,phase}}`, `{"noise":{rate,amount}}`,
  `{"ballistic":{attack,release}}`, `{"keyframes":{times,values,easing,loop}}`,
  `"spin"` (input in turns/s). Any number may be an expression.
- `lag: true` adds only the dynamics' overshoot to what a control already
  shows (a spring on a needle). `name` lets others read it with `motion(name)`.

The `animate` tool edits motions; `lint` checks their sources.
