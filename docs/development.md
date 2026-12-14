# Development

## Repository layout

| Path | Contents |
|---|---|
| `crates/` | The engine (Rust), in groups: `engine/` (the project model, keyframes, paths, effects, expressions, scripting, plug-ins, 3D models, tracking, segmentation, the session builder `host` and the command layer `engine`), `formats/` (export, interchange, Lottie, PDF, PSD, SVG), `media/` (footage, image sequences and frame caching using Kition SDK media crates), `render/` (raster and the compositor), `support/` (`color`, `geom`, `text`) and `kdm/` (`kdm-model`). The bundled script panel is in `crates/engine/engine/extensions/`, next to the sample scripts in `crates/engine/engine/scripts/` |
| `bindings/` | `wasm`: `kition-motion-kit`, the engine behind Kition's `KitDocument` contract, compiled to WebAssembly for the editor; `headless`: `kition-motion`, the headless kit executable for Kition's agent |
| `web/` | The kit's editor (React, on kition-sdk's `@kition/sdk/editor`); `web/dev.html` is a host for development |
| `kit.json` | The kit manifest (KHP) |
| `agent/` | The agent guide (`guide.md`) and checks |
| `conformance/` | The agent conformance fixtures (`.kmotion` projects) that cases and tests refer to |
| `features.yaml`, `cases/` | The feature catalogue and its cases ([quality.md](quality.md)) |
| `docs/` | These documents: the entry documents, `features/` (one document per feature) and `parity/` (the comparison with After Effects) |
| `assets/` | The bundled Latin fonts (`assets/fonts/`) and the README's pictures (`assets/readme/`), each with its `.attribution` sidecar |
| `examples/` | `plugins/posterize-bands`: a complete WebAssembly effect plug-in ([plugins.md](features/plugins.md)) |
| `tools/` | `tools/xtask` (`cargo xtask layers`, `assets`, `wasm`, `version`, `ci` and `eval`) |

