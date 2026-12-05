---
title: "Keep screenshot references machine-independent and out of the workspace tests"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, testing, ci]
---
# Keep screenshot references machine-independent and out of the workspace tests

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S4-2 and S4-8, at `542da996`). The app crate's pixel-exact screenshot tests run in every `cargo test --workspace`, so in `just fullcycle` and CI, although `docs/development.md` says the visual tests are skipped there. And the references contain text set in Menlo, a system font, so a macOS update can change them. Both make the visual tests fail without a code change, which invites loosened tolerances that hide real regressions.

## Problem

- S4-2: `crates/torchsnap-app/src/windows/{launcher,settings,update,welcome,console}/mod.rs` declare `#[cfg(test)] mod screenshots;` with no feature; the comparisons use `Tolerance::EXACT` (for example `launcher/screenshots.rs`, around lines 192 and 212-262). Only torchsnap-ui gates its visual tests behind `visual-tests` (`crates/torchsnap-ui/Cargo.toml`, around lines 19-22). `docs/development.md` (around lines 303-317) says `cargo test --workspace` skips them and fullcycle does not run them; `just/rewrite.just` (around lines 65-67) says they stay out of fullcycle until the references hold on a second machine. `test_support/screenshot.rs` (around lines 25-28) says antialiasing differs between macOS versions and GPUs. CI runs `just fullcycle` on macos-latest.
- S4-8: `crates/torchsnap-ui/src/assets.rs` (around line 37) sets `MONO_FONT_FAMILY = "Menlo"`, looked up by name; only Inter is embedded. Theme mono text (`theme/mod.rs` around line 95), Markdown code (`markdown/view.rs` around line 280), console rows and key caps render through it.

Both read in the code; whether a second Mac or a macOS update really changes pixels is a hypothesis (2026-11-17).

## Impact

The first CI run, or the suite on another Mac or after a point update, can fail every affected image. The usual reaction is `TORCHSNAP_UPDATE_REFERENCES=1` or a wider tolerance, which also hides real regressions in the same PNGs.

## Suggested fix

- Gate the app's screenshot modules behind a `visual-tests` feature of torchsnap-app and run them from `just test-visual`, so the docs become true.
- Embed a licence-checked monospace face (CLAUDE.md dependency rule) so references depend only on embedded fonts and GPUI's rasteriser; failing that, a small documented tolerance for mono-text images only.
- Decide the cross-machine tolerance with data: run the suite on a second Mac and compare.

## Test

`cargo test --workspace -- --list` lists no screenshot tests; `just test-visual` still runs them; a run on a second machine passes.

## Decisions

- 2026-11-17, Jakob (asqr 01M7MW23TDSZK6C3JAMVJR3XS7): embed a licence-checked monospace font, like Inter, so the references depend only on embedded fonts; before choosing, show Jakob rendered variants (for example JetBrains Mono, IBM Plex Mono, Geist Mono) in asqr.

## Relations

- Relates to: [Run the end-to-end control tests and visual tests in a required gate](01M7MPMVC996MQC4XAK63K65WZ-run-the-end-to-end-control-tests-and-visual-tests-in-a-required-gate.md), the gate these tests belong in
