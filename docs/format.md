# The motion file format

What a Kition Motion project file holds. The sections outside the generated part are written by
hand; see kition-base's `docs/platform/kit-format-page.md` for what each holds, and
`docs/platform/data-architecture.md` for the layers they build on.

## The file and its entries

Kition Motion edits one kind of file:

- **`.kmotion`**, Kition's own motion graphics project, media type
  `application/vnd.kition.motion+zip`, the only format in `kit.json` and what a new project is made
  as (`Untitled motion.kmotion`, 1920 × 1080). It is the Kition document file of `KitModel` M25 to
  M27, read and written by kition-base's `kition-container` (`crates/kdm/kdm-model/src/container.rs`
  holds this format's parameters). A ZIP whose entries are, in this order:

  | Entry | Compression | Content |
  | --- | --- | --- |
  | `mimetype` | stored, first, no extra field | `application/vnd.kition.motion+zip` |
  | `meta.json` | DEFLATE | `format` (`kition.motion`), `formatVersion` (1), `kit` (`kit.motion`), `kdm` (1), `schemaVersion` (the document's minimum schema version), `docId` |
  | `content.json` | DEFLATE, level 6 | the project's content in the KDM content encoding: the objects below, their state and nothing else |

  Every entry carries the ZIP's fixed date, so the same content is the same bytes, and an
  unchanged project saves the bytes it was opened from. The file holds no history, no person's
  view (open compositions, current times, selections, zoom) and no media bytes: a footage file
  (a movie, a still, a sound, a 3D model, a data file), each frame of an image sequence, a
  proxy's file and a file of the workspace an effect's file parameter names are files of the
  workspace, named by `media` links (`kdm.Link`, `KitLinks` LR-S1) with their path relative to
  the project; these are the links the project reports to its host (`linksOf`, `KitLinks` LK1).
  The copies of files the project keeps (an effect's file parameter chosen in Effect Controls or
  given as text: a LUT, an OCIO config or file transform, shape data; a data footage item's
  text) are asset references (`kdm.AssetRef`, `KitModel` M30) whose bytes the host keeps; a
  package of the project carries them as `assets/<sha256>` entries. What a render left on a
  Render Queue job (its status, start time, duration, last output) and the Render Queue
  preferences stay on the machine. Any other entry with a safe name is kept byte for byte and
  written back after these; the kit adds none.

  A reader refuses a file, opening nothing, with one of three codes: `not-a-motion` (no stored
  `mimetype` first entry naming the motion media type, or a `meta.json` that names another
  format), `newer-version` (a newer `formatVersion`, or a minimum schema version newer than the
  kit's) and `damaged` (a missing entry, an unsafe or repeated entry name, encryption, ZIP64, a
  size or count over the limits, a `meta.json` whose `docId` is not the content's, content that
  does not read as a project, and a project in the earlier JSON layout, which is not read).

The project is the root `Project` object: its items (folders, compositions, footage, solids) are
`Item` objects; a composition's settings are a `Comp` object with its layers, markers, guides and
controls as lists of objects; a layer's property tree is `Node` objects
(groups and properties) with each property's keys as `Key` objects; the Render Queue is
`RenderItem` objects; comment threads are kition-base's `CommentThread` and `Comment`.

## The kit's own value types

The values that are not shared types, with an example of each; the "Definitions" below give
every member. Every member is lower camel case and every word value lower camel case (`KitModel`
M28); a member that is not set is left out. Engine ids (an item's or a layer's `id`, a property's
`uid`) are whole numbers the objects keep as their own data; a value that names an item, a layer
or a property inside a `json` or `map` value names it by that number.

A **property** is a `Node` of `node` `prop`: what it is in `meta`, its value in `value` when it
has no keys, its expression in `expr` and its keys in `keys`. A group is a `Node` of `node`
`group`, its kind in `meta.groupKind` and its members in `children`. Opacity, not animated:

```json
{ "$type": "Node", "uid": 21, "node": "prop",
  "meta": { "match": "opacity", "name": "Opacity",
            "ui": { "kind": "slider", "min": 0, "max": 100, "sliderMin": 0, "sliderMax": 100, "decimals": 0 },
            "spatial": false, "holdOnly": false, "threeDOnly": false, "twoDOnly": false, "shownDims": 0, "staticOnly": false },
  "value": { "kind": "scalar", "value": 100 } }
```

A property's **value** names its shape by `kind`: `scalar`, `vec2`, `vec3`, `color` (a `kdm.Color`), `bool`, `enum` (the chosen option's word: its label in `ui.options` in lower camelCase, so a Ramp
Shape of `Radial Ramp` is `{ "kind": "enum", "value": "radialRamp" }`), `path` (a Bezier path),
`text` (a Source Text's settings), `layer` (a layer's `id`, left out for none), `gradient` and
`string`. Source Text keeps its characters in the node's `text` field, so two people typing in one
text both keep their characters, and its character and paragraph settings in `value`.

A **key** is a `Key` object: its `time` (ticks, a JSON integer), its `value`, and the rest in
`data`; a key with a colour label holds it as the label's word (`"label": "blue"`):

```json
{ "$type": "Key", "time": "254016000000", "value": { "kind": "scalar", "value": 50 },
  "data": { "inInterp": "bezier", "outInterp": "bezier",
            "inEase": [{ "speed": 0, "influence": 0.5 }], "outEase": [{ "speed": 10, "influence": 0.25 }],
            "continuous": false, "autoBezier": false, "spatialIn": [0, 0, 0], "spatialOut": [0, 0, 0],
            "spatialAuto": true, "spatialContinuous": false, "roving": false } }
```

A **layer** keeps its name, times, switches, markers and references as fields of their own and
the rest in `attrs`, so two people changing different settings of one layer both keep their
change:

```json
"attrs":    { "source": { "kind": "solid", "item": 3 }, "label": "seaFoam", "comment": "", "stretch": 100,
              "blendMode": "normal", "preserveTransparency": false, "autoOrient": "off" }
"switches": { "video": true, "audio": true, "solo": false, "locked": false, "shy": false, "collapse": false,
              "quality": "best", "sampling": "bilinear", "effects": true, "frameBlend": "off",
              "motionBlur": false, "adjustment": false, "threeD": false, "guide": false }
```

A **footage item**'s `data` is its file, a `media` link, and how it is interpreted; a solid's is
its colour and size:

```json
{ "file": { "kind": "media", "target": { "path": "clips/shot.mov" } }, "kind": "video",
  "width": 320, "height": 180, "pixelAspect": 1, "frameRate": { "numerator": 24, "denominator": 1 },
  "duration": 2540160000000, "hasVideo": true, "hasAudio": true, "alphaChannel": "straight",
  "premulColor": [0, 0, 0], "loopCount": 1, "codec": "H.264", "missing": false }
{ "color": [0.2, 0.4, 0.6], "width": 640, "height": 360, "pixelAspect": 1 }
```

A **Render Queue job** (`RenderItem.item`) is what to render and how: the composition by its
item's `id`, the Render box, its render settings and its output modules; an output's `output` is
the file a render writes, a destination rather than a link.

A **comment thread**'s `anchor` is kition-base's comment anchor (`kdm.CommentAnchor`) on layers
(`ids`, their composition's `Comp` object as `page`, and a `point` relative to the first layer's
top-left corner), at a point of a composition (`page`, `point`), or on a moment of a composition
(`page` and `time` without `point`), with the kit's own `time`, the frame it is about, in ticks:

