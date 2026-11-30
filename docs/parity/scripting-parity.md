# Expressions and scripting parity

> **Last reviewed:** 2026-11-17 · **Last updated:** 2026-11-17 · **Target:** Adobe After Effects

Expressions and ExtendScript are how After Effects work is automated and how much of it is
built: rigs, templates, studio pipelines. They are also what carries over from After Effects
today, while `.aep` projects can't. Architecture: [architecture.md](../architecture.md) §5 and §5a;
extension points: [plugins.md](../features/plugins.md); overall numbers:
[target-app-parity.md](target-app-parity.md).

**Breadth ≈ 93%, ready ≈ 65%** (estimated). The object models are written from Adobe's public
Expression Language Reference and Scripting Guide (behaviour only, [development.md](../development.md#other-vendors-products-and-code)) and tested with
our own scripts; no real-world script library has been run against both apps.

| Feature | After Effects | Kition Motion | Status | Evidence / gap |
|---|---|---|---|---|
| Expression language | JavaScript engine (default) and Legacy ExtendScript | JavaScript (boa) with legacy array maths (`value + [10, 0]`) | good | `crates/engine/expr` tests; no separate Legacy ExtendScript engine mode |
| Expression object model | `thisComp`, `thisLayer`, `wiggle`, `loopOut`, `valueAtTime`, `sampleImage`, `footage()`, text style API… | Same members, from the reference | good | `crates/engine/expr/src/tests.rs`; behaviour of edge cases unmeasured (G1) |
| Expression editing | Inline field, error bar, pick whip, Expression Language menu, external editors | `prop.setExpression`, the pick whip (`prop.pickWhip`), failing expressions (`expr.errors`); the kit's editor has no expression field or error bar | partial | External editor support |
| Expression performance | Cached, multi-frame | Per-thread boa contexts | unknown | No benchmark |
| Scripting object model | `app`, `Project`, items, layers, properties, keys, eases, render queue, `TextDocument`, `Shape`, markers, `File`/`Folder`, `Socket`, `app.settings` | Same classes, edits run through undoable engine commands; match names table | good | `crates/engine/script` tests (≈ 10 test files) |
| ScriptUI | Dialogs, palettes, dockable panels, resource strings, `onDraw` / ScriptUIGraphics | Same model in the engine, driven through `scriptWindow.*`; the kit's editor draws no script windows or panels | good | `crates/engine/script/src/tests_ui*.rs` |
| Scripts menu, Script Panels folder | yes | bundled scripts and panels (`file.scripts.list`); installed ones need a settings store, which the kit's sessions don't have | same | [plugins.md](../features/plugins.md) |
| Startup / Shutdown folders | yes | not run | missing | plugins.md |
| `#include`, `#target` directives | yes | a script starting with one doesn't parse | missing | plugins.md; common in real scripts |
| `.jsxbin` | yes | no | out of scope | No public specification |
| Keyboard shortcuts for scripts | yes | no | missing | plugins.md |
| Command-line rendering `aerender` | yes | none (Kition renders headlessly through `bindings/headless`) | n/a | `bindings/headless` |
| Graphics Templates scripting hooks | `addToMotionGraphicsTemplate…` | yes | good | — |
| Agent control (every command) | none | yes, through Kition's agent over the Kit Protocol | beyond | `bindings/headless`, `bindings/wasm` |
| Real-world script corpus | — | none run | gap | Run popular free scripts (the 11 sample scripts After Effects ships are a good start, run as behaviour tests, never copied) |

## Extension points

From After Effects' public documentation (the user guide's scripting pages and the Scripting
Guide):

| After Effects | Kition Motion | |
|---|---|---|
| Effect plug-ins (C/C++ SDK, `.aex` / `.plugin`) | [Effect plug-ins](../features/plugins.md#effect-plug-ins): WebAssembly modules (plug-in API v1, loaded with `effect.plugins.load`) or Rust | Different ABI: After Effects SDK plug-ins can't run |
| Scripts folder: its scripts are listed in File ▸ Scripts | `Scripts/` in the session's settings store (`file.installScript` copies a script there), listed by `file.scripts.list` with the bundled samples; the kit's sessions have no settings store, so there only the bundled scripts are listed and installing fails | Gap in the kit |
| File ▸ Scripts ▸ Run Script File… (`.jsx`, `.jsxbin`) | `.jsx` / `.js` | Gap: `.jsxbin` (an undocumented binary encoding) |
| ExtendScript preprocessor directives (`#include`, `#target`, `#targetengine`) | Not understood: a script that starts with one doesn't parse | Gap |
| `Scripts/Startup` and `Scripts/Shutdown`: run in alphabetical order when the app starts and quits | Not run | Gap |
| `Scripts/Script Panels`: listed at the bottom of the Window menu, dockable like the app's own panels, `this` is the panel | `window.scriptPanel {name}` runs a panel script with `this` as the panel and keeps the panel's controls in the engine (`scriptWindow.*`); installed panels go in `Scripts/Script Panels/` of the settings store, which the kit's sessions don't have | Gap in the kit: its editor draws no script windows or panels |
| Keyboard shortcuts for scripts (the Keyboard Shortcuts editor lists the scripts of the Scripts folder) | Shortcuts bind to commands and menu entries; the File ▸ Scripts and Window menu entries of scripts aren't offered | Gap |
| Running a script from the command line (`afterfx -r script.jsx`) | the `script.run` engine command, driven by Kition's agent through `bindings/headless` | Same purpose, other entry points |
| `app.settings` (kept in the preferences between sessions) | Kept in `script_settings.json` in the session's settings store (`script.settings.get` / `script.settings.save`); without a store, as in the kit, they last only while the document is open | Gap in the kit |
| Allow Scripts to Write Files and Access Network | The `scripting.allowScriptsWriteFiles` setting | Same |

The settings store is the engine's `ConfigStore` ([preferences.md](../features/preferences.md)); neither
`bindings/wasm` nor `bindings/headless` gives its sessions one.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-17 | major | First public version |
