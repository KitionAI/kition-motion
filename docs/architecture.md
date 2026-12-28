# Architecture

> **Last reviewed:** 2026-11-17 · **Last updated:** 2026-11-17

Kition Motion is a stack of small Rust crates. The engine knows nothing about the user interface;
`kition-motion-kit` (`bindings/wasm`, the engine of the kit's editor in `web/`) and the headless
`kition-motion` program (`bindings/headless`, for Kition's agent) sit on top of the same `Session`
and drive it through the same command registry.

## The kit and its host

- The kit draws **its own editor**: `web/` is a React app on `@kition/base/editor` (kition-base's
  shared kit UI library) with the menu bar, the composition viewer, the transport, the layer
  timeline and the Transform properties. A host (Kition, or `web/dev.html` for development) shows
  it in an iframe and talks to it over the Kit UI protocol (`kition-kit-ui/1`, kition-base
  `docs/platform/reference/ui-protocol.md`). The editor is styled only with the host's theme tokens
  and the SDK editor's components; ribbon labels and command titles are translated by `PHRASES` in
  `web/src/strings.ts` (the editor's own `en-US` and `zh-CN` strings). Files go only through the
  host.
- `bindings/wasm` compiles the engine to WebAssembly on the public `KitionPkg/kition-base` crate; the
  editor runs it in a Web Worker. The kit contract and the Kition platform rules live in kition-base
  (`docs/platform/kits/engine.md`, `docs/platform/reference/ui-protocol.md`), the agent protocol in
  KHP ([kitharness/kitharness](https://github.com/kitharness/kitharness)); they are changed there,
  not here. `kition-motion-kit` keeps passing `kition_kit::testing::check_contract`, and `kit.json`
  passes kition-base's `tools/check-manifest.mjs`.
- Footage is read only through `kition_kit::host` (lent files). The engine never reads the
  filesystem directly and never writes outside memory, and treats a missing file as offline
  footage.
- [Kition Base media crates](https://github.com/KitionPkg/kition-base/tree/main/crates/media)
  provide the time base, frame types, file readers, codecs, encoders and the timeline
  interchange formats with the neutral edit timeline they read and write. Motion handles
  footage placement, rendering and export jobs. Motion depends on no other kit.

## Never crash

People trust Kition Motion with hours of work. A malformed project, PSD, SVG, Lottie or media file,
a bad expression or script, a broken plug-in, a bad command or agent argument, a corrupt preferences
file or a full disk must produce an error the user (or agent) can act on, never a crash and never
lost work. This rule outranks feature work: a feature does not ship by adding a panic path, and a
crash is fixed before anything is built on top of it.

- **Fail with `Result<T, E>`** through the crate's error type and propagate with `?`; add context
  (`map_err`, an error variant) rather than discarding it. Lenient readers fall back and record the
  repair.
- **No panicking shortcuts in non-test code:** no `unwrap()`, `expect()`, `panic!`, `unreachable!`,
  `todo!` or `unimplemented!`. Use `?`, `ok_or(..)?`, `let … else`, `if let`, or `unwrap_or*` where a
  fallback is genuinely correct (never where it would silently corrupt a document). Unfinished
  features return an "unsupported" error. The only exception is a provably infallible literal,
  written as `#[allow(clippy::expect_used)]` + `.expect("why this cannot fail")`.
- **No `unsafe`** (`unsafe_code = "forbid"` for the workspace).
- **Every input-derived number is hostile.** Use `get()` instead of `[i]`/`[a..b]` when the position
  comes from a file, a user, an agent or arithmetic on those; slice strings only at char boundaries;
  use checked or saturating arithmetic for lengths, offsets and counts; guard division by zero and
  NaN/inf casts; cap allocations sized by input.
- **Bound recursion:** projects, precomps, expressions and SVG/PSD trees can be cyclic or deeply
  nested; walk them with seen-sets or depth limits.
- **Don't cascade:** handle lock poisoning (`lock().unwrap_or_else(PoisonError::into_inner)` or an
  error), and treat worker-thread join results as `Result`s.
- **Last-resort guard:** the engine runs command execution and file import/export under
  `catch_unwind` (`engine::guard`; the panic hook logs the panic), which turns an escaped panic into
  an error and keeps the document. It is a safety net, not a substitute for the rules above; keep
  `panic = "unwind"`.
- **Prove it:** every crash fix comes with a small synthetic regression test that panicked before
  the fix.

Tests, benches, fuzz targets and `xtask` may `unwrap()`; `.clippy.toml` allows it in tests. Crates
that are clean carry `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic,
clippy::unimplemented, clippy::todo, clippy::unreachable)]` in their crate root; new crates start
with it.

## 1. Crates and layering

Dependencies only point downward (or along the few same-layer edges listed below). `cargo xtask
layers` enforces this. Everything in L0 to L4 also builds for `wasm32-unknown-unknown` (`cargo xtask wasm`),
behind `bindings/wasm`.

| Layer | Crate (`kition-motion-…`) | Responsibility |
|---|---|---|
| L0 | `geom` | Vectors, matrices, quaternions, the layer transform (origin, position, scale, orientation, rotation) |
| L0 | `color` | sRGB and linear, HSL/HSV, luminance, the 38 blend modes, label colors |
| L1 | `raster` | Premultiplied float images, sampling, affine and projective warps, blurs, compositing (parallel with rayon) |
| L1 | `keyframe` | Animated values, keyframes with temporal ease and spatial Bezier, roving, hold, velocity |
| L1 | `segment` | Swappable trained models for Rotoscope Brush and face tracking: the `MaskModel` and `FaceModel` interfaces, a registry of open-licensed models (authors, license, URL, size, SHA-256), PyTorch checkpoint and TensorFlow Lite readers (with an interpreter), SHA-256, MobileSAM (TinyViT + Segment Anything decoder) and MediaPipe Face Landmarker (BlazeFace + Face Mesh V2) on rayon and ndarray's safe GEMM |
| L1 | `psd` | Photoshop PSD/PSB reader (layers, groups, masks, blend modes, text, layer effects, adjustment layers; 8/16/32-bit; RGB/CMYK/Gray/Lab) and a minimal writer, from Adobe's published format specification |
| L1 | `path` | Bezier paths, path operators (trim, offset, round corners, zig zag, twist, merge…), stroking, coverage masks |
| L2 | `project` | The document: items, compositions, layers, the property tree, render queue model, the project's JSON |
| L2 | `text` | Fonts, shaping, layout, per-glyph geometry, text animators and selectors |
| L2 | `effects` | The effect registry (306 effects) and their CPU implementations |
| L2 | `svg` | SVG import (W3C SVG 1.1/2 static subset: shapes, paths, transforms, `use`, CSS, gradients) and rasterisation at any scale |
| L2 | `pdf` | PDF, PDF-compatible Illustrator (`.ai`) and EPS (PostScript subset) vector footage into the `svg` render tree: paths, fills, strokes, shadings, tiling patterns, clipping, text (embedded TrueType / CFF / Type 1 / Type 3 fonts; the kit's `text` fonts for the standard 14), images, blend modes, soft masks, optional-content layers |
| L2 | `model` | 3D models for Advanced 3D: glTF 2.0 (`.gltf`/`.glb`) and OBJ/MTL import (meshes, PBR metallic-roughness materials and textures, node hierarchy, skins, animations), parametric primitives, extruded/bevelled outline meshes and polygon triangulation |
| L2 | `track` | Motion tracking: feature/search region point tracking (pyramid normalized cross-correlation, Lucas–Kanade sub-pixel refinement), confidence, homography/affine/similarity solves |
| L3 | `render` | Evaluation and compositing: sources, masks, effects, transforms, 3D, motion blur, mattes, blending, layer cache, audio mixdown |
| L3 | `media` | Footage decoding (Kition SDK codecs and VideoToolbox AV1 thumbnails on macOS), image sequences, PSD and SVG stills, frame cache |
| L3 | `expr` | The expression engine (JavaScript via boa) with the After Effects object model |
| L3 | `export` | Render queue encoding: H.264, HEVC and AV1 MP4, ProRes, WebM (VP9 + alpha or AV1, Opus), PNG/JPEG/TIFF/EXR sequences, GIF, WAV/AIFF |
| L3 | `interchange` | Editing-app interop through timeline interchange (FCP7 XML, FCPXML, OTIO, EDL, AAF, OMF via the SDK's `kition-media-interchange`): sequences ↔ compositions (§6a) |
| L3 | `lottie` | Lottie JSON / dotLottie import and export (layers, precomps, eased and spatial keyframes, shapes, masks, mattes) with a warnings list for what Lottie cannot express |
| L3 | `kdm-model` | The project on Kition's document model (KDM): schema, full and incremental writes, the reader, the post-merge repair and `MotionSession`, the KDM state the engine's command bridge (`engine::kdm_bridge`) writes each command to |
| L3 | `plugin` | Effect plug-ins: loads sandboxed WebAssembly effect modules (plug-in API v1; the wasmi interpreter behind the `wasm` feature, on for native hosts) into the effect registry ([plugins.md](features/plugins.md)) |
| L4 | `engine` | `Session`: project, branching undo history, editor state, the command registry and menus, the script window model (`script_windows`) |
| L4 | `script` | Scripting: JavaScript (boa) with an After Effects-style object model (`app.project`, comps, layers, properties, render queue) and script windows compatible with ScriptUI (dialogs, palettes, dockable panels; script-host threads so dialogs block `show()`), whose edits run engine commands; AE match names |
| L4 | `host` | A fully wired `Session` (media, expressions, scripting, WebAssembly plug-ins, exporter) for the frontends |
| L5 | `kition-motion-kit` | Kition's in-page Motion engine: a host session behind the Kition SDK's `KitDocument`, compiled to WebAssembly; footage through the SDK's lent files |
| L6 | `kition-motion` | The headless kit executable for Kition's agent, on kition-base's `kition-headless` |

Allowed same-layer edges: `path → keyframe, raster`, `text → path`, `pdf → svg, text`, `effects → project, text, path, track`,
`media / expr / export → render`, `export → media`, `lottie → format`, `host → engine, script`,
`script → engine`.

## 2. Time

All time is an integer `Tick`, 254 016 000 000 per second, the least common multiple of every
broadcast frame rate (×1001) and audio sample rate, so frame and sample positions are exact.
Keyframe times are in **layer time**; `layer_time = (comp_time - start_time) / stretch`, and a
Time Remap property overrides the source time. Commands snap layer times, keyframe times and
comp durations to whole frames. Timecode is only a display.

## 3. Document model

```
Project { settings, items, render_queue }
Item    { id, name, label, parent folder, kind: Folder | Comp | Footage | Solid }
Comp    { size, pixel aspect, frame rate, duration, start timecode, background, work area,
          layers (index 0 = layer #1), markers, motion blur shutter, renderer }
Layer   { id, name, source (footage | comp | solid | text | shape | null | camera | light),
          in/out/start, stretch, switches, blend mode, track matte, parent, props }
```

Everything animatable is a `Property` in the layer's `PropGroup` tree, addressed by a path such as
`transform/position`, `effects/#1/blurriness`, `masks/#1/feather`, or by `@uid`. Effects, masks,
text animators and shape contents are groups in the same tree.

A project file (`.kmotion`, `application/vnd.kition.motion+zip`) is a ZIP container
(the Kition document file of kition-base's `KitModel` M25 to M27, read and written by kition-base's `kition-container` through `kdm_model::container`): a stored `mimetype` entry
first, `meta.json` (the format and its version, the kit, the KDM and schema versions and the
project's document id) and `content.json`, the project's KDM content (kition-base data model 7.4:
the `kit.motion` KDM state's state with its document id and object ids, no history). Opening a file
loads that content as the project's KDM state (`kdm_model::file::open_file`), so the document keeps
its identity and its objects keep their ids across saves, copies and machines; saving writes the
KDM state's content (`Session::file_bytes`). A byte copy of a file is the same document; a host
forks a file into a new one (`file.fork`). Entries this build does not know are written back
unchanged. A file of a newer format or schema is refused (`newer-version`), never half-read, and
so is a project in the earlier JSON layout (refused as damaged: no reader of it is kept); bytes
that are no project are refused too. `.ecprojx` is the project as XML (File ▸ Save a Copy As
XML), a copy of its own: opening one makes a new document, and a project opened from one saves as
XML again.

Saving checks that the project reads back first (`Project::to_file_json`: JSON can't hold NaN or
infinity), and files are written atomically. A file holds the project's content only, never a
session's or a machine's state: what a render left on the Render Queue and the Render Queue
preferences stay on the machine, and the content depends on the state alone, so an unchanged
project saves the bytes it was opened from and two sessions that open one file save the same
bytes. The person's view (open compositions, current times, selections, zoom, preview resolution)
is the editor's state and never in the file. Footage is a workspace file the project names by its
path, never bytes in the file: the project's outgoing links. An effect's file parameter names a
file of the workspace the same way, or holds a copy the project keeps. The engine's extra
`linksOf` answers them (KitLinks LK1: `{ id: "item:<id>", kind: "media", target: { path } }`, each
frame of an image sequence and each proxy too, then `layer:<id>/prop:<uid>` for an effect's linked
file, reading no file), and the editor reports them to a host that lists `links` (`links/changed`,
LK4, `createLinkReporter`), so Kition packs them with a copy it sends. The engine does not
retarget links (`link.retarget`): after a rename the project's check reports the missing file. A layer's parent or track matte that names no layer of its
composition (an oddity the checks report) is kept as data, so the file holds what the project
held. Save, Save As, Save a Copy and Increment and Save keep the file's format (`.ecprojx` stays
XML).

There is one format version and one schema version, and no conversion of an earlier one: a
project that needs one is not opened.

### 3.1 Stored values

What a `.kmotion`'s `content.json` holds follows kition-base's `KitModel` M28 to M30 and `KitLinks`
LR-S1, and it is the same JSON that commands take and answer and the engine's project JSON holds
(one value, one JSON form). The engine's Rust types carry it in their serde attributes;
`kition_motion_project::stored` and `kition_motion_keyframe::stored` hold the values whose JSON
differs from their Rust shape. Lottie, SVG, PSD, PDF, the timeline interchange and the render
pipeline are written from the Rust values, so their output does not follow from this JSON.

- **Form.** Member names are lower camelCase (`frameRate`, `motionBlur`, `startTime`,
  `strokeWidth`, `outputModules`); words are lower camelCase (`"best"`, `"alphaInverted"`,
  `"seaFoam"`, `"darkGreen"`, a key's colour `label` as a layer's; the irregular ones are
  `"h264"`, `"proRes"`, `"pngSequence"`, `"webm"`, `"hevc"`,
  `"av1"`, `"p4444Xq"`, `"classic3d"`, `"advanced3d"`, `"feet35"`, `"displayP3"`, `"rec2100Pq"`,
  `"acesCg"`); a bit depth is the integer 8, 16 or 32 (`bitDepth`, a render's `colorDepth`). A
  value of several
  shapes names its shape by `kind`: a property value (`{"kind":"scalar","value":30}`,
  `{"kind":"vec3","value":[160,90,0]}`, `{"kind":"color","value":[1,0,0,1]}`,
  `{"kind":"path","value":{…}}`, `{"kind":"text","value":{…}}`, `{"kind":"gradient","value":{…}}`,
  `{"kind":"layer"}` for a layer reference that names no layer), a layer's source
  (`{"kind":"solid","item":3}`, `{"kind":"light","light":"spot"}`), an item's kind
  (`{"kind":"footage","data":{…}}`), a property group's kind (`groupKind`, beside the node's own
  `kind`), a parameter's control (`{"kind":"slider","min":0,…}`), a control, a
  render's time span, a text run's kerning (`{"kind":"manual","amount":-20}`) and a render's status.
  Pairs are objects with named members: a gradient's stops (`{"position":0.5,"color":[…]}`,
  `{"position":0.5,"opacity":1}`), a variable font's axes (`{"axis":"wght","value":700}`), a cue
  point's parameters (`{"name":…,"value":…}`) and the default render presets (`{"slot":"movie","preset":…}`).
  No `null` is written: an unset member is left out, an unset register is not in the content, and
  a reader takes a missing member as unset. The KDM schema's own fields (`Node.node` with `prop`
  and `group`, `Item.kind`, `Marker.label`) take the same words.
- **Files the project keeps.** The copy of a file the project owns (an effect's file parameter
  chosen in Effect Controls or given as text to a command: Apply Color LUT's LUT, an OCIO config
  or file transform, Lumetri's LUTs, Mocha shape data; a data footage item's text) is an asset
  reference (`{"asset":"kition-asset:<sha256>","mime":"text/plain","name":"look.cube"}`,
  kition-base's `kdm.AssetRef`, `KitModel` M30): the host keeps the bytes in its asset store and a
  package carries them as `assets/<sha256>`. The engine draws with a copy it holds by hash
  (`kition_motion_keyframe::file`): the editor keeps every asset the project names in the host's
  store and hands the engine the bytes of those it lacks (`assets`, `wantedAssets`, `addBlobs`);
  a draft or a peer gets them as blobs (`blobs`, `addBlobs`); a headless host reads them through
  `KitDocument::blob_source`; opening a package takes its `assets/` entries. An effect's file
  parameter holds `{"kind":"file","value":<asset reference or media link>}`, `{"kind":"file"}` for
  none; a layer whose effect names an asset not here yet draws without it and is not cached.
- **Links.** A footage item's file, each frame of an image sequence, a proxy's file and a file of
  the workspace an effect's file parameter names are files of the workspace, stored as links
  (`{"kind":"media","target":{"path":"clips/shot.mov"}}`, kition-base's `kdm.Link`) in `file`,
  `sequence` and a file parameter's `value`, the path relative to the project; an image
  sequence is one link per frame file, in play order, because a sequence imported in alphabetical
  order or with gaps in its numbering names files no pattern describes. The links the project
  reports to the host (`linksOf`, KitLinks LK1) are these. Render output paths are destinations a
  render writes, not links, and stay the Output Module's own `output`.
- **Expressions.** Expressions and scripts address properties by the names their language
  defines (`transform.opacity`, `thisLayer.inPoint`, `marker.key(1).comment`), never by these
  stored member names.

Units:

| Value | Unit |
| --- | --- |
| A time or a duration (a layer's `startTime`, `inPoint`, `outPoint`, a key's `time`, a marker's `time` and `duration`, a composition's `duration`, `workArea`, `displayStart`, `posterTime`, a footage item's `duration`, a render's custom time span, a comment anchor's `time`) | ticks, 254 016 000 000 per second (`kition_media_time::TICKS_PER_SECOND`), exact for every frame and sample rate, as Kition Film stores them: the shared `kdm.Tick`, a JSON integer within ±2^53 (about 9.85 hours); a project with a time beyond that is not written. Commands take and answer ticks only |
| A frame rate | a rational `{"numerator":30,"denominator":1}` |
| A composition's or a solid's size, a layer's position and origin, a mask's vertices and feather, a guide's position, a text's size, leading, baseline shift and box, an Output Module's crop and resize | pixels of the composition (or of the layer, for a mask and a layer's origin) |
| A pixel aspect ratio | a number, a pixel's width over its height |
| An angle (a rotation, an orientation, a composition's shutter angle and phase, the global light's angle and altitude) | degrees |
| Every colour (a composition's background, a footage item's matte colour, a mask's outline colour, a solid's colour, a text's fill and stroke, a property's colour value, a gradient's stops) | the shared `kdm.Color`: `{"rgb": "#RRGGBB"}` on the 8-bit grid, `{"rgbFloat": [r, g, b]}` otherwise (over-range in a 16 or 32 bpc project), `alpha` 0 … 1 when not opaque; expressions and scripts see `[r, g, b, a]` as fractions, 1 being nominal white |
| A keyframe's ease influence, a gradient's stop positions and opacities, a mask feather point's tension, a render's resolution (its output scale) | a fraction 0 … 1, 1 being 100% |
| An animatable property's value (opacity, scale, an effect's parameter) | the unit its definition declares (`ui`: `ratio`, `ratioSlider`, `ratioByUnits`, `angle`, `pixels`, a slider's range), the unit presets keep and commands take and answer: a ratio (opacity, scale, an effect's percent sliders, a light's intensity, a material's options, a star's roundness, a track point's confidence) is a fraction, 1 being 100% (opacity 0 … 1); a `ratioByUnits` value (a Range Selector's Start, End and Offset, a stroke Taper's lengths, 3D Glasses' offsets) is a fraction when its Units drop-down is on its percent option and pixels or a unit index otherwise (`build::sync_units`); expressions, scripts, the editor's fields and the graph editor show and take a ratio in percent |
| A layer's time stretch (`stretch`) | a ratio: 1 = normal speed, 2 = half speed, negative for reversed; the Time Stretch dialog and scripts show it in percent |
| A text document's horizontal and vertical scale (`horizontalScale`, `verticalScale`) and `tsume` | a ratio, 1 being 100% (tsume 0 … 1); expressions and scripts read and write a Source Text style's in percent |
| A text's tracking and manual kerning | thousandths of an em |
| A tracker's confidence threshold (`threshold`) and a track point's Confidence | a fraction 0 … 1 |
| An Output Module's quality and a codec's constant-quality setting | the encoders' scale 1 … 100 |
| A bitrate | kilobits per second |
| A sample rate | hertz |

## 4. Rendering

`Renderer::comp_frame(comp, t)` walks the layers bottom to top. For each visible layer it renders
the **source** (solid, footage frame, text, shape contents, or a nested comp), applies **masks**,
then **effects** in order, then **layer styles**, then the **transform** into comp space (with motion blur sub-samples
when enabled), the **track matte**, and finally **blends** into the accumulator. Adjustment layers
apply their effects to the accumulator.

Effects run in **effect space** (`kition_motion_render::effect_bounds`): layer pixels measured from
the top-left of the layer's effect bounds, which are the source rectangle, or for layers without
one (shape, text) a comp-sized rectangle centred on the layer's origin that their content
surrounds. A shape layer's default effect point (the bounds' centre) is therefore its content's
origin. The renderer moves the layer buffer into effect space for the whole
stack (`Buf::rebase`) and hands effects everything else in it too:
masks, other layers' pixels for layer parameters (each in its own effect space), the layer's own
frames at other times (`Renderer::layer_input`, also what Puppet and Rotoscope Brush read) and the
comp camera. `EvalCtx::effect_to_comp` maps effect space to the comp (`track.apply` uses it to
key Corner Pin's corners, which are effect points). Adjustment layers run their effects on the comp below
as it is.

Runs of 3D layers are composited per pixel through the
active camera, with lights, shadows and depth of field (Classic 3D), or rasterised as meshes by
the Advanced 3D renderer (below).

**Advanced 3D** (Composition Settings ▸ 3D Renderer ▸ Advanced 3D, `comp.renderer`;
`crates/render/render/src/three_d/adv`, `crates/engine/model`). A run of 3D layers becomes one scene of
world-space triangles: 3D model layers (glTF 2.0 / OBJ footage, mapped from +Y-up model units
into the layer by Geometry Options ▸ Model Scale; skins and animation clips played along layer
time), primitive layers (Layer ▸ New ▸ Cube/Sphere/Plane/Torus/Cone/Cylinder, parametric in
Geometry Options), text and shape layers with Geometry Options ▸ Extrusion Depth (glyph and
fill outlines flattened, triangulated with holes and extruded with Angular/Concave/Convex
bevels, per character so per-character 3D carries over), and a textured card for every other
3D layer. Classic 3D doesn't draw model or primitive layers, so adding one switches a Classic 3D
comp to Advanced 3D in the same undo step. Shading is physically based in linear light (glTF metallic-roughness; Cook–Torrance
GGX specular, Smith–Schlick geometry, Schlick Fresnel, Lambert diffuse, after Karis 2013):
parallel, spot and point lights with their falloffs, ambient lights, image-based
light from an Environment light whose Source (or the comp's Environment Layer, Layer ▸
Environment Layer) is an equirectangular image (cosine irradiance map; roughness-indexed mip
chain with the split-sum environment BRDF fit), and percentage-closer-filtered shadow maps
(spot: perspective, parallel: orthographic over the scene, point: six cube faces). Cards keep
Material Options (Accepts Lights/Shadows, Casts Shadows On/Only, Ambient, Diffuse, Specular);
models and primitives add Base Color, Metallic, Roughness, Emissive. Rasterisation runs at 2×2
supersampling with a reversed-Z depth buffer; opaque triangles resolve visibility first, the
transparent ones are sorted back to front and blended. The software rasteriser
(`adv::raster`) is the only implementation (see the GPU note, below).
Resolve, depth of field (a gather blur by
each pixel's circle of confusion from the camera's Depth of Field settings) and the conversion
back to the working encoding run on the CPU. **Motion blur** renders the scene at
sub-samples spread over the comp's shutter (angle, phase, samples per frame) — layers with the
Motion Blur switch, the camera and the lights at the sub-sample time, other layers at the frame
time — and averages them. Layers with a **blend mode, a track matte or Preserve Transparency**
are rendered on their own through the same camera and lights, hidden where the rest of the run
is nearer, and composited from the farthest to the nearest through the 2D path (a 3D matte is
itself drawn through the camera). **Environment Light Background** layers (Layer ▸ Light) draw
their equirectangular image behind the run, looked up by each pixel's view direction. Not yet:
collapsed 3D precomps (drawn flattened), morph targets, extruded strokes.

A **layer cache** keeps each layer's finished pixels (source, masks and effects) keyed by a hash of
its evaluated inputs, excluding the transform. Static and transform-only layers render once;
editing one layer re-renders only that layer. Each Render Queue job keeps its own layer cache
for its frames. Effects that read the clock directly are declared in
`effects::TIME_DEPENDENT`, and a test checks every registered effect against that list.

The kit keeps no in-memory viewer cache: `kition-motion-kit` serves frames to the in-page editor and `kition-motion` renders headlessly for
the agent. Resolution Auto still renders the pixels the magnification needs
(Full above 50 %, Half down to 33.3 %, Third down to 25 %, then Quarter).

A persistent **disk cache** (`render::disk_cache`, the `disk.diskCache*` settings) can back the
layer cache: layer buffers that were slow to render are written (LZ4, atomic rename,
checksummed) under 128-bit content keys, salted with the footage fingerprint, so entries survive
restarts and never go stale. LRU eviction keeps it under the size limit. The kit never opens one:
the host owns every file (`Session::host_files_only`).

**Time effects** (Echo, Posterize Time, Timewarp…) read the layer at other times through
`EffectHost::self_at`: the renderer renders the layer's source and masks (plus, optionally, the
effects before it) at that layer time via `Renderer::layer_input`, cached under separate *input*
keys, with a nesting-depth guard.

**Audio** is mixed by `render::audio::Mixdown` in blocks: Audio switch, solo, Audio Levels and
the Effect > Audio effects (`effects::audio_fx`). An export's mixdown and playback in the editor
(`mixAudio`) both use it, each with blocks of its own length. Layer and frame caches ignore the
switches that don't change pixels (Audio, Lock, Shy, Hide Shy Layers: `Switches::pixels`,
`Comp::same_pixels`), so toggling them keeps the cached frames.

What an effect does to sound is the Kition SDK's (`kition-media-audio-dsp`), shared with the other
kits; `audio_fx` keeps the parameters a project stores and says what each is to the SDK's. Tone and
Storyboard Score make sound and are Motion's own. `audio_fx/formulas.rs` has every effect written out
sample by sample, and its tests hold the SDK's to that; Reverb, a room of the SDK's, is held to the level
and the length of its own.

An effect has a memory (`audio_fx::Running`), and `Mixdown` keeps it from one block to the next, so how
long the blocks are is not heard. A block that does not start where the last one ended begins anew:

- Each effect of a layer is given the layer's sound from before the block (the pre-roll), as much as it
  takes to fall by 90 dB in it, up to a minute, and no more than there is since the layer's in point. A
  chain has the sum, up to two minutes. Of an echo that lasts longer the rest is only heard when playback
  comes from before it. An oscillator, and the pitch of Tone, is where its rate would have brought it since
  the layer's start.
- Settings, expressions and Audio Levels that move are read every 1/375 s of the comp's time, whatever the
  blocks are, and go straight from one reading to the next.
- A project that has changed is another one: the editor begins anew after each edit.

The sound of a layer follows its picture (`render::audio::speed`): stretched it is as much slower and
deeper, with a negative stretch it runs backwards, and Time Remap plays the sound of what is seen. Slower
than a hundredth of its speed, or faster than 32 times, it is silent, so that a still has no sound and a leap
is not run through. The layer's effects work on what is then heard, by the comp's clock. Before its in point a
layer is silent, Tone and Storyboard Score too, so nothing echoes it there. What makes its own sound begins
at its level all the same: the effects that hold no echo are run through the time before, so a compressor
has settled and a gate is open.

**Layer styles** (Layer ▸ Layer Styles; `crates/render/render/src/styles.rs`) render in layer space and
may grow the layer's bounds. Drop Shadow and Outer Glow become separate passes composited below the
layer with their own blend modes; the interior styles, Stroke and Bevel and Emboss are baked into
the layer body. Interior styles are clipped to the layer: they blend onto its colour inside its
shape and keep its alpha, so an anti-aliased edge mixes the style and the background only. Layer
opacity fades the whole stack; Knockout and the R/G/B channel switches apply at composite time. Styled pixels are cached separately from the layer content, so editing a style
reuses the cached source/masks/effects. Global Light is one setting per comp, mirrored into every
layer's Blending Options and kept in step after each edit.

**Paint and Puppet** are effects whose instances carry nested groups. Paint (`effects::paint`)
holds Brush / Clone / Eraser strokes (Path, Stroke Options, Transform, hidden Duration span);
strokes rasterize as brush-tip dabs and composite in order, and the layer cache key includes which
strokes are visible at the frame. Puppet (`effects::puppet`) holds meshes and pins: the mesh is
traced from the input alpha, expanded, and triangulated (Delaunay + constraint recovery, cached
by content); pins drive an as-rigid-as-possible solve (Igarashi et al. 2005) each frame and the
input is texture-mapped through the deformed triangles. Pins are selected like properties
(`puppet.selectPins`, marquee, Select All by kind) and rigged with expressions: Points Follow
Nulls / Nulls Follow Points take pins as well as paths, and `puppet.follow` gives follower pins a
Position expression that trails the leader by a delay. The renderer flattens nested effect
groups into `Params` keys (`effects::flatten_params`). Commands: `paint.*`, `puppet.*`.

Half, Third and Quarter resolution render proportionally fewer pixels end to end. Footage
starts at the render's size where the source can make it more cheaply than the full frame
(`FootageSource::frame_at_size`): movies in opaque 4:2:0 Y'CbCr are box-filtered to half size
before conversion (a quarter of the conversions; the result differs from converting first only
in blocks where colours clip) and resampled from there, as other frames are from full size.

**GPU:** rendering always runs on the CPU path. `Accelerator` stays in `crates/render/render` as an extension point, with no
implementor.

**Colour and bit depth** (`crates/render/render/src/color.rs`, `crates/support/color/src/space.rs`). Pixels are
`f32`, but 8 and 16 bpc projects clamp and quantise each layer after its source and masks and
after every effect, and the comp after every layer (16 bpc uses 0..32768), so over-range values
(Add, Screen, Exposure…) only survive in 32 bpc; blend modes without HDR support clamp their
inputs in 32 bpc. With a working space (sRGB, Rec. 709, Rec. 2020, Display P3; matrices derived
from the published primaries), footage is converted from its colour profile (stream metadata or
Interpret Footage, else sRGB) and the top-level comp is converted to the sRGB display. Linearize
Working Space runs everything in linear light; Blend Colors Using 1.0 Gamma linearises only for
blending. Layer cache keys include these settings.

**Frame blending**: footage and precomp layers whose source time falls between source frames
(rate conform, stretch, remap) blend the two neighbouring frames, by cross-fade (Frame Mix) or by
hierarchical block-matching optical flow and a bidirectional warp (Pixel Motion,
`raster::flow`).

**Collapse Transformations**: a collapsed precomp layer without masks, effects or styles draws
its nested layers straight into the parent with concatenated transforms (one resample), so
nested blend modes and adjustment layers act on the parent's layers; nested 3D layers use the
parent's camera and lights and, when the precomp layer is 3D, are depth-sorted with the parent's
3D run. Masks, effects or styles force a flattened render. Text layers are always rasterised at
their on-screen scale, as text is vector; on shape layers and vector footage the
switch is Continuously Rasterize and does the same. Quality: Draft samples
nearest-neighbour, Wireframe draws the layer bounds. Slip edit (`layer.slip`, Alt+PageUp/Down)
moves the source under fixed in/out points.

**Nested comps** show nothing before they start or after they end (`Comp::covers`), even when
the precomp layer is trimmed or remapped past them. A comp with **Preserve frame rate when nested
or in render queue** shows only its own frames when nested (`EvalCtx::nested_time` floors the
precomp layer's source time to its frame rate) and renders at its own rate in the Render Queue;
one with **Preserve resolution when nested** renders at full size inside a comp drawn at a lower
resolution (the buffer's scale places it).

**Motion blur** has one gate, `Renderer::mb_on`: the render options (Render Settings ▸ Motion
Blur, previews), the comp's switch and the layer's switch, limited by the precomp layers above
when switches affect nested comps. Layer motion, mask motion blur (the comp's Samples Per Frame,
four in Draft), effects that read the shutter and Advanced 3D all follow it, and the layer cache
key of a layer with masks or effects records it.

**Motion tracking** (Animation ▸ Track Motion / Stabilize Motion): a tracker
is a `Tracker` group under the layer's Motion Trackers group, with Track Point groups (Feature
Center, Feature Size, Search Offset, Search Size, Confidence, Attach Point, Attach Point Offset)
keyframed per analysed frame. `track.analyze` renders the layer's source frames
(`Renderer::layer_source`) on a background thread (`engine::tracking`, polled like the render
queue; blocking with `wait`), and `kition-motion-track` matches each point in parallel. One undo step
covers an analysis. `track.apply` keys the target's Position/Rotation/Scale, the tracked layer's
Anchor Point and Position (Stabilize), or a Corner Pin effect (Parallel / Perspective).

**Mask tracking** (`track.mask`, `engine::mask_track`) runs the same kind of background job over
the layer's source frames: `kition-motion-track`'s mask tracker detects features inside the mask,
tracks them with pyramidal Lucas–Kanade and fits the chosen model (position … perspective) with
RANSAC; the motion moves the Mask Path's vertices and tangents and is keyed per frame. **Mask
Interpolation** (`mask.interpolate`) uses `kition-motion-path`'s smart interpolation (arc-length
vertex insertion, shape-context matching, rigid in-betweens) to key in-between shapes.
The two **Face Tracking** methods (`kition_motion_track::face`) fit a face inside the mask instead:
a skin colour model from the first frame, the face outline along rays from the skin component's
centre (an area-moment ellipse gives centre, size and roll), facial features as the non-skin
components inside it, and an active-shape point distribution model trained on synthetic face
shapes (our own generator, no external weights) that fills and checks the landmarks. The outline
keys the Mask Path; Detailed Features keys a Face Track Points effect, and
`track.extractFaceMeasurements` derives a keyed Face Measurements effect (and copies its keys).
With a trained face model chosen (`kition_motion_segment::face::FaceModel`, the `face.model`
setting; `Session::models` hands it to the mask track; the kit's sessions have no folder to
install one in, see [preferences.md](features/preferences.md)), `FaceTracker::new_with` lets the model
find the face in the mask and follow it; the model's outline and named points replace the
classical steps, and chin and jaw still come from the outline so the measurements agree.

**Warp Stabilizer** (`effects::warp_stab`, `engine::warp`): `warp.analyze` renders the layer's
input to the effect (`Renderer::layer_input`: source, masks and the effects above it) for every
frame on a background thread and stores `kition-motion-track`'s `WarpAnalysis` (per-frame
translation / similarity / homography fits) as JSON in the effect's hidden Analysis parameter,
with a key of the layer's source, In/Out, start, stretch and Time Remap. `Session::edit` clears
analyses whose key no longer matches and queues them (`warp.status` reports them as `pending`);
`Session::poll_warp` starts the queued re-analyses, which the kit does not call. Rendering derives the stabilization plan (smoothed camera path or No Motion, framing,
auto-scale; cached per analysis and settings) and warps each frame. Subspace Warp also stores long
feature trajectories in the analysis, smooths them in a low-rank subspace (Liu et al. 2011) and
warps each frame with a content-preserving mesh (Liu et al. 2009) fitted to the smoothed
positions, rendered as a per-pixel mesh lookup; Synthesize Edges fills the
borders from neighbouring frames read with `EffectHost::self_at`. The effect lives in the
effects crate, hence the `effects → track` edge.

**Controls** (`project::controls`, `engine::commands::controls`): a comp's
`graphic_preset` field lists its exposed controls (properties, Media Replacement, groups, comments).
Every precomp layer of such a comp gets a Controls group (`GroupKind::Controls`,
children `eg<control id>`), kept in step by `Session::edit`; editing a child overrides it for
that instance. The renderer draws an instance with overrides from a copy of the project with the
overridden source properties set (`controls::with_overrides`). Graphic presets are `.ectemplate`
ZIPs: `manifest.json` (controls), `project.kmotion` (a `.kmotion` file: the comp and its dependencies), `media/…` and
`poster.png`; importing offsets every id past the project's (`controls::offset_ids`).
**Responsive Design — Time**: a time-stretched precomp maps time piecewise so its protected
marker regions play at 100 % (`eval::responsive_source_time`).

**Proxies and interpretation**: an item's `proxy` (footage or comp) is decoded in its place at
the source's nominal size when `RenderOpts::proxy` (Render Settings ▸ Proxy Use) allows it.
Interpret Footage's Separate Fields turns each field into a frame at twice the rate (the other
lines interpolated); pixel aspect stretches footage, solids and precomps in the comp
(`EvalCtx::par_ratio`, not inherited by children); Invert Alpha and Interpret As Linear Light
apply after decoding.

**3D Camera Tracker** (`effects::camera_tracker`, `engine::camera_track`, `kition-motion-track`'s
`camtrack`): `camera.analyze` / `track.camera` render the layer's input to the effect on a
background thread and run structure from motion in two steps. Step 1 follows Shi–Tomasi features
through the clip with pyramidal Lucas–Kanade (forward–backward checked, re-detected where the frame
has none) into long 2D tracks. Step 2 solves the camera: parallax keyframes; a two-view start from
the essential matrix (normalised 8-point in RANSAC) or a planar homography decomposition; incremental
resection and triangulation; a sparse Levenberg–Marquardt bundle adjustment (Schur complement over
the points, Huber loss) with the focal length fixed, shared, or per frame; a log-spaced and
golden-section focal search for Fixed Angle of View / Variable Zoom; a rotation-only model for tripod
pans, chosen by Auto Detect when it explains the tracks as well; with Solve Lens Distortion (or
Detailed Analysis) radial distortion `k1, k2` is adjusted jointly in a final bundle adjustment on
the raw tracks and the solve repeated on tracks undistorted with that estimate; Undistort Footage
renders the input through the inverse model. Tracks and solve are stored as JSON
in hidden effect parameters with keys: changing the layer's frames clears both, changing Shot Type,
Angle of View, Solve Method or deleting points only re-solves. The solve's canonical frame maps to
comp space so the first frame's camera is the default comp camera (or so a chosen ground plane is
the X-Z plane at the origin); `camera.addFromSolve` keys a one-node "3D Tracker Camera" on every
frame and places text, solids, nulls or a shadow catcher and light on the target plane.

**Rotoscope Brush & Edge Refine** (`kition_motion_track::roto`, `effects::roto`, `engine::roto`):
strokes (foreground, background, Edge Refine) are stored as JSON in the effect's hidden Strokes
parameter with the base frame and segmentation span. Each frame is segmented by graph cut
(Boykov–Jolly hard constraints, GrabCut colour mixtures, our own Boykov–Kolmogorov max-flow,
coarse to fine) and propagated to the next frame by warping the matte with block optical flow and
re-cutting in a Search Radius band; frames with correction strokes are re-cut with the warped
matte as a soft prior. With Version 2.0 / 3.0 and a trained model chosen (`kition_motion_segment`,
the `roto.model` setting; none can be installed in the kit), the model's foreground probability, prompted by the strokes or by the
warped matte, becomes a strong prior for the same cut (falling back to the classic result when it
disagrees with the flow); the model's id is part of the chain seed. Edge Refine bands get guided-filter + closed-form matting and
foreground-colour decontamination. Segmentations are derived data: each frame's chain key (Input
Key, settings, strokes from the base frame out) indexes a process-wide cache that renders fill on
demand (`self_at`) and `roto.propagate` fills in the background; `Session::edit` keeps the Input
Key in step with the layer's source, masks and upstream effects. Freeze stores final 8-bit mattes
in the effect.

**Content-Aware Fill** (`raster::inpaint`, `engine::commands::content_fill`): the hole is
where the layer's masked source (`Renderer::layer_input` with no effects) is under half
opacity, grown by Alpha Expansion. Optical flow between neighbouring membrane-filled frames is
*completed* inside the holes (membrane interpolation of the surrounding tiles' motion); each
missing pixel follows it forwards and backwards to the nearest frame (or reference frame) where
it is visible, the two candidates blended by temporal distance, with Lighting Correction adding
the membrane of the border mismatch (Poisson-style). What no frame shows is synthesised by
PatchMatch (Barnes et al. 2009) inside Wexler et al.'s (2007) multi-scale EM: Object refines each
frame starting from the previous result warped along the flow; Surface carries one synthesised
fill through the range; Edge Blend is the membrane fill alone. The frames are written as a PNG
sequence and imported into a "Fill" layer above the source. It runs as a generic **background
task** (`engine::jobs`: a closure with progress and cancel on a thread, inline on wasm32 or
with `wait`, whose result is applied on the UI thread as one undo step); `job.list` /
`job.cancel` show these tasks together with the render queue and the analyses.

**Scene Edit Detection** (`raster::cuts`) compares consecutive frames by colour-histogram
distance and motion-compensated (block-flow warped) luma error, takes their geometric mean and
marks frames that exceed a threshold and several times their neighbours' median; the cuts
become layer markers, split layers, or split-and-precomposed layers. **Auto-trace**
(`path::trace`) runs marching squares on the chosen channel, Douglas–Peucker simplification and
cubic fitting with Corner Roundness blending chord and smooth tangents; holes become Subtract
masks, and a work-area trace keys Mask Path per frame.

**Align Video to Data** reads data footage (File ▸ Import of `.json`, `.csv`, `.tsv`, kept as
text in the project). Supported data: JSON as an array of objects or an object holding one
(`{"samples": [...]}`), CSV/TSV with a header row (quoted fields allowed). The time key is the
`key` parameter or the first field named `time`, `timestamp`, `t`, `date`, `datetime`, `utc`,
`gps_time`, `seconds` or `time_s`; values may be ISO 8601 date-times (with `Z` or `±hh:mm`),
times of day (`hh:mm:ss.sss`), timecode (`hh:mm:ss:ff` at the footage rate), Unix seconds or
Unix milliseconds. The layer's Start Time becomes `dataStart + videoStart − firstSample`
(`videoStart` given, or else the footage file's creation date, which the kit cannot read: the host
owns every file, so there `videoStart` is required; reduced to a time of day when the data has no
dates).

**Scopes** (`raster::scopes`) are density plots of the viewer frame (rendered over the
comp background) with BT.601 / BT.709 / BT.2020 luma and colour-difference coefficients.

## 5. Expressions

Expressions are JavaScript, run by boa, with After Effects' object model (`thisComp`, `thisLayer`,
`time`, `value`, `wiggle`, `loopOut`, vector maths on arrays, and so on). A syntax error keeps the
text, disables the expression and shows a warning. `sampleImage` renders the
sampled layer through the evaluating renderer's footage source (`EvalCtx::footage`), cached per
thread and frame; `footage(name)` reads data footage (JSON, CSV, TSV imported with File ▸ Import,
text kept in the project) through `sourceData`, `sourceText` and `dataValue`. `expr.errors`
lists failing expressions. Each thread keeps one boa context; boa
leaves values on its stack whenever an exception unwinds through call frames (every pending
host request does), so a run that hits the stack limit gets a fresh context and is retried once.

## 5a. Scripting

`kition-motion-script` runs JavaScript (boa, a fresh context per run; the Script Console keeps one)
with an object model written from the behaviour the After Effects Scripting Guide documents:
`app`, `Project`, `ItemCollection`, `CompItem`/`FootageItem`/`FolderItem`, `LayerCollection`,
`AVLayer`/`TextLayer`/`ShapeLayer`/`CameraLayer`/`LightLayer`, `PropertyGroup`/`Property`
(values, keyframes, eases, expressions), `TextDocument`, `Shape`, `KeyframeEase`, `MarkerValue`,
`RenderQueue`/`RenderQueueItem`/`OutputModule`, `File`/`Folder` and the enums. The model lives in
`prelude.js`; it reads the session through `__query` (JSON snapshots of items, layers, property
nodes, values and keys) and edits only through `__exec`, which runs engine commands, so every
scripted edit is undoable and identical to the UI's. While a script runs the session is moved
into a thread-local the natives borrow (nothing borrowed enters the JS heap); the comp a call
targets is made active for that command only. `app.beginUndoGroup`/`endUndoGroup` fold the undo
steps in between into one named step. Match names (`ADBE Transform Group`, `ADBE Position`,
`ADBE Gaussian Blur 2`, `ADBE Vector Shape - Rect`…) come from a table in `matchnames.rs`; effect
parameters are `<effect match name>-0001…`. `File` reads are limited to the project's folder, and
writes and the network are refused, unless the `scripting.allowScriptsWriteFiles` setting (Allow
Scripts to Write Files and Access Network) is on. Entry points: the `script.run` command
(`Session::script`, set by the host) and `.json` command scripts, which still run as steps.

## 6. Commands, the UI seam and automation

Every action is a command: an id, a label, a menu path, a shortcut, a parameter description,
`enabled()` and `run()`. The menu bar is a tree of command ids; `kition-motion-kit` and
`bindings/headless` dispatch by the same ids, so anything Kition's agent does goes through the same
commands the kit's own editor uses.

Settings (`engine::prefs`), keyboard shortcut presets (`engine::shortcuts`) and auto-save /
crash recovery (`engine::autosave`) live in the engine too; they persist through a
`ConfigStore` the frontend provides, and auto-saves go through the store's `FileOps`. The kit's
sessions have no store: settings and presets last while the document is open, and auto-save is
refused because the host saves the document. See [preferences.md](features/preferences.md).

Renders and analyses run on background threads where the engine has threads. On wasm32 a
background task runs inline (`engine::jobs`) unless the session has an `Offload`
(`engine::offload`), which ships the serialized project, the footage it reads and the job
(`WorkerRequest`) to a second engine instance in a Web Worker and applies the worker's replies
(progress, item status, the analysed property group) on the UI thread; the kit sets none.

## 6a. Editing-app interop (timeline interchange)

File ▸ Import / Export ▸ Editing Timeline… go through the public
interchange formats editing apps read and write, not the native `.prproj` file (it has no
public specification; supporting it awaits a decision). `crates/formats/interchange` (L3, no file I/O)
maps the SDK's neutral edit timeline (`kition-media-timeline`, parsed and written by
`kition-media-interchange`, pinned at the same git revision as the other kition-base crates; pure
Rust, builds for wasm32) to compositions and back. Documents name Kition Motion as their producer
(`kition_motion_interchange::producer`). What the timeline types (picture size, transforms,
opacity, levels) is read from any kit's OpenTimelineIO document; what is another product's own in
its metadata is not:

- **Import** (`file.importTimeline {path, format?, edlFrameRate?}`): Final Cut Pro 7 XML (`xmeml`),
  FCPXML 1.9–1.11, OpenTimelineIO, CMX 3600 EDL, AAF and OMF.
  Sequences become comps (size, rate, duration, pixel aspect, start timecode, markers); video
  tracks become layers stacked by track (top track = top layer, later clips of a track above
  earlier ones); clips become footage layers with their in/out/start, speed and reverse (time
  stretch) and frame holds (Time Remap); Motion (position, scale / scale width, rotation, anchor
  point, Scale to Frame Size) and Opacity (blend mode) with keyframes, keyframe times converted
  from clip time to layer time; cross dissolves and dips become overlapping layers with opacity
  keyframes; nested sequences become precomps; audio tracks become audio-only layers with Audio
  Levels (clip volume + gain + track volume, crossfades as level keyframes); colour mattes and
  adjustment layers become solids; bins become project folders under a folder named after
  the document; media that cannot be found become placeholders with the document's metadata
  (`missing` in the result). Effects, titles/graphics and speed ramps are reported
  in `warnings`.
- **Export** (`file.exportTimeline {comp?, path, format?, prerender?, precomps?}`): one sequence
  per comp, one track per layer (bottom layer = V1), footage clips with their timing, Motion,
  Opacity and audio levels (linked audio clips for layers with sound), precomps as nested
  sequences, full-frame solids as colour mattes. Layers a timeline cannot represent (text, shapes,
  3D, effects, masks, track mattes, parenting, expressions, animated time remapping, non-uniform
  scale, blend modes the formats lack) are pre-rendered to ProRes 4444 with alpha next to the
  document (`prerender: unsupported`, the default; `all` renders every visual layer; `none` leaves
  them out with a warning) and referenced as media. The menu entry reads "Editing Timeline…"
  (no other product's name in the editor), and the file written is Final Cut Pro XML
  (`.xml`), which editing apps import. FCPXML, OTIO, EDL, AAF and OMF are the other formats.

AAF and OMF (the SDK's structured-storage and Bento readers/writers) import and export too;
media embedded in them is not extracted, and the AAF writer keeps neither speed nor nesting.

## 7. Performance of everyday operations

`engine::perf::ops_bench` measures the operations people do all day on a large generated
project (`engine::perf::large_project`: 200 comps, 5,000 layers in the main comp plus 10 in each
other comp, 300 footage items — 100 image sequences of 240 frames, 100 movies, 100 stills — a
20-deep precomp chain, expressions on every 4th layer, Gaussian Blur on every 6th, parenting).
It measures the engine only.

What keeps it fast:

- **Lazy open.** A project file carries its footage metadata, so File ▸ Open is read + parse +
  swap. Nothing is decoded until a frame needs it, expressions compile on first evaluation
  (cached by text), and a font's file is read when a text needs it. The footage files can be checked
  afterwards in the background (`footage.check`, a "Checking footage" job): missing items are
  flagged, items saved without metadata are probed, and the project is not marked modified.
  `Session::check_footage_on_open` starts it after every open; the kit leaves that off, and agents
  run `footage.check {wait:true}`.
- **No deep copies.** `Session::active_comp_arc` and `Project::comp_arc` hand out `Arc<Comp>`
  snapshots instead of clones of a comp's layers.
- **Standalone undo is a pointer swap.** History stores `Arc<Project>` snapshots and comps are `Arc`s, so
  undo and redo of any edit are constant time. An edit copies the comps it changes (a one-layer
  edit in a 5,000-layer comp copies that comp: ~8 ms). An edit that changes nothing (a value
  set to what it already was) records no step: `Project::same_content` compares the comps the
  edit left shared by pointer, so the check costs about as much as the copy.
- **Modified follows undo.** The session keeps the snapshot it last opened or saved
  (`Session::saved_project`); the project is unmodified whenever the current snapshot is that
  one, so undoing (or jumping back in the history, or rolling back a batch) to the saved state
  clears the modified mark. Comment threads are beside the project: one that is written, or that an
  undo, a draft or a restored version brings back, is something to save until the next save
  (`Session::comments_unsaved`).

Numbers (Apple Silicon, 14 cores, release build, best of 3–20 runs; the machine was shared with
other builds, load average 150–220, so treat them as orders of magnitude). "Before" is the
commit before these optimizations, with the same benchmark code:

| Operation | Before | After |
|---|---|---|
| File ▸ Open (125 MB pretty JSON; parse is ~95% of it) | 1,049 ms | 269–733 ms |
| Save (pretty JSON, 125 MB) | 845 ms | 275–359 ms |
| Small edit (one property) / undo + redo | 14.7 ms / 0.01 ms | 8.4–19.7 ms / 0.01 ms |
| Large edit (switch on 5,000 layers) / undo / redo | 62 / 0.03 / 0.01 ms | 18–57 / 0.02 / 0.01 ms |
| First rendered frame of the 5,000-layer comp at ¼ (viewer thread) | 5.7 s | 2.7–3.6 s (unchanged code; load) |

Left for later: per-layer
structural sharing (so a one-layer edit doesn't copy its comp), a binary or compact project format (pretty
JSON parsing is now the bulk of open), and rendering 5,000-layer comps faster.

## Fonts

A text gets its face from two sources: a font the host lends, such as one installed on the computer (engine contract
E9b), and the kit's own fonts. A lent font comes before one of the same name the kit has, and draws only the text that
names it: a frame does not depend on the projects opened before it. The engine looks for no font itself.

The kit has twelve font files of kition-resources: five Inter, JetBrains Mono, Noto Serif, Smiley Sans, two Screen Sans SC,
Droid Sans Fallback and NanumGothic. The page's engine and `kition-motion` hold none of them: they are files
`resources.lock.json` lists, read when a project needs them (E9c), so both draw a project alike.

- `text::shipped` describes each file (names, style, weight, characters), written by kition-base's `catalogue` example and
  held to the files by its tests. From that a face is there before its file is: `resolve` and `fallback_for` find it as
  they would the font itself, and ask for nothing. It keeps its id when the file comes.
- What needs the file (shaping, metrics, an outline) notes it as wanted; `package_resources()` of the kit answers what was noted.
  When fonts came, `fonts::revision` moves: layouts, layer pictures and frames drawn before are made again.
- Before the first frame, and once after each change, the project's text is looked through (`font_needs::want_fonts`:
  every Source Text and its keyframes, the words of its expressions, the text a nesting layer's Controls set), and its PDF
  footage for the fonts standing in for those it names and does not hold. So a frame is not drawn twice, and playing or
  exporting a composition finds its fonts here and asks for none.
- A command that measures text to place it (`video.scene`, `video.storyboard`, `video.montage`, a batch that makes text and
  then animates it) says so before it runs (`command_fonts`): what it writes into the project is measured with the fonts themselves.
- Until a file came, a text takes its room and draws nothing: no box flashes up. A file that cannot be read leaves its
  text to the next font that would do.

## Live co-editing

A host opens the saved project together with its KDM snapshot, then starts ordered editing at the checkpoint sequence. Motion uses the SDK document macro for the Wasm live members and its own session bridge for ordered imports. The SDK announces `live-editing` when the open engine and host support it. A matching file and snapshot keep their version and bytes. A late editor can immediately submit against that checkpoint.

The headless `kition-motion` serves the same live members (`model.liveStart`, `model.liveExport`, `model.liveReceive`, `model.liveAccept`, listed in `kit.json` `headless.features`), so a host that archives a session replays its ordered changes onto the last saved snapshot and saves the project.

**Comments.** People discuss the project in comment threads (`comment.list`, `add`, `reply`, `edit`, `resolve`, `move`, `delete`; `kdm_model::comments`, the shared `CommentThread` and `Comment` objects beside the project, so a `.kmotion` keeps them; a file read again after another program changed it brings its threads with the rest of it). The commands are kition-base's shared ones (`kition_kit::comments`); Motion gives their anchor (`MotionAnchors`) and says where each thread is now. A thread is anchored to layers of one composition (by their object ids; the pin sits on the first layer's box at the current time, so it follows the layer, also while the time is outside the layer's in and out points), to a point of a composition, or to a moment of a composition alone (`page` and `time`, no point), and to a time of it (`anchor.time`, Motion's own key: the frame the comment is about). Comments are not part of undo: each write is one transaction of the caller's principal with a `system` origin (`MotionSession::write_comments`), never a step of anyone's undo stack, so Undo and Redo, and the engine's count of KDM state steps per history entry, take back project changes only. A comment is written as its caller; only its author changes its text. Deleting and moving follow the one permission rule by the person's role (KitCommon CM-C12; the editor sets it, `setCommentRole`): one who may edit deletes and moves any comment or thread, one who may only comment only their own comments and a thread whose every comment is theirs, one who may only view changes nothing (`read-only`). `comment.add`, `comment.reply` and `comment.edit` keep the people the text mentions (`mentions`, `kdm.CommentMentions`, CM-C13), checked against the body; `comment.list` gives them back. The editor (`CommentPins.tsx`) marks every thread at its time on the time ruler and a thread on layers on their rows too; the viewer's pin shows only while the current time is within half a second of the thread's (or while it is the selected thread), and a resolved thread has no mark unless it is selected. A press on a mark shows the thread beside it (`markers: 'kit'`), selects it and goes to its time; selecting it in the panel opens its composition at its time and draws its marks stronger. New Comment goes on what the person points at: the selected layers at the current time (the viewer's and a row's right-click menus, the panel's New, Cmd/Ctrl+Alt+M), a point of the picture (the viewer's New Comment Here), or a moment (the ruler's right-click menu, at the time pressed); with nothing selected the field opens saying to click the picture and its Send stays disabled until a press in the picture gives the thread that point or a chosen layer gives it the layer (Escape cancels); a thread is never put where the person did not point. While the comment is written its place stays marked: the layers outlined and their rows framed, the point as a dashed pin, the time on the ruler. In a read-only project a press on the picture selects the layer under it, so a person who may only comment points at layers as an editor does; a thread's commands hold `thread:<id>` with the comment permission (a new thread takes none), so a person who may only comment comments on a read-only project. A marker's comment is the marker's own text, not a review comment.

| Edit | Lease and lifetime |
|---|---|
| Transform, resize, effects, masks, text styling, timing and layer name | The layer's durable object ID in its composition, for the command, edit field or gesture. A layer also holds its property container. |
| Editing keyframes | The durable property node resolved from the layer and property path or UID. The property has an object scope in both the layer and composition so either container can protect its contents. Separate properties can be keyed at the same time. |
| Layer creation, layer order or parenting | The composition order. Deletion and reordering also lease the existing target layers. Layer creation has a fresh identity. |
| Parent layers, precompositions and project folders | Descendant scopes join the container's request. A project item uses its containing folder or the project root. Moving an item takes the old and new orders. |
| Typing and personal navigation | Characters use positional KDM text. Typing, the playhead, view and selection use no object lease. |
| Comments | A thread's reply, resolve, move or delete, and an edit or delete of one of its comments, holds `thread:<id>` with the comment permission; a new thread takes no lease. Comments never take the project's leases. |

The scopes come from a trial run (`MotionDocument::lease_scopes`, the page's `leaseScopes`): the engine runs the command on a scratch copy of the session (in the agent's call context for an agent's call) and compares the project before and after, object by object, by the KDM state's object ids; the table above is what that comparison names. A call in the form the tools list (an agent's, a host's through the tools: `lease_scopes_as`) is tried as the engine's commands it stands for, as the call itself runs; a read, and a call the kit refuses, need no lease. A changed layer also names what hangs on it as the person sees it (its child layers, a precomposition's source composition and its layers); a property or keyframe edit names only the nodes it changed, so two people change different properties of one layer at once. A trial that changes nothing of the project needs no lease; one whose call fails tells nothing, and the edit is refused like any edit whose scopes cannot be told. A comment command is not tried: the engine answers its thread, `"thread:<id>"`, as the page finds it (`threadScope`). The project's own commands (import, the Render Queue, footage and graphic preset items, a montage) take the project's scope without a trial. Pointer gestures and focused fields hold the layers under them from the press (the collaboration scene), as before.

The wire strings are JSON. A container uses `{"type":"page","page":"<container>"}`. An object uses `{"type":"object","page":"<container>","id":"<object>"}`. Commands acquiring several scopes run after all are granted. Refusal releases any provisional grants and reports the holder. A grant held through a gesture or a focused field is confirmed before the command that ends it writes: when the host's list no longer has it (it lapsed while the connection was down) it is asked for again, and a refusal writes nothing and says who holds it, or that the other editors cannot be reached. Commands on the project itself (import, the Render Queue, footage and graphic preset items, a montage) take the project's scope `{"type":"page","page":"project"}`. A writing command whose scopes cannot be told (no composition, no selection, no named item) is refused with a notice rather than run without a lease. Personal undo runs through the live KDM state, including for one command changing several layers; an undo or a redo it refuses a part of puts back what went and says why (`Session::history_step`).

The editor sends durable selections and Unicode text positions in presence. The SDK collaboration overlay places peer and history marks using Motion's layer bounds, animated text layout and visible rows. Rendering and file export read only project content. Remote delivery preserves the local editing session. Removing the active canvas text layer clears its selection and preedit and displays a notice.

## The person's view

The composition shown, the viewer's camera and the current time are the person's, kept by the host per person and device (Kit UI protocol section 7n, `web/src/viewState.ts`), never in the file or the KDM state: `{ "v": 1, "page": "comp:<item id>", "camera": { "x", "y", "zoom" }, "time": <seconds> }`. It is written a second after the view stops changing, at once when another composition shows, when the page goes away and after each save; it is read when the project opens, before the camera and the time are put back, and a kept composition that is gone leaves the first one at its own fitted view. A host without view states keeps nothing.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-17 | major | First public version |