```json
{ "ids": ["<Layer object id>"], "page": "<Comp object id>", "time": 254016000000 }
```

## Units

`KitModel` M29 lets a kit whose domain needs exact frame positions state its own time unit, and
one whose domain is pixels use them. Kition Motion's are:

| Value | Unit |
| --- | --- |
| A time or a duration: a layer's `startTime`, `inPoint` and `outPoint`, a key's `time`, a marker's `time` and `duration`, a composition's `duration`, `displayStart`, `workArea` and `posterTime`, a footage item's `duration`, a render's custom `timeSpan`, a comment anchor's `time` | ticks, 254,016,000,000 per second, exact for every frame rate and sample rate: the shared `kdm.Tick`, a JSON integer within ±2^53 (about 9.85 hours) and nothing else. A project with a time beyond that is not written. Commands take and answer a time as ticks only |
| A frame rate | a fraction, `{"numerator": 30000, "denominator": 1001}` |
| A composition's, a solid's and a footage item's size, a guide's position, a mask's vertices and feather, a text's size, leading, baseline shift, indents and box, an output's crop and resize | pixels (of the composition, or of the layer for a path) |
| A pixel aspect ratio | a pixel's width over its height |
| An angle (a rotation, a composition's shutter angle and phase, the Global Light's angle and altitude) | degrees |
| Every colour: a composition's `background`, a footage item's `matteColor`, a mask's outline colour (`groupKind.color`), a solid's `color`, a text's `fill` and `stroke`, a property's colour value, a gradient's stops | the shared `kdm.Color`: `{"rgb": "#RRGGBB"}` when each channel is on the 8-bit grid, `{"rgbFloat": [r, g, b]}` otherwise (1 is nominal white; a channel may be above 1 or below 0, as a 16 or 32 bpc project keeps), with `alpha` 0 to 1 when not opaque. Expressions and scripts see `[r, g, b, a]` |
| A key's ease `influence`, a gradient stop's `position` and `opacity`, a feather point's `tension` and `t`, a render's `resolution` (its output scale) | a fraction, 1 for 100% |
| A key's ease `speed` | the property's own unit per second |
| An animatable property's value | the unit its `ui` gives, the unit commands take and reads answer: degrees for an angle, pixels for pixels and points, a fraction for a ratio (`ratio`, `ratioSlider`: opacity 0 to 1, scale 1 for 100%; expressions and scripts read and write a ratio in percent), for `ratioByUnits` what its Units drop-down chooses (a Range Selector's Start, End and Offset, a stroke Taper's lengths, 3D Glasses' offsets: a fraction with a percent unit, pixels or a unit index otherwise), a slider's own range otherwise |
| A layer's time `stretch` | a ratio, 1 for normal speed, 2 for half speed, below 0 reversed |
| A text's `hScale`, `vScale` and `tsume` | a ratio, 1 for 100% (tsume 0 to 1) |
| A text's `tracking` and a run's manual kerning `amount` | thousandths of an em |
| A tracker's `threshold` and a track point's confidence | a fraction 0 to 1 |
| An output's `quality` and a codec's `quality` | the encoder's scale, 1 to 100 |
| A bitrate (`bitrateKbps`, `opusBitrateKbps`) | kilobits per second |
| A sample rate (`audioSampleRate`) | hertz |
| A footage item's `startTimecode` | frames at the footage's frame rate |

## Kept members

Members the kit keeps as they were read and writes back unchanged, which no command changes:

| Where | What |
| --- | --- |
| `Layer.attrs.parent`, `Layer.attrs.trackMatte` | a parent or track matte that names no layer of the layer's composition (a project's oddity, which the checks report), by its `id`, so the file holds what the project held; one that does is the `parent`, `matte` and `matteLayer` fields |
| `OutputModule.includeProjectLink` | an output setting kept for the project's sake; no writer of the kit stores a link back to the project |
| `Footage.codec`, `SourceLayer.embedded` | the codec a footage file names and a smart object's embedded file id, as the file gave them |
| container entries | any entry of the ZIP other than `mimetype`, `meta.json` and `content.json`, byte for byte |

## What can be linked to

A link to a `.kmotion` (`KitLinks`) opens the project; the kit names no `view` members yet. Inside
the kit, its tools name an item and a layer by its `id` (`Item` and `Layer` tool ids) and a Render
Queue job by `render:<id>`. The project's own outgoing links are its footage files, each frame of
an image sequence and each proxy's file, as `media` links.

## Round trip

**`.kmotion`.** Everything in this page, as the content the generated part describes; a
`.kmotion` saved unchanged is the same bytes, and a byte copy is the same document (its
`docId`).

**`.ecprojx`** (File ▸ Save a Copy As XML) is the project as XML, a copy of its own: opening one
makes a new document, and a project opened from one saves as XML again.

**Exports** (MP4, WebM, GIF, PNG, JPEG, WAV, Lottie JSON and dotLottie) are written from the
project and are not read back as projects; the Lottie export reports what of a composition it
could not carry. Imported Lottie files and timeline interchange files become new items of the
project.

<!-- kition-format:begin (generated by kition-base tools/format-page.mjs from the schema; edit the schema, not this text) -->

## Object types

Generated from the kit's `model/schema.json` (`kit.motion`, schema version 1). The root type is `Project`. A field left out of an object is empty (KitModel M5); a value's kinds are KitModel's field kinds, and a described value has the shape given here (KitModel M31).

### `Project`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `attrs` | map | entries `schema`, `settings`, `renderPresets` | The project's own settings: its format version, its settings and its render presets. |
| `items` | list | `Item` |  |
| `renderQueue` | list | `RenderItem` |  |

