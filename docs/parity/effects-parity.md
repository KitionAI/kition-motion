# Effects parity

> **Last reviewed:** 2026-11-17 · **Last updated:** 2026-11-17 · **Target:** Adobe After Effects

Effects are the deepest single area of After Effects. This page separates the questions
that a single "306 of 306" hides: does each effect exist, does it look like After Effects', and
does the preset library exist. The per-effect catalogue is the generated
[effects.md](../features/effects.md); the overall numbers are in [target-app-parity.md](target-app-parity.md).

## Summary

| Question | Value | Kind |
|---|---|---|
| Effects present | **306** registered, 3,014 parameters; all of After Effects' effects by name plus Obsolete and our own | Measured: registry, [effects.md](../features/effects.md) |
| Parameter names, order, popups, units, defaults | aligned | Agent-checked against After Effects' documentation, not against a live dump |
| 32-bit float, no clamping | 306 | Measured: registry flags |
| **Rendered output matches After Effects** | **unmeasured** | No effect is compared with an After Effects render yet. `kition_motion_effects::fidelity::compare_frames` exists for such a corpus; simulation effects are pinned by expected hashes of our own output |
| Animation presets | **8** original text-animator presets; After Effects ships a large `.ffx` preset library | Measured: `crates/engine/engine/presets/text_animators.json` |
| 26.x additions | Curl Noise (26.3) present; effect colour labels and the rebuilt Effect Controls (26.5) missing | Release notes |

**Breadth ≈ 85%** (presets weigh in; the effects themselves are ≈ 100%). **Ready ≈ 40%**: until a
corpus compares renders, each effect is assumed to differ somewhere, and users keep confirming it.

## By category (from [effects.md](../features/effects.md))

| Category | Effects | Known differences or bugs |
|---|---:|---|
| 3D Channel | 8 | Cryptomatte selection; multi-layer EXRs decoded twice |
| Audio | 13 | Applied in the mixdown |
| Blur & Sharpen | 16 | Gaussian Blur interaction and output not yet compared |
| Channel | 13 | — |
| Color Correction | 40 | Apply Color LUT; 32-bpc blending differences affect looks; ACES 2.0 / OCIO 2.5 (26.5) |
| Distort | 39 | Mesh Warp; CC Power Pin Unstretch (community fix pending); Liquify has no viewer brush |
| Expression Controls | 9 | — |
| Generate | 26 | Fractal's Reset doesn't work; Write-on drops marks when animated (fix pending) |
| Immersive Video | 12 | — |
| Keying | 12 | Key Cleaner approximated; wire-removal Frame Offset (fix pending) |
| Matte | 6 | Mocha shape reads our documented JSON, not Mocha's format |
| Noise & Grain | 13 | Curl Noise |
| Obsolete | 9 | — |
| Paint | 1 | Tablet pressure not read |
| Perspective | 10 | Chromatic Aberrations pan/tilt crash |
| Simulation | 18 | Particle Playground lacks Particle Exploder, text particles, ephemeral mapper; CC Particle World camera fixed |
| Stylize | 25 | Motion Tile output size |
| Text | 2 | — |
| Time | 8 | Pixel Motion Blur averages frames, ignores Vector Detail (fix pending) |
| Transition | 17 | — |
| Utility | 9 | — |

Third-party bundles in After Effects (Cineware, Mocha AE) are out of scope; Keylight is
implemented under a generic name ("Key Light").

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-17 | major | First public version |