Three rules must never be broken and override everything else:
[Never crash](architecture.md#never-crash), [Assets](#assets) and
[Other vendors' products and code](#other-vendors-products-and-code).

## Build and test

```sh
cargo test --workspace                                    # everything
cargo build --release -p kition-motion                    # the headless kit executable
cd web && pnpm install && pnpm engine && pnpm test:flow   # the editor
cargo xtask ci                                            # fmt, clippy -D warnings, tests, layers, assets, wasm
```

The full checks (clippy, `cargo test --workspace`, `cargo xtask ci` and every `test:*` script of
`web/`) run on GitHub in the kit's CI run: `.github/workflows/ci.yml` calls Kition's reusable kit
CI on every push to a `ci/**` branch and every pull request. On a maintainer's machine run only the
fast checks (`cargo fmt --all -- --check`, `cargo check -p <touched crates> --all-targets`, the
wasm `cargo check`, `pnpm typecheck`); a change is done when the CI run of HEAD is green and HEAD
is on `origin/main`.

`pnpm engine` builds the engine into `web/public/engine/`. The native and WebAssembly engines embed Chinese display and body fonts from the sibling kition-fonts checkout or the directory selected by `KITION_FONTS_DIR`.
`features.yaml` and its cases under `cases/` are the feature catalogue ([quality.md](quality.md)),
and [writing-format.md](writing-format.md) lists every command.

### What the tests cover

- **Engine commands** (`crates/engine/engine/src/tests*.rs`): every command family, including undo and
  redo, and that every menu entry resolves to a registered command.
- **Rendering** (`crates/render/render`): pixel checks on small compositions, for blend modes, masks,
  mattes, time remapping, 3D projection, lighting and shadows. Fast paths (the layer cache, the
  affine compositor, blurs, motion blur accumulation) are checked against their reference
  implementations.
- **Effects** (`crates/engine/effects`): each effect has a determinism test and at least one behaviour
  test (identity at neutral settings, known pixel results, or simulations giving the same frame
  whether you seek straight to it or play up to it). A registry-wide test checks that effects
  which read the clock are declared time-dependent. `crates/engine/effects/tests/sim_expected.rs` pins
  exact pixel hashes of the simulation effects (CC Rainfall … Card Wipe) at several settings,
  times, bit depths and resolutions, so any change to their output fails (re-pin with `SIM_EXPECTED_PRINT=1` after an intended change; pinned for aarch64 macOS,
  with the hashes another macOS release's libm gives for unchanged code in `LIBM_VARIANTS`).
- **Export** (`crates/formats/export/tests`): every format is encoded and decoded back, checking frame
  count, size and pixels. When `ffmpeg`/`ffprobe` are installed they are used as an outside
  check; they are never linked or shipped.
- **SDK** (`bindings/wasm/tests`): `kition_kit::testing::check_contract` and the
  `KitDocument` round trip against a `.kmotion` fixture.
- **Headless kit** (`bindings/headless`): builds against `kition-headless` on the Kit Protocol.
- **Editor** (`web/tests`): `pnpm test:flow` and `pnpm test:modes` drive the kit's editor through
  the development host in Chromium and WebKit (Playwright).

### The editor's dependencies

By default the editor's dependencies come from npm: `pnpm install` in `web/` installs kition-sdk's
`@kition/sdk` and Kition Tessera's `@kition/tessera` at the versions the committed
`web/pnpm-lock.yaml` pins, so no other checkout is needed. To develop against local checkouts
instead, build the two packages (`pnpm build` in kition-sdk's `packages/sdk` and kition-tessera's
`packages/tessera`: their exports are the built `dist/`), then run `KITION_LINK=1 pnpm install` in
`web/`: `web/.pnpmfile.cjs` then links `@kition/sdk` from a kition-sdk checkout and
`@kition/tessera` from a kition-tessera checkout, by default `../kition-sdk` and `../kition-tessera`
beside this repository (`KITION_SDK` and `KITION_TESSERA` name others). A package whose folder is
not there stays on npm. The linked install rewrites `web/pnpm-lock.yaml`; a lockfile changed that
way must not be committed.

### Benchmarks

`crates/engine/engine/src/perf.rs` (`engine::perf::ops_bench`) measures everyday operations on a large
generated project; see [architecture.md §7](architecture.md).

### Rewrite the committed projects

Every committed `.kmotion` is written by the kit's own code, so a change to what a project file
holds is followed by writing them again (from the repository root). Set `KITION_REPRODUCIBLE_IDS` (a
number, the seed; for example `KITION_REPRODUCIBLE_IDS=1794182400`) for each command: the writers
then count the document id, actors and object ids from it, and two runs write the same bytes:

1. `KITION_WRITE_CONFORMANCE=1 cargo test -p kition-motion-kit conformance`: the conformance
   projects, their expected previews and `agent/checks.json` (`conformance/`);
2. `cargo run -p kition-motion-kit --example inputs -- .`: the case inputs
   (`cases/*/*/input/*.kmotion`);
3. `cargo run -p kition-motion-kit --example sample -- web/public/sample/Sample.kmotion`: the
   editor's sample (the native twin of `web/scripts/sample.mjs`, which writes the same project
   from a WebAssembly build).

`bindings/wasm/tests/inputs.rs` checks that the case inputs and the sample are what their writers
write; `crates/kdm/kdm-model/src/container_tests.rs` that every committed file reads and writes
back through the shared container.

## Run the headless kit for an agent

`kition-motion` (`bindings/headless`) serves one project at a time over the Kit Protocol.
`kition mcp`, a command of `kition` (the Kition SDK's command line, `npm install -g @kition/cli`),
serves it as MCP tools (`motion_inspect`, `motion_run`, `motion_check`, ...) on a folder of projects,
for any MCP client. `--kit` names a build of your own instead of the kit store's; it finds `kit.json`
above the executable:

```sh
cargo build --release -p kition-motion   # target/release/kition-motion
kition mcp --workspace <folder> --kit target/release/kition-motion
```

How an agent uses the tools is in [agent/guide.md](../agent/guide.md); kition-sdk's
[agent guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/agent.md) covers the server.

## Take the README pictures

[`web/scripts/readme-shots.mjs`](../web/scripts/readme-shots.mjs) takes the README's editor pictures
(`assets/readme/hero.png`, `see-1.png` … `see-4.png`) with kition-sdk's shared runner
(`tools/readme-shots/`). It opens the showcase sample `motion/lumen-studio-logo-reveal` in the
development host (`web/dev.html`) at 1440 × 900, device scale 2, in Classic mode, the light theme
and English, and works the editor as a person would: the time ruler, the timeline's layers, the
ribbon's menus and Export. It needs the engine built in `web/public/` (`pnpm engine`), and
kition-sdk and kition-showcase checkouts beside this repository (or `KITION_SDK` and
`KITION_SHOWCASE` naming them):

```sh
cd web
node scripts/readme-shots.mjs            # every picture
node scripts/readme-shots.mjs see-2      # only the named ones
```

Run it with no HTTP proxy set; `CHROME` may name a Chrome or Chromium executable to use instead of
Playwright's. When `pngquant` is installed the script shrinks each picture with
`pngquant --quality 70-90`; a README picture is at most 400 KB. `made-1.png` … `made-4.png` are
copies of showcase samples' `thumb.png` (ringed-planet-3d-title, neon-sign-flicker,
solar-output-bar-chart, festival-ticket-card-flip). Every picture has its `.attribution` sidecar
and a row in [attribution.md](attribution.md) (`cargo xtask assets` checks both).

## Publish

The kit is published on npm as `@kition/motion` (the editor package: the `motion-ui/` folder
with the editor and the engine) and `@kition/motion-<platform>` (`kit.json` and the headless
`kition-motion` executable, for darwin-arm64, darwin-x64, linux-arm64, linux-x64 and win32-x64).
They are built on GitHub, never on a developer machine: the Package workflow
(`.github/workflows/package.yml`, which calls Kition's reusable `kit-package.yml`) builds the
commit it is started on, with `gh workflow run package.yml -R KitionAI/kition-motion`, and publishes
the packages npm lacks for the `version` in `kit.json`. A version is published once: bump `version`
in `kit.json` to publish a change. Releasing is the owner's step: only the owner bumps the version
and starts the Package workflow; a change is done when it is green on `main`.

## Assets

No Adobe artwork, and every asset licensed and attributed. This rule has no exceptions.

**What counts as an asset:** any image, icon, cursor, logo, illustration, screenshot, font, colour
LUT, preset, template, sound, music, video, 3D model, or other non-code media. This covers files in
the repository, bytes embedded in code (`include_bytes!`, base64, data URIs), and data hard-coded to
reproduce an image (for example, point lists traced from someone else's icon).

1. **No Adobe iconography, images or other Adobe assets**, in any form:
   - no icons, cursors, logos, splash screens, UI artwork or screenshots from any Adobe product;
   - no Adobe fonts, LUTs, presets, templates, sound effects, stock media or sample projects;
   - no traced, redrawn, recoloured or "inspired-by" copies of Adobe icons. Icons may follow generic
     conventions (a play triangle, a razor blade, a stopwatch), but each is drawn from scratch
     without reference to Adobe's artwork.
2. **Every asset is open**: open-source licensed (MIT, Apache-2.0, BSD, ISC, zlib, SIL OFL…), public
   domain / CC0, or Creative Commons (CC BY or CC BY-SA; no NC or ND licenses), **or** created by a
   contributor who owns it and licenses it to the project under the project license (Apache-2.0).
   If the license is unknown or unclear, the asset does not go in.
3. **Every asset has an attribution sidecar.** Next to each asset file `X`, add `X.attribution`:
   ```text
   asset:        <file name>
   title:        <what it is>
   author:       <creator / copyright holder>
   source:       <URL, or "original work" for contributor-made assets>
   license:      <SPDX id or license name>
   license-file: <path to the license text, if the license requires shipping it>
   added:        <YYYY-MM-DD> by <contributor>
   notes:        <how it was made or modified; for screenshots, what is shown>
   ```
   Then add a row for the asset, with its path in backticks, to [attribution.md](attribution.md).
   `cargo xtask assets` (part of `cargo xtask ci`) fails if an asset lacks a sidecar or a row.
4. **Screenshots** show only this kit (or other open projects), with media we generated or media
   that is itself openly licensed. Screenshots of Adobe products are never committed.
5. **Code-drawn assets** (procedural demo media, generators) are original work under the project
   license and are listed in [attribution.md](attribution.md).
6. **When in doubt, leave it out**, and draw or generate it yourself. Third-party marks (Adobe,
   GitHub and other logos) stay out: draw a generic icon instead.

In this kit the code-drawn assets are the procedural demo content in
`crates/engine/engine/src/demo.rs` and the generators in `crates/engine/effects`.

## Other vendors' products and code

- Nothing is read, disassembled or copied from Adobe's or any other vendor's product.
- No GPL, LGPL or AGPL code is copied (FFmpeg, x264, x265, LAME, MLT, Kdenlive, Shotcut, Olive,
  Natron, Blender, Glaxnimate, Synfig, Friction, frei0r, G'MIC…).
- Adobe's expression and scripting implementations, `.ffx` presets and effect plug-ins are never
  read or copied; the public expression and scripting references describe behaviour only.
- Codecs and formats are implemented from public specifications (ITU-T/ISO/IEC standards, IETF
  RFCs, the VP9 and AV1 bitstream specifications, SMPTE documents, published container
  specifications). The source of reference or third-party decoders and encoders is not read while a
  format is implemented, even when it is permissively licensed (libvpx, libopus, libaom, dav1d,
  openh264…): specification text and conformance vectors only. The crate README records the
  specification edition used.
- ffmpeg and ffprobe are used only as external test oracles and fixture generators. They are never
  linked, bundled or shipped.
- Dependencies use permissive licenses: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, CC0, BSL-1.0, or
  MPL-2.0 used unmodified.
