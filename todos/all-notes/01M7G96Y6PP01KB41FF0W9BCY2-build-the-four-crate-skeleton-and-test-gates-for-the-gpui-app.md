---
title: "Build the four-crate skeleton and test gates for the GPUI app"
kind: feature
component: project
origin: discussion
tags: [gpui-rewrite, testing]
---
# Build the four-crate skeleton and test gates for the GPUI app

First and critical step of the GPUI rewrite. The experiment crate `crates/torchsnap-gpui` (launcher only, 99 tests) is reshaped into the four-crate workspace of the architecture, with gates, lints, test helpers and an architecture test, so every later package edits only files it owns. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo. Code lands on branch `gpui-rewrite` (worktree `/Users/jakob/Development/github/jakobwesthoff/torchsnap-rewrite`).

State at 2026-11-15 20:00: an Opus agent was building F1 on branch `rw-f1` (worktree `torchsnap-rw-f1`, started 19:56 from 08644bdb) and a probe agent PB2b on `rw-pb2b`. Check those branches and `LOG/plans/status.md` before starting, since nothing records partial progress here.

## Scope

Packages of PKG section 4 (ids as there), with the review ledger's fixes:

- F0 (gates, ADR 0073 first part) is folded into F1, because the GPUI pin stays at `faf8f0b6` and no pin probe (PB1) is needed. Gates live in `just/rewrite.just` (ledger name; PKG still says `just/workspace.just`): fmt-check, lint including the colour-literal `rg` step (ARCH 4.3), check, test, hung into `fullcycle` with optional `import?` lines so a missing file does not break `just`. `just start-gpui` runs the new binary; the old `just start` stays until the cutover. `.gitattributes` gets `CHANGELOG.md merge=union`.
- F1 crate skeleton (ARCH section 3, 4, 5.8): root workspace with `torchsnap-core` (joins the root, drops its workspace key), `torchsnap-platform`, `torchsnap-ui`, `torchsnap-app`; `src-tauri` becomes `members = ["."]` with core as path dep and its own lockfile; root excludes `src-tauri` and `gadgets`. The experiment crate moves into them (theme, test support, gallery, a11y into `torchsnap-ui`; launcher into `windows/launcher/` with `Backend` renamed `LauncherPort`; `native.rs`, hotkey registry into `torchsnap-platform` with the macOS `NativeWindow` and `Hotkeys`). Every file of ARCH section 3 exists as an empty module with MPL header, empty `stories()`, `bindings()`, `init()`, the trait signatures of ARCH 5 and D11 (Platform traits of ARCH 5.8 with per-trait fake and unsupported files), `Platform::fake/macos`, the complete start order in `main.rs` as calls to named no-op owner functions, the `registry::open(OpenRequest)` stub. All named dependencies are declared up front in one lock resolve; no later package commits a lockfile. Binary `torchsnap`. The `order-out` hide mode and its environment switch are deleted. THIRD-PARTY-NOTICES is created. Merge probe 48715292 as the harness seed.
- F2a theme tokens and UI test support: the full `Theme` of ARCH 7.8 (every token of `packages/gadget-sdk/theme.css`, light and dark, plus error, warning, selection, focus ring, scrim, log levels), metrics, fonts, `reduce_motion`, `Theme::sync` and `Theme::force` under test-support, a test that compares each token with `theme.css`; the layout probe as `test_support`; `a11y` helpers; empty gallery registry and `examples/gallery.rs`.
- F9b visual tests: `just test-visual` over gallery stories in light and dark with tracked references, built on the headless harness of `LOG/plans/rw-probe-screenshots.md` (HeadlessAppContext, gpui_apple text system, headless Metal renderer, byte-identical over five runs; `VisualTestAppContext` panics under `cargo test` and is not used). Rules from that probe: open at max height, 2x only, Metal required so no Linux CI gate, exact tolerance first.
- Lints (clippy disallowed methods and types, a `cargo metadata` dependency-direction test `tests/architecture.rs`, direct versus transitive bans: only gpui*, tauri*, torchsnap-* are banned transitively, objc2 only direct for ui and app) with a planted violation per rule proving each fails. First check that clippy reads a `clippy.toml` next to each manifest when run from the root.
- `tools/tests/test_host_crate_types.py` fails on the branch base (it expects one lib target in the `src-tauri` metadata); adapt it to the new layout (ADR 0070 rlib rule per crate).
- Remaining probes, results go to `LOG/plans/probe-<name>.md`: PB2b (keyed state across frames, tokio watch and broadcast awaited from a GPUI foreground task; gates F3a and F6), PB3 key window in an Accessory app (Cmd+W, Cmd+Q, IME, traffic lights, close veto; feeds the shell), PB4 recorder key capture (NSEvent monitor, `intercept_keystrokes`, hotkey pause; feeds key capture), PB5 list at 10,000 rows (feeds scrolling and logging design), PB6 tray right-click check (person). PB3 to PB6 need keystrokes or a person and do not gate packages: the person-deferred checks are collected in `LOG/for-jakob.md`.
- ADR 0073 "Build the UI in GPUI and split the host into four crates without Tauri" (supersedes 0004 and 0070, amends 0006, 0011, 0069; DOCS section 1). Doc note `crate-layout`.

## Done when

- The 99 launcher tests pass in their new homes, core's tests pass, the architecture test passes and fails on each planted violation.
- `just fullcycle` is green including the old Tauri and frontend gates (they keep working until the cutover) and the new GPUI gates; `cargo metadata` and `src-tauri` builds are verified.
- The binary runs the launcher as before (one app run by the lead).
- Doc note and ADR 0073 delivered with the branch.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