`Project.attrs` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `schema` | `1` |  | required | The project format version. |
| `settings` | [`ProjectSettings`](#projectsettings) |  | required |  |
| `renderPresets` | [`RenderPresets`](#renderpresets) |  |  | Left out: the built-in presets. |

### `Comment`

tool id `comment:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `author` | string |  |  |
| `body` | text | plain text |  |
| `created` | string |  | optional |
| `mentions` | json | [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions) | optional, The people the comment's text mentions, each where its body says `@` and their name; left out: none. |
| `name` | string |  | optional |

### `CommentThread`

tool id `thread:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `anchor` | json | [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor); members `time` | Where the thread is: layers (`ids`, their composition as `page`, `point` relative to the first layer's top-left corner in composition pixels) or a point of a composition (`page`, `point` in composition pixels), at a `time` of the composition. |
| `comments` | list | `Comment` |  |
| `resolved` | boolean |  | optional |

`CommentThread.anchor` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `time` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  | The frame the comment is about, in composition time. |

### `Comp`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `attrs` | map | entries `width`, `height`, `pixelAspect`, `frameRate`, `duration`, `displayStart`, `background`, `workArea` and 14 more | The composition's settings; its layers, markers, guides and controls are lists of objects. |
| `controls` | list | `Control` |  |
| `guides` | list | `Guide` |  |
| `layers` | list | `Layer` |  |
| `markers` | list | `Marker` |  |

`Comp.attrs` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | integer | pixels | required |  |
| `height` | integer | pixels | required |  |
| `pixelAspect` | number |  | required | A pixel's width over its height. |
| `frameRate` | [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) |  | required |  |
| `duration` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The length. |
| `displayStart` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The time the composition's timecode starts at. |
| `background` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | The background colour, opaque. |
| `workArea` | [`kdm.TimeRange`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtimerange) |  | required | The work area: where it starts and how long it lasts. |
| `shutterAngle` | number | degrees | required | Motion blur shutter angle. |
| `shutterPhase` | number | degrees | required | Motion blur shutter phase. |
| `motionBlurSamples` | integer |  | required | Samples per frame. |
| `motionBlurAdaptiveLimit` | integer |  | required | The most samples per frame adaptive motion blur takes. |
| `renderer` | one of `classic3d`, `advanced3d` |  | required |  |
| `hideShy` | boolean |  | required |  |
| `enableMotionBlur` | boolean |  | required |  |
| `enableFrameBlending` | boolean |  | required |  |
| `draft3d` | boolean |  | required |  |
| `preserveFrameRate` | boolean |  | required | Nested: keeps its own frame rate. |
| `preserveResolution` | boolean |  | required | Nested: keeps its own resolution. |
| `posterTime` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The frame shown for the composition. |
| `globalLight` | object: `angle`, `altitude` |  | required | The Global Light every layer's layer styles can follow. |
| `graphicPreset` | object: `name` |  |  | A graphic preset definition: its name; its controls are `controls`. Left out: none. |

`Comp.attrs.globalLight` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `angle` | [`Property`](#property) |  | required | In degrees. |
| `altitude` | [`Property`](#property) |  | required | In degrees. |

`Comp.attrs.graphicPreset` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |

### `Control`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `children` | list | `Control` |  |
| `controlKind` | enum | one of `text`, `color`, `slider`, `checkbox`, `point`, `angle`, `dropdown`, `media`, `font`, `scale` | optional, The kind of control a property is shown as when it is not its own (a Source Text as `font`, a Scale as `scale`); left out: its own. |
| `id` | integer |  | read-only |
| `kind` | json | object tagged by `kind`: `property`, `mirror`, `media`, `comment`, `group` | What a control drives. |
| `name` | string |  |  |

`Control.kind` variants:

Told apart by `kind`:
- `property`: `layer`: integer (≥ 0); `prop`: integer (≥ 0); `links`: array of object: `layer`, `prop` (optional)
- `mirror`: `of`: integer (≥ 0)
- `media`: `layer`: integer (≥ 0)
- `comment`: `text`: string
- `group`: no further members

`Control.kind.links[]` members (variant `property`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `layer` | integer (≥ 0) |  | required |  |
| `prop` | integer (≥ 0) |  | required |  |

### `Guide`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `position` | number |  |  |
| `vertical` | boolean |  |  |

### `Item`

tool id `item:` + `id`; `comp:` where `kind` is `comp`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `attrs` | map | entries `label`, `comment`, `proxy` | The item's label, comment and proxy. |
| `comp` | ref | `Comp` | optional, owns |
| `data` | map | entries are the members of [`ItemData`](#itemdata) | A footage item's file and interpretation, or a solid's colour and size; empty for a folder or a composition. |
| `id` | integer |  | optional, read-only |
| `kind` | enum | one of `folder`, `comp`, `footage`, `solid` |  |
| `name` | string |  |  |
| `parent` | ref | `Item` | optional |

`Item.attrs` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `label` | [`Label`](#label) |  | required |  |
| `comment` | string |  | required | The item's comment; empty: none. |
| `proxy` | object: `footage`, `enabled` |  |  | A stand-in used instead of the item; left out: none. |

`Item.attrs.proxy` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `footage` | [`Footage`](#footage) |  | required |  |
| `enabled` | boolean |  | required | The proxy is in use. |

### `Key`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `data` | json | [`KeyData`](#keydata) |  |
| `text` | text | rich text (marks below) |  |
| `time` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |
| `value` | json | [`PropValue`](#propvalue) | The property's value at the key. |

`Key.text` marks:

| Mark | Grows | Value | Unit |
| --- | --- | --- | --- |
| `baseOffset` | none | integer (multiple of 1) |  |

### `Layer`

tool id `layer:` + `id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `attrs` | map | entries `source`, `label`, `comment`, `stretch`, `blendMode`, `preserveTransparency`, `markersLocked`, `autoOrient` and 4 more | The layer's own settings; its name, times, switches, markers and references are fields of their own. |
| `id` | integer |  | optional, read-only |
| `inPoint` | integer | `tick` | position, ≥ -9007199254740992, ≤ 9007199254740992 |
| `markers` | list | `Marker` |  |
| `matte` | json | one of `alpha`, `alphaInverted`, `luma`, `lumaInverted` | optional, How `matteLayer` mattes this layer. |
| `matteLayer` | ref | `Layer` | optional |
| `name` | string |  |  |
| `outPoint` | integer | `tick` | position, ≥ -9007199254740992, ≤ 9007199254740992 |
| `parent` | ref | `Layer` | optional |
| `props` | ref | `Node` | owns |
| `sourceItem` | ref | `Item` | optional |
| `startTime` | integer | `tick` | position, ≥ -9007199254740992, ≤ 9007199254740992 |
| `switches` | map | entries `video`, `audio`, `solo`, `locked`, `shy`, `collapse`, `quality`, `sampling` and 6 more | The layer's switches, one entry each. |

`Layer.attrs` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `source` | [`LayerSource`](#layersource) |  | required |  |
| `label` | [`Label`](#label) |  | required |  |
| `comment` | string |  | required | The layer's comment; empty: none. |
| `stretch` | number | fraction | required | Time stretch as a ratio: 1 plays at normal speed, 2 at half speed, below 0 reversed. |
| `blendMode` | one of `normal`, `dissolve`, `dancingDissolve`, `darken`, `multiply`, `colorBurn`, `classicColorBurn`, `linearBurn`, `darkerColor`, `add`, `lighten`, `screen` and 26 more |  | required |  |
| `preserveTransparency` | boolean |  | required |  |
| `markersLocked` | boolean |  |  |  |
| `autoOrient` | one of `off`, `alongPath`, `towardsCamera`, `towardsPointOfInterest` |  | required |  |
| `environment` | boolean |  |  | A 3D light used as the environment. |
| `environmentBackground` | boolean |  |  |  |
| `parent` | integer |  |  | A parent that names no layer of the composition, kept by its `id`; a parent that does is the `parent` reference. |
| `trackMatte` | [`TrackMatte`](#trackmatte) |  |  | A track matte whose layer is not in the composition, kept as it was; one whose layer is there is `matte` and `matteLayer`. |

`Layer.switches` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `video` | boolean |  | required |  |
| `audio` | boolean |  | required |  |
| `solo` | boolean |  | required |  |
| `locked` | boolean |  | required |  |
| `shy` | boolean |  | required |  |
| `collapse` | boolean |  | required | Collapse transformations, or continuously rasterize. |
| `quality` | one of `best`, `draft`, `wireframe` |  | required |  |
| `sampling` | one of `bilinear`, `bicubic` |  | required |  |
| `effects` | boolean |  | required |  |
| `frameBlending` | one of `off`, `frameMix`, `pixelMotion` |  | required |  |
| `motionBlur` | boolean |  | required |  |
| `adjustment` | boolean |  | required |  |
| `threeD` | boolean |  | required |  |
| `guide` | boolean |  | required |  |

### `Marker`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `chapter` | string |  |  |
| `comment` | text | plain text |  |
| `cuePoint` | json | members `name`, `navigation`, `params` | optional, The marker's cue point. |
| `duration` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |
| `frameTarget` | string |  | optional |
| `id` | integer |  | optional, read-only |
| `label` | enum | one of `none`, `red`, `yellow`, `aqua`, `pink`, `lavender`, `peach`, `seaFoam`, `blue`, `green`, `purple`, `orange` and 5 more |  |
| `protected` | boolean |  |  |
| `time` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |
| `url` | string |  |  |

`Marker.cuePoint` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `navigation` | boolean |  | required | A navigation cue point rather than an event. |
| `params` | array of object: `name`, `value` |  |  | The cue point's parameters; left out: none. |

`Marker.cuePoint.params[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `value` | string |  | required |  |

### `Node`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `children` | list | `Node` |  |
| `enabled` | boolean |  | optional |
| `expr` | json | [`Expression`](#expression) | optional |
| `keys` | list | `Key` |  |
| `meta` | json | object that is one of `ui`, `groupKind` | What the node is: a property's settings (it holds `ui`) or a group's (it holds `groupKind`), as `node` says. |
| `node` | enum | one of `prop`, `group` |  |
| `text` | text | rich text (marks below) |  |
| `uid` | integer |  |  |
| `value` | json | [`PropValue`](#propvalue) | optional, A property's value when it has no keys. |

`Node.meta` variants:

Told apart by the one member it holds:
- `ui`: `match`: string; `name`: string; `ui`: [`ParamUi`](#paramui); `spatial`: boolean; `holdOnly`: boolean; `threeDOnly`: boolean; `twoDOnly`: boolean; `shownDims`: integer (≥ 0, ≤ 3); `staticOnly`: boolean
- `groupKind`: `match`: string; `name`: string; `groupKind`: [`GroupKind`](#groupkind)

`Node.text` marks:

| Mark | Grows | Value | Unit |
| --- | --- | --- | --- |
| `baseOffset` | none | integer (multiple of 1) |  |

### `RenderItem`

tool id `render:` + `id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `comp` | ref | `Item` | optional |
| `id` | integer |  | optional, read-only |
| `item` | json | members `id`, `comp`, `render`, `settings`, `output`, `extraOutputs`, `postRender`, `log` | What a Render Queue job renders and how; what a render left on it (its status, times, last output) stays on the machine that rendered. |

`RenderItem.item` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer (≥ 0) |  | required | The job's id. |
| `comp` | integer (≥ 0) |  | required | The composition, by its item's `id`; also the `comp` reference. |
| `render` | boolean |  | required | Checked for rendering. |
| `settings` | [`RenderSettings`](#rendersettings) |  | required |  |
| `output` | [`OutputModule`](#outputmodule) |  | required |  |
| `extraOutputs` | array of [`OutputModule`](#outputmodule) |  |  | Further outputs of the same render; left out: none. |
| `postRender` | one of `none`, `import`, `importAndReplace`, `setProxy` |  |  | Left out: `none`. |
| `log` | one of `errorsOnly`, `plusSettings`, `plusPerFrameInfo` |  |  | Left out: `errorsOnly`. |

## Definitions

The value shapes the schema defines once and names by `type` (KitModel M31):

### `CharStyle`

The character settings of a run of text.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `fontFamily` | string |  | required | The font family. |
| `style` | string |  | required | The font style (`Bold`). |
| `fontSize` | number (≥ 0) | pixels | required | The font size. |
| `fill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `stroke` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `strokeWidth` | number (≥ 0) | pixels | required |  |
| `applyFill` | boolean |  | required |  |
| `applyStroke` | boolean |  | required |  |
| `tracking` | number |  | required | Thousandths of an em after each character. |
| `leading` | number | pixels |  | The distance from baseline to baseline; left out: automatic (120% of the size). |
| `baselineShift` | number | pixels | required | Above 0 moves the text up. |
| `horizontalScale` | number (≥ 0.01, ≤ 10) | fraction | required | Horizontal scale (1: none). |
| `verticalScale` | number (≥ 0.01, ≤ 10) | fraction | required | Vertical scale (1: none). |
| `tsume` | number (≥ 0, ≤ 1) | fraction | required | The fraction of the space around each character removed. |
| `fauxBold` | boolean |  | required |  |
| `fauxItalic` | boolean |  | required |  |
| `allCaps` | boolean |  | required |  |
| `smallCaps` | boolean |  | required |  |
| `verticalPosition` | one of `baseline`, `superscript`, `subscript` |  | required |  |
| `kerning` | [`Kerning`](#kerning) |  | required |  |
| `ligatures` | boolean |  | required |  |
| `tateChuYoko` | boolean |  | required | Horizontal characters in vertical text. |
| `verticalRomanUpright` | boolean |  | required | Upright Latin characters in vertical text. |
| `opentype` | [`OpenType`](#opentype) |  |  |  |
| `variations` | array of object: `axis`, `value` |  |  | Variable font axis values; left out: none. |

`CharStyle.variations[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `axis` | string |  | required | The four-letter axis tag (`wght`). |
| `value` | number |  | required |  |

### `Ease`

The temporal ease on one side of a key, one per dimension of the value.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `speed` | number |  | required | The speed at the key, in the property's own unit per second. |
| `influence` | number (≥ 0, ≤ 1) | fraction | required | How far the ease reaches into the neighbouring segment, a fraction of its duration. |

### `Expression`

An expression attached to a property.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `text` | string |  | required | The expression, in the expression language. |
| `enabled` | boolean |  | required | Whether the expression is on. |

### `Footage`

A footage item's file and how it is interpreted.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `file` | [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink) |  |  | The file, a `media` link by its path relative to the project; left out: no file. |
| `kind` | one of `video`, `still`, `sequence`, `audio`, `model`, `data` |  | required |  |
| `width` | integer (≥ 0) | pixels | required |  |
| `height` | integer (≥ 0) | pixels | required |  |
| `pixelAspect` | number (≥ 0) |  | required | A pixel's width over its height. |
| `frameRate` | [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) |  | required | The frame rate it is interpreted at. |
| `nativeRate` | [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) |  |  | The frame rate the file gives, when the interpretation overrides it. |
| `duration` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `hasVideo` | boolean |  | required |  |
| `hasAudio` | boolean |  | required |  |
| `alphaChannel` | one of `straight`, `premultiplied`, `ignore` |  | required | How the alpha channel is read. |
| `matteColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | The colour premultiplied alpha was matted with, opaque. |
| `loopCount` | integer (≥ 1) |  | required | How many times it plays. |
| `codec` | string |  | required | The codec the file names; empty: not known. |
| `missing` | boolean |  | required | The file was not found when the project was last read. |
| `sequence` | array of [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink) |  |  | An image sequence's frames, one `media` link per file, in play order. |
| `colorProfile` | [`kdm.ColorSpace`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolorspace) |  |  | Interpret as this colour space; left out: the file's. |
| `layer` | [`SourceLayer`](#sourcelayer) |  |  |  |
| `fields` | one of `off`, `upperFirst`, `lowerFirst` |  |  | Field order; left out: `off`. |
| `invertAlpha` | boolean |  |  |  |
| `linearLight` | boolean |  |  | Interpret as linear light. |
| `preserveRgb` | boolean |  |  |  |
| `data` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The project's copy of a data file's text (JSON, CSV or TSV), whose bytes the host keeps, so expressions read it everywhere. |
| `page` | integer (≥ 0) |  |  | A PDF page, 0 the first; left out: 0. |
| `alphabetical` | boolean |  |  | An image sequence plays its files in alphabetical order, ignoring their numbers. |
| `startTimecode` | integer |  |  | The frame (at the footage's frame rate) its timecode starts at, overriding the file's. |

### `GradientRamp`

A gradient: colour stops and opacity stops.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `colors` | array of object: `position`, `color` |  | required | The colour stops, each at a position along the gradient. |
| `opacities` | array of object: `position`, `opacity` |  | required | The opacity stops. |

`GradientRamp.colors[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `position` | number (≥ 0, ≤ 1) | fraction | required |  |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |

`GradientRamp.opacities[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `position` | number (≥ 0, ≤ 1) | fraction | required |  |
| `opacity` | number (≥ 0, ≤ 1) | fraction | required |  |

### `GroupKind`

What a group represents, with its settings.

Value: object tagged by `kind`: `plain`, `indexed`, `mask`, `effect`, `tracker`, `controls`.

Told apart by `kind`:

- `plain`: no further members
- `indexed`: no further members
- `mask`: `mode`: one of `none`, `add`, `subtract`, `intersect`, `lighten`, `darken`, `difference`; `inverted`: boolean; `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor); `locked`: boolean; `motionBlur`: one of `sameAsLayer`, `on`, `off`; `featherFalloff`: one of `smooth`, `linear`; `rotoBezier`: boolean
- `effect`: `effect`: string
- `tracker`: `settings`: [`TrackerSettings`](#trackersettings)
- `controls`: `overridden`: array of integer (≥ 0)

### `ItemData`

The entries of an item's kind: a solid (it holds `color`) or a footage item (it holds `kind`).

Value: object that is one of `color`, `kind`.

Told apart by the one member it holds:

- `color`: `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor); `width`: integer (≥ 0); `height`: integer (≥ 0); `pixelAspect`: number (≥ 0)
- `kind`: `file`: [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink) (optional); `kind`: one of `video`, `still`, `sequence`, `audio`, `model`, `data`; `width`: integer (≥ 0); `height`: integer (≥ 0); `pixelAspect`: number (≥ 0); `frameRate`: [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate); `nativeRate`: [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) (optional); `duration`: [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick); `hasVideo`: boolean; `hasAudio`: boolean; `alphaChannel`: one of `straight`, `premultiplied`, `ignore`; `matteColor`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor); `loopCount`: integer (≥ 1); `codec`: string; `missing`: boolean; `sequence`: array of [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink) (optional); `colorProfile`: [`kdm.ColorSpace`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolorspace) (optional); `layer`: [`SourceLayer`](#sourcelayer) (optional); `fields`: one of `off`, `upperFirst`, `lowerFirst` (optional); `invertAlpha`: boolean (optional); `linearLight`: boolean (optional); `preserveRgb`: boolean (optional); `data`: [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) (optional); `page`: integer (≥ 0) (optional); `alphabetical`: boolean (optional); `startTimecode`: integer (optional)
- none of them: `{}`

### `Kerning`

Kerning between a character and the one before it.

Value: object tagged by `kind`: `metrics`, `optical`, `manual`.

Told apart by `kind`:

- `metrics`: no further members
- `optical`: no further members
- `manual`: `amount`: number

### `KeyData`

Everything of a key but its time and its value: its interpolation, eases, tangents, flags and label.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `inInterp` | one of `linear`, `bezier`, `hold` |  | required | The temporal interpolation into the key. |
| `outInterp` | one of `linear`, `bezier`, `hold` |  | required | The temporal interpolation out of the key. |
| `inEase` | array of [`Ease`](#ease) |  | required | The incoming ease, one per dimension; empty: none. |
| `outEase` | array of [`Ease`](#ease) |  | required | The outgoing ease, one per dimension; empty: none. |
| `continuous` | boolean |  | required | Temporal continuous: the in and out speeds stay equal. |
| `autoBezier` | boolean |  | required | Temporal auto Bezier. |
| `inTangent` | [number, number, number] |  | required | The incoming spatial tangent, relative to the key, in the property's unit (pixels for a position). |
| `outTangent` | [number, number, number] |  | required | The outgoing spatial tangent, relative to the key, in the property's unit (pixels for a position). |
| `spatialAuto` | boolean |  | required | The spatial tangents follow the neighbouring keys. |
| `spatialContinuous` | boolean |  | required | The spatial tangents stay in line. |
| `roving` | boolean |  | required | Roving: the key takes the time that gives the path an even speed. |
| `label` | [`Label`](#label) |  |  | The key's colour label; left out: none. |

### `Keyframe`

A key of a property written whole (a composition's Global Light): its time and value with the members of `KeyData`.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `time` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The key's time in layer time, in ticks. |
| `value` | [`PropValue`](#propvalue) |  | required | The property's value at the key. |
| `inInterp` | one of `linear`, `bezier`, `hold` |  | required |  |
| `outInterp` | one of `linear`, `bezier`, `hold` |  | required |  |
| `inEase` | array of [`Ease`](#ease) |  | required |  |
| `outEase` | array of [`Ease`](#ease) |  | required |  |
| `continuous` | boolean |  | required |  |
| `autoBezier` | boolean |  | required |  |
| `inTangent` | [number, number, number] |  | required |  |
| `outTangent` | [number, number, number] |  | required |  |
| `spatialAuto` | boolean |  | required |  |
| `spatialContinuous` | boolean |  | required |  |
| `roving` | boolean |  | required |  |
| `label` | [`Label`](#label) |  |  |  |

### `Label`

A colour label; `none` is no label.

Value: one of `none`, `red`, `yellow`, `aqua`, `pink`, `lavender`, `peach`, `seaFoam`, `blue`, `green`, `purple`, `orange` and 5 more.

### `LayerSource`

What a layer shows. The item is also the layer's `sourceItem` reference.

Value: object tagged by `kind`: `footage`, `comp`, `solid`, `text`, `shape`, `null`, `camera`, `light`, `model`, `primitive`.

Told apart by `kind`:

- `footage`: `item`: integer (≥ 0)
- `comp`: `item`: integer (≥ 0)
- `solid`: `item`: integer (≥ 0)
- `text`: no further members
- `shape`: no further members
- `null`: no further members
- `camera`: no further members
- `light`: `light`: one of `parallel`, `spot`, `point`, `ambient`, `environment`
- `model`: `item`: integer (≥ 0)
- `primitive`: `primitive`: one of `cube`, `sphere`, `plane`, `torus`, `cone`, `cylinder`

### `OpenType`

The OpenType features a run turns on; left out where every one is at its default.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `discretionaryLigatures` | boolean |  | required |  |
| `contextualAlternates` | boolean |  | required |  |
| `stylisticAlternates` | boolean |  | required |  |
| `stylisticSets` | integer (≥ 0) |  | required | Bit `n - 1` turns on stylistic set `n` (1 to 20). |
| `swash` | boolean |  | required |  |
| `titling` | boolean |  | required |  |
| `ordinals` | boolean |  | required |  |
| `fractions` | boolean |  | required |  |
| `allSmallCaps` | boolean |  | required |  |
| `figureStyle` | one of `default`, `lining`, `oldStyle` |  | required |  |
| `figureWidth` | one of `default`, `proportional`, `tabular` |  | required |  |

### `OutputModule`

What a render writes and how.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  |  | The preset the module came from; left out: none. |
| `format` | one of `h264`, `proRes`, `pngSequence`, `jpegSequence`, `tiffSequence`, `exrSequence`, `gif`, `webm`, `wav`, `aiff`, `hevc`, `av1` |  | required |  |
| `channels` | one of `rgb`, `rgba`, `alpha` |  | required |  |
| `alphaMode` | one of `straight`, `premultiplied` |  | required |  |
| `output` | string |  | required | Where the render writes: a path or a file name pattern. A destination, not a link. |
| `quality` | integer (≥ 0, ≤ 100) |  | required | The encoder's quality, 1 to 100. |
| `bitrate` | integer (≥ 0) | [`kbps`](#domain-units) | required | Kilobits per second. |
| `webmBitrate` | boolean |  | required | WebM: by `bitrate` rather than `quality`. |
| `keyframeInterval` | integer (≥ 0) |  | required | Frames between key frames; 0: automatic. |
| `proresProfile` | one of `proxy`, `lt`, `standard`, `hq`, `p4444`, `p4444Xq` |  | required |  |
| `crop` | object: `enabled`, `useRoi`, `roi`, `top`, `left`, `bottom`, `right` |  | required |  |
| `resize` | object: `enabled`, `width`, `height`, `lockAspect`, `quality` |  | required |  |
| `audio` | one of `auto`, `on`, `off` |  | required |  |
| `audioSampleRate` | integer (≥ 1) |  | required | In hertz. |
| `audioChannels` | integer (≥ 1, ≤ 2) |  | required |  |
| `audioFormat` | one of `s16`, `s24`, `f32` |  | required |  |
| `gifLoop` | boolean |  | required |  |
| `codec` | object: `profile`, `level`, `rateControl`, `quality` |  | required |  |
| `webmCodec` | one of `vp9`, `av1` |  | required |  |
| `audioBitrate` | integer (≥ 0) | [`kbps`](#domain-units) | required | Kilobits per second. |
| `opusApplication` | one of `audio`, `voip` |  | required |  |
| `includeProjectLink` | boolean |  | required |  |

`OutputModule.crop` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `useRoi` | boolean |  | required | Crop to `roi` instead of the edges. |
| `roi` | object: `x`, `y`, `width`, `height` |  |  | The region of interest in composition pixels: its top-left corner and its size. |
| `top` | integer | pixels | required |  |
| `left` | integer | pixels | required |  |
| `bottom` | integer | pixels | required |  |
| `right` | integer | pixels | required | Pixels taken off each edge; below 0 adds transparent pixels. |

`OutputModule.resize` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `width` | integer (≥ 0) | pixels | required |  |
| `height` | integer (≥ 0) | pixels | required |  |
| `lockAspect` | boolean |  | required |  |
| `quality` | one of `low`, `high` |  | required |  |

`OutputModule.codec` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `profile` | one of `main`, `main10` |  | required |  |
| `level` | integer (≥ 0) |  |  |  |
| `rateControl` | one of `bitrate`, `quality` |  | required |  |
| `quality` | integer (≥ 0, ≤ 100) |  | required |  |

### `ParaStyle`

The paragraph settings of one paragraph.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `justify` | one of `left`, `center`, `right`, `justifyLastLeft`, `justifyLastCenter`, `justifyLastRight`, `justifyAll` |  | required |  |
| `indentLeft` | number | pixels | required | The start margin (left in left-to-right text). |
| `indentRight` | number | pixels | required | The end margin. |
| `indentFirstLine` | number | pixels | required | The first line's extra indent. |
| `spaceBefore` | number | pixels | required |  |
| `spaceAfter` | number | pixels | required |  |
| `direction` | one of `leftToRight`, `rightToLeft` |  | required |  |
| `composer` | one of `everyLine`, `singleLine` |  | required |  |
| `hangingPunctuation` | boolean |  | required |  |

### `ParamUi`

How a property is shown and edited.

Value: object tagged by `kind`: `number`, `slider`, `ratioByUnits`, `ratio`, `ratioSlider`, `angle`, `pixels`, `point`, `point3`, `color`, `checkbox`, `popup` and 8 more.

Told apart by `kind`:

- `number`: no further members
- `slider`: `min`: number; `max`: number; `sliderMin`: number; `sliderMax`: number; `decimals`: integer (≥ 0)
- `ratioByUnits`: `units`: string; `ratioOption`: integer (≥ 0); `ratio`: boolean
- `ratio`: no further members
- `ratioSlider`: `min`: number; `max`: number; `sliderMin`: number; `sliderMax`: number; `decimals`: integer (≥ 0)
- `angle`: no further members
- `pixels`: no further members
- `point`: no further members
- `point3`: no further members
- `color`: no further members
- `checkbox`: no further members
- `popup`: `options`: array of string
- `layer`: no further members
- `mask`: no further members
- `path`: no further members
- `text`: no further members
- `file`: `filters`: array of string
- `gradient`: no further members
- `hidden`: no further members
- `hiddenPopup`: `options`: array of string

### `ProjectSettings`

The project settings.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `bitDepth` | integer (≥ 8, ≤ 32) |  | required | Bits per channel: 8, 16 or 32. |
| `linearize` | boolean |  | required | The working space is linear light. |
| `workingSpace` | [`kdm.ColorSpace`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolorspace) |  |  | The working space; left out: no colour management. |
| `blendLinear` | boolean |  | required | Layers blend in linear light. |
| `timeDisplay` | one of `timecode`, `frames`, `feet35`, `feet16` |  | required | How times are shown. |
| `frameStart` | integer (≥ 0) |  | required | The number of the first frame (0 or 1). |
| `audioSampleRate` | integer (≥ 1) |  | required | In hertz. |
| `gpuAcceleration` | boolean |  | required |  |
| `comment` | string |  |  | The project's comment; left out: none. |
| `colorEngine` | one of `adobe`, `ocio` |  | required | The built-in colour management (`adobe`, ICC-style working spaces) or OCIO with ACES working spaces. |
| `hdr` | one of `clip`, `compand`, `toneMap` |  | required | How values above 1 reach standard-dynamic-range output. |
| `outputSpace` | [`kdm.ColorSpace`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolorspace) |  |  | The space of renders and the viewer; left out: sRGB. |
| `workingGamma` | number |  | required | The working gamma without a working space, 2.2 or 2.4. |

### `PropValue`

A property's value, told apart by `kind`. A number is in the unit the property's `ui` gives: degrees for an angle, a fraction for a ratio (opacity 0 to 1, scale 1 for 100 %), pixels for pixels and points; a slider's own range otherwise.

Value: object tagged by `kind`: `scalar`, `vec2`, `vec3`, `color`, `bool`, `enum`, `path`, `text`, `layer`, `gradient`, `string`, `time` and 1 more.

Told apart by `kind`:

- `scalar`: `value`: number
- `vec2`: `value`: [number, number]
- `vec3`: `value`: [number, number, number]
- `color`: `value`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- `bool`: `value`: boolean
- `enum`: `value`: string
- `path`: `value`: [`ShapePath`](#shapepath)
- `text`: `value`: [`TextDocument`](#textdocument)
- `layer`: `value`: integer (≥ 0) (optional)
- `gradient`: `value`: [`GradientRamp`](#gradientramp)
- `string`: `value`: string
- `time`: `value`: [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick)
- `file`: `value`: object that is one of `asset`, `target` (optional)

`PropValue.value` variants (variant `file`):

Told apart by the one member it holds:
- `asset`: [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)
- `target`: [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink)

### `Property`

A property written whole, with its keys (a composition's Global Light).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `uid` | integer (≥ 0) |  | required | The property's id within its layer. |
| `match` | string |  | required | The id of the property within its parent (`globalLightAngle`). |
| `name` | string |  | required |  |
| `value` | [`PropValue`](#propvalue) |  | required |  |
| `keys` | array of [`Keyframe`](#keyframe) |  |  | The keys, in time order; left out: not animated. |
| `expr` | [`Expression`](#expression) |  |  |  |
| `ui` | [`ParamUi`](#paramui) |  | required |  |
| `spatial` | boolean |  | required |  |
| `holdOnly` | boolean |  | required |  |
| `threeDOnly` | boolean |  | required |  |
| `twoDOnly` | boolean |  | required |  |
| `shownDims` | integer (≥ 0) |  | required |  |
| `staticOnly` | boolean |  | required |  |

### `RenderPresets`

The project's render presets and their defaults.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `renderSettings` | array of [`RenderSettings`](#rendersettings) |  |  | Named render settings; left out: none. |
| `outputModules` | array of [`OutputModule`](#outputmodule) |  |  | Named output modules; left out: none. |
| `defaults` | object: `renderSettings`, `outputModules` |  | required |  |

`RenderPresets.defaults` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `renderSettings` | array of [`SlotPreset`](#slotpreset) |  | required |  |
| `outputModules` | array of [`SlotPreset`](#slotpreset) |  | required |  |

### `RenderSettings`

A render's settings.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  |  | The preset the settings came from; left out: none. |
| `quality` | one of `best`, `draft` |  | required |  |
| `resolution` | number (≥ 0) | fraction | required | The output scale, 1 for full size. |
| `timeSpan` | [`TimeSpan`](#timespan) |  | required |  |
| `frameRate` | [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) |  |  | Left out: the composition's. |
| `motionBlur` | boolean |  | required |  |
| `motionBlurMode` | one of `current`, `onForChecked`, `offForAll` |  | required |  |
| `frameBlending` | one of `current`, `onForChecked`, `offForAll` |  | required |  |
| `fieldRender` | one of `off`, `upperFirst`, `lowerFirst` |  | required |  |
| `pulldown` | one of `off`, `wssww`, `sswww`, `swwws`, `wwwss`, `wwssw` |  | required |  |
| `effects` | one of `current`, `allOn`, `allOff` |  | required |  |
| `solo` | one of `current`, `allOff` |  | required |  |
| `guideLayers` | one of `current`, `allOff` |  | required |  |
| `colorDepth` | integer (≥ 8, ≤ 32) |  |  | The bits per channel frames render at: 8, 16 or 32; left out: the project's depth. |
| `skipExisting` | boolean |  | required |  |
| `proxyUse` | one of `currentSettings`, `useAll`, `useCompOnly`, `useNone` |  | required |  |
| `storageOverflow` | boolean |  | required |  |

### `ShapePath`

A Bezier path (a mask, a shape path).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `vertices` | array of [number, number] |  | required | The vertices, `[x, y]` in the pixels of the layer. |
| `inTangents` | array of [number, number] |  | required | Each vertex's incoming tangent, relative to the vertex. |
| `outTangents` | array of [number, number] |  | required | Each vertex's outgoing tangent, relative to the vertex. |
| `closed` | boolean |  | required | Whether the last vertex joins the first. |
| `feather` | array of object: `segment`, `t`, `radius`, `tension` |  |  | Variable-width mask feather points; left out: none. |

`ShapePath.feather[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `segment` | integer (≥ 0) |  | required | The segment, from vertex `segment` to the next. |
| `t` | number (≥ 0, ≤ 1) | fraction | required | Where on the segment, as its Bezier parameter. |
| `radius` | number | pixels | required | The feather; above 0 outward, below 0 inward. |
| `tension` | number (≥ 0, ≤ 1) | fraction | required | 0: the radius blends smoothly into the neighbouring points; 1: linearly. |

### `SlotPreset`

The default preset of one kind of render.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `slot` | one of `movie`, `still`, `preRender`, `movieProxy`, `stillProxy` |  | required |  |
| `preset` | string |  | required | The preset, by name. |

### `SourceLayer`

One layer of a layered still (a PSD document, a PDF page) used as footage.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `index` | integer (≥ 0) |  | required | The layer's place in the file, the bottom of the stack 0. |
| `name` | string |  | required |  |
| `layerSize` | boolean |  | required | The footage is the layer's own bounds rather than the document's size. |
| `embedded` | string |  |  | A smart object's embedded file, by the id the file gives it. |
| `placed` | boolean |  |  | The smart object is drawn as placed (warped and pinned to its corners). |

### `TextDocument`

A text layer's Source Text: its character and paragraph settings; the characters are the `text` field beside it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `text` | string |  |  | The characters, when they are kept here rather than in the node's or key's `text` field; the kit's writer leaves them out. |
| `fontFamily` | string |  | required |  |
| `style` | string |  | required |  |
| `fontSize` | number (≥ 0) | pixels | required |  |
| `fill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `stroke` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `strokeWidth` | number (≥ 0) | pixels | required |  |
| `applyFill` | boolean |  | required |  |
| `applyStroke` | boolean |  | required |  |
| `strokeOverFill` | boolean |  | required |  |
| `tracking` | number |  | required | Thousandths of an em after each character. |
| `leading` | number | pixels |  | Left out: automatic. |
| `justify` | one of `left`, `center`, `right`, `justifyLastLeft`, `justifyLastCenter`, `justifyLastRight`, `justifyAll` |  | required |  |
| `baselineShift` | number | pixels | required |  |
| `horizontalScale` | number (≥ 0.01, ≤ 10) | fraction | required | 1: none. |
| `verticalScale` | number (≥ 0.01, ≤ 10) | fraction | required | 1: none. |
| `fauxBold` | boolean |  | required |  |
| `fauxItalic` | boolean |  | required |  |
| `allCaps` | boolean |  | required |  |
| `smallCaps` | boolean |  | required |  |
| `boxSize` | object: `width`, `height` |  |  | Paragraph text: the box's width and height; left out: point text. |
| `boxPos` | object: `x`, `y` |  | required | The box's top-left corner, relative to the layer's origin (the transform's `origin`). |
| `tsume` | number (≥ 0, ≤ 1) | fraction | required | The fraction of the space around each character removed. |
| `verticalPosition` | one of `baseline`, `superscript`, `subscript` |  | required |  |
| `kerning` | [`Kerning`](#kerning) |  | required |  |
| `ligatures` | boolean |  | required |  |
| `tateChuYoko` | boolean |  | required |  |
| `verticalRomanUpright` | boolean |  | required |  |
| `opentype` | [`OpenType`](#opentype) |  |  |  |
| `variations` | array of object: `axis`, `value` |  |  |  |
| `indentLeft` | number | pixels | required |  |
| `indentRight` | number | pixels | required |  |
| `indentFirstLine` | number | pixels | required |  |
| `spaceBefore` | number | pixels | required |  |
| `spaceAfter` | number | pixels | required |  |
| `direction` | one of `leftToRight`, `rightToLeft` |  | required |  |
| `composer` | one of `everyLine`, `singleLine` |  | required |  |
| `hangingPunctuation` | boolean |  | required |  |
| `vertical` | boolean |  | required | Vertical text. |
| `runs` | array of object: `len`, `style` |  |  | Character settings by run, in order, where they differ from the document's; left out: none. |
| `paragraphs` | array of [`ParaStyle`](#parastyle) |  |  | Paragraph settings by paragraph, in order; left out: the document's for every paragraph. |

`TextDocument.boxSize` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | pixels | required |  |
| `height` | number | pixels | required |  |

`TextDocument.boxPos` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | pixels | required |  |
| `y` | number | pixels | required |  |

`TextDocument.variations[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `axis` | string |  | required |  |
| `value` | number |  | required |  |

`TextDocument.runs[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `len` | integer (≥ 0) |  | required | The number of characters the run covers. |
| `style` | [`CharStyle`](#charstyle) |  | required |  |

### `TimeSpan`

The part of the composition a render covers, in composition time.

Value: object tagged by `kind`: `workArea`, `lengthOfComp`, `custom`.

Told apart by `kind`:

- `workArea`: no further members
- `lengthOfComp`: no further members
- `custom`: `start`: [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick); `end`: [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick)

### `TrackMatte`

A track matte.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `layer` | integer (≥ 0) |  | required | The matte layer, by its `id`. |
| `kind` | one of `alpha`, `alphaInverted`, `luma`, `lumaInverted` |  | required |  |

### `TrackerSettings`

A motion tracker's settings.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | one of `stabilize`, `transform`, `affine`, `perspective`, `raw` |  | required | What the track drives. |
| `trackPosition` | boolean |  | required | Tracks position. |
| `trackRotation` | boolean |  | required | Tracks rotation. |
| `trackScale` | boolean |  | required | Tracks scale. |
| `targetLayer` | integer (≥ 0) |  |  | The layer the track is applied to, by its `id`; left out: none. |
| `options` | object: `channel`, `blur`, `enhance`, `subpixel`, `adaptEveryFrame`, `threshold`, `action`, `trackShape` |  | required |  |

`TrackerSettings.options` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `channel` | one of `rgb`, `luminance`, `saturation` |  | required |  |
| `blur` | number (≥ 0) | pixels | required | The blur before matching. |
| `enhance` | boolean |  | required |  |
| `subpixel` | boolean |  | required |  |
| `adaptEveryFrame` | boolean |  | required |  |
| `threshold` | number (≥ 0, ≤ 1) | fraction | required | The lowest confidence kept, 0 to 1. |
| `action` | one of `continue`, `stop`, `extrapolate`, `adapt` |  | required | What a frame below the threshold does. |
| `trackShape` | boolean |  | required |  |

## Domain units

The units of the kit's domain the schema declares (`units`), beside KitModel M29's; a `unit` names one of them:

| Unit | What it is |
| --- | --- |
| `kbps` | kilobits per second (a bitrate) |

## Shared types

The shared types this format stores, defined in kition-base:

- [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)
- [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- [`kdm.ColorSpace`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolorspace)
- [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor)
- [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions)
- [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate)
- [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink)
- [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick)
- [`kdm.TimeRange`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtimerange)

## Not yet described

The schema describes every value.

<!-- kition-format:end -->

## A minimal file

The `content.json` of a new project holding one empty composition, `Comp 1` (1920 × 1080, 30
frames per second, 10 seconds), as the kit stores it (a test checks it): the root `Project` (its
object id is always `project`) with its settings and its item list, the composition's `Item`
(engine id 1, label `sandstone`, its `comp` reference) and its `Comp` object with its settings. A
composition without layers, markers, guides or controls holds none of those lists; the Global
Light is two properties written whole. The kit mints new object ids and a new `docId` for every
project.

```json
{
  "kdm": 1,
  "kit": "kit.motion",
  "docId": "01a24a0a-6a10-7000-8000-000000000000",
  "schemaVersion": 1,
  "objects": {
    "01a24a0a-6a10-7000-8000-000000000001": {
      "$type": "Item",
      "attrs": { "comment": "", "label": "sandstone" },
      "comp": "01a24a0a-6a10-7000-8000-000000000002",
      "id": 1,
      "kind": "comp",
      "name": "Comp 1"
    },
    "01a24a0a-6a10-7000-8000-000000000002": {
      "$type": "Comp",
      "attrs": {
        "background": { "rgb": "#000000" },
        "displayStart": 0,
        "draft3d": false,
        "duration": 2540160000000,
        "enableFrameBlending": true,
        "enableMotionBlur": true,
        "frameRate": { "denominator": 1, "numerator": 30 },
        "globalLight": {
          "altitude": {
            "holdOnly": false,
            "match": "globalLightAltitude",
            "name": "Global Light Altitude",
            "shownDims": 0,
            "spatial": false,
            "staticOnly": false,
            "threeDOnly": false,
            "twoDOnly": false,
            "ui": { "kind": "angle" },
            "uid": 0,
            "value": { "kind": "scalar", "value": 30 }
          },
          "angle": {
            "holdOnly": false,
            "match": "globalLightAngle",
            "name": "Global Light Angle",
            "shownDims": 0,
            "spatial": false,
            "staticOnly": false,
            "threeDOnly": false,
            "twoDOnly": false,
            "ui": { "kind": "angle" },
            "uid": 0,
            "value": { "kind": "scalar", "value": 120 }
          }
        },
        "height": 1080,
        "hideShy": false,
        "motionBlurAdaptiveLimit": 128,
        "motionBlurSamples": 16,
        "pixelAspect": 1,
        "posterTime": 0,
        "preserveFrameRate": false,
        "preserveResolution": false,
        "renderer": "classic3d",
        "shutterAngle": 180,
        "shutterPhase": -90,
        "width": 1920,
        "workArea": { "start": 0, "duration": 2540160000000 }
      }
    },
    "project": {
      "$type": "Project",
      "attrs": {
        "schema": 1,
        "settings": {
          "audioSampleRate": 48000,
          "bitDepth": 8,
          "blendLinear": false,
          "colorEngine": "adobe",
          "frameStart": 0,
          "gpuAcceleration": true,
          "hdr": "clip",
          "linearize": false,
          "timeDisplay": "timecode",
          "workingGamma": 2.2
        }
      },
      "items": ["01a24a0a-6a10-7000-8000-000000000001"]
    }
  }
}
```

- `kdm`, `kit`, `docId`, `schemaVersion`: the KDM version, the kit, the document's id and the
  schema version the content was written with.
- `objects`: every object by its id, each with its `$type`; a field left out is empty.
- The `Item`: its engine `id` and `name`, `kind` `comp`, its label and comment in `attrs`, and
  `comp`, the `Comp` object it owns.
- The `Comp`: its `attrs`, one entry per setting: size in pixels, `frameRate`, `duration` and
  `workArea` in ticks (10 seconds is 2,540,160,000,000), the background colour, motion blur and
  3D settings, and the Global Light.
- `project`: the format version and the project settings in `attrs`, and `items`, the project's
  items in order.
