---
title: "Move GPUI from the Zed repository pin to the standalone gpui 0.3.0"
kind: refactor
component: ui
horizon: next
origin: request
tags: [dependencies, migration]
---
# Move GPUI from the Zed repository pin to the standalone gpui 0.3.0

Jakob (2026-12-09) wants to leave the pin in Zed's repository (`Cargo.toml`, `[workspace.dependencies]`, around lines 44 to 51: `gpui`, `gpui_platform`, `gpui_apple`, `gpui_wgpu` at Zed revision `2ef6b6b4`) for the standalone GPUI as soon as possible. This todo holds the analysis of 2026-12-09 and the plan. It was made from a trial in a worktree on Linux: the dependencies pointed at crates.io 0.3.0, the minimum was patched to compile, and the workspace was checked, linted and tested. The trial was thrown away; nothing of it is committed. macOS code could not be compiled there and is judged by reading.

Verdict: no blocker. The one piece of real work is that window creation became asynchronous. Everything else is renames and docs. About 3 working days, 2 of them on the async change, plus half a day on the Mac.

## What changed upstream

- On 2026-12-09 GPUI moved from Zed's repository to `https://github.com/zed-industries/gpui` (Zed PR #68052). The history is kept, with new commit hashes. Our pin `2ef6b6b4` ("gpui: Count app-level action handlers in Window::is_action_available", #67831) is `24711817` there (matched by subject and date).
- `gpui` 0.3.0 and all its crates were published to crates.io on 2026-12-09. The tag `v0.3.0` is `531fd5df`. 50 commits lie between our pin and the tag, 58 up to `main` (`322df1c5`). Of those, 17 come from Zed's history (`75be8e09` to `2383c131`). The rest sets up the repository (CI, docs, release notes).
- `main` is 9 commits ahead of the tag: a headless Direct3D 11 renderer for Windows (#282), removal of `smol` (#297), docs and CI. Nothing we use.
- Crates were renamed (#284, `f775af31`): `gpui_apple` is `gpui_platform_apple`, `gpui_wgpu` is `gpui_renderer_wgpu`, `gpui_macos`, `gpui_linux`, `gpui_windows`, `gpui_web`, `gpui_ios` gain the `gpui_platform_` prefix, `gpui_d3d11` is `gpui_renderer_d3d11`, `scheduler` is `gpui_scheduler`.
- `ZED_` environment variables are now `GPUI_` (#28). We read none.
- Window creation is asynchronous (Zed #66285, `75be8e09`, after our pin): `App::open_window` and `AsyncApp::open_window` return `Task<Result<WindowHandle<V>>>`, the build closure must be `'static`, and dropping a pending task cancels the request (dropping it after completion keeps the window). A request made while the app quits fails with "app is quitting". The test contexts (`HeadlessAppContext`, `VisualTestContext`, `TestAppContext::open_window`) stay synchronous.
- Other changes that reach us only at run time: per-window glyph cache (#67917), anchored elements no longer jump when the anchor switches (#67866), macOS view display link is rebuilt when a window becomes visible (#67878), macOS ends an IME composition on mouse down (#67975), local images are limited to 128 MiB and remote ones to 32 MiB (#68008; we draw images from memory only), wgpu and naga 31.0.1 instead of a git revision of wgpu 30 (#67966).

## What is published

All Apache-2.0 on crates.io, version 0.3.0, created 2026-12-09: `gpui`, `gpui-macros`, `gpui_platform`, `gpui_platform_apple`, `gpui_platform_macos`, `gpui_platform_linux`, `gpui_platform_windows`, `gpui_platform_web`, `gpui_platform_ios`, `gpui_renderer_wgpu`, `gpui_renderer_d3d11`, `gpui_scheduler`, `gpui_shared_string`, `gpui_util`, `gpui_http_client`, `gpui_refineable`, `gpui_derive_refineable`, `gpui_sum_tree`, `gpui_bench_metrics`. `zed-font-kit` 0.3.0 (MIT OR Apache-2.0) and `zed-scap` 0.3.0 (MIT) are on crates.io too. Its `src/` is byte-identical to the font-kit revision `94b0f28` the lockfile uses today. The crates pin each other with `=0.3.0`.

Everything we use exists: `gpui`, `gpui_platform` (features `font-kit`, `test-support`), `gpui_platform_apple` (`AppleTextSystem`, feature `font-kit`), `gpui_renderer_wgpu` (`CosmicTextSystem::new_without_system_fonts`, `WgpuHeadlessRenderer`). The feature lists of `gpui`, `gpui_platform` and the Apple crate are the same as at our pin apart from the renames (`gpui` gains `windows-capture` under `screen-capture`, which we do not enable).

## Findings per group

Counts are from `cargo check --workspace --all-targets --keep-going` on Linux.

1. Dependency switch and renames (trivial, 0 compile errors after the edit). `Cargo.toml` lines 48 to 51 become `gpui = "0.3.0"`, `gpui_platform = { version = "0.3.0", features = ["font-kit"] }`, `gpui_platform_apple = { version = "0.3.0", features = ["font-kit"] }`, `gpui_renderer_wgpu = "0.3.0"`. Renames in `crates/torchsnap-ui/Cargo.toml` (lines 16, 17, 42, 46, 61, 64), `crates/torchsnap-app/Cargo.toml` (line 71) and the paths in `crates/torchsnap-ui/src/test_support/screenshot.rs` (lines 111 and 129). `cargo add gpui` works now, so the "written by hand" comment in `Cargo.toml` and `docs/development.md` ("Adding a dependency", step 2, around line 557) go.
2. Asynchronous window creation (real work, 2 compile errors). Both are in `open_spec` of `crates/torchsnap-app/src/shell/registry.rs`, the only production call of `open_window`: E0599 at line 278 (`map_err` on a `Task`) and E0373 at line 266 (the closure borrows `platform`, which `MainThreadPlatform::current()` returns at line 257; the closure must be `'static`, so it takes the platform itself on the main thread). With the open stubbed out, the workspace compiles, including `--features torchsnap-app/window-screenshot` (`Window::render_to_image` is unchanged). The trouble is not the compiler but the behaviour: `open_spec` inserts the handle into `registry(cx).open`, activates the window, counts it (`count_creation`, `count_shown`), shows panels (`show_panel`) and returns `Result<(), ShellError>` right after the call. The callers rely on that: `actions.rs` (lines 58, 87, 93), `adapters/control_host.rs` (line 325, which answers a control request, and line 210, which maps `OpenFailed`), `adapters/host_services.rs` (245, 255), `install.rs` (135), `tray.rs` (333), `update/mod.rs` (140), `welcome.rs` (71), `windows/launcher/session.rs` (134), `windows/launcher/view.rs` (1378), `windows/launcher/notice_bar.rs` (60), `windows/settings/pages/general.rs` (111). With the stub, 467 of 9386 tests fail, all through this path (397 under `windows`, 42 `shell`, 15 `welcome`, 7 `adapters`, 4 `actions`, 1 `models`, 1 `app_state`). The tests call `registry::open` about 30 times directly and many more through helpers such as `shell/testing.rs` (line 42) and assert at once.
3. Test-support, headless renderer and screenshots (no change, verified on Linux). `HeadlessAppContext::with_platform`, `open_window` (still synchronous, it calls an internal `open_window_sync`), `capture_screenshot`, `painted_quads`, `gpui_platform::current_headless_renderer` and `Window::render_to_image` have the same signatures. `tools/nextest run -p torchsnap-ui -E 'binary(visual)'`: 28 of 28 pass, so all 252 Linux references of `crates/torchsnap-ui/tests/references/linux` match unchanged at the existing tolerance. The whole workspace run: 8919 passed, 467 failed (group 2 only), 91 skipped. `cargo clippy --workspace --all-targets --features torchsnap-app/window-screenshot` reports nothing from GPUI. The disallowed method `gpui::Window::remove_window` in `crates/torchsnap-app/clippy.toml` (line 12) still exists.
4. Text system and fonts (no change on Linux, to confirm on the Mac). `CosmicTextSystem::new_without_system_fonts` compiled and the Linux emoji harness (`LINUX_EMOJI_FONT` in `screenshot.rs`) rendered as before. `AppleTextSystem` is still exported by `gpui_platform_apple` (`src/gpui_platform_apple.rs`, line 24) and `zed-font-kit` is the same code, but macOS cannot be compiled on Linux.
5. Metal and layer handling on macOS (read only). The diff of `gpui_platform_macos/src/window.rs` against `gpui_macos` is the display link rebuild (#67878), the IME change (#67975) and the crate rename. `metal_renderer.rs` changes only under `bench-support` plus `render_scene` returning the command buffer. No change to `CAMetalLayer` or drawable handling, so the two Metal todos stay as they are: `01M965Z8C9DBWMFZ3NVVR0F3T8` (closed settings window keeps its Metal layer) and `01M95CHXJVD083AGD9HVN8T1AS` (two drawables instead of three). `crates/torchsnap-platform` calls AppKit through its own `objc2` code on the window's raw handle, not through a GPUI crate, and has no `gpui` dependency.
6. wgpu on Linux (no change needed). `gpui_renderer_wgpu` uses wgpu 31.0.1 from crates.io instead of a wgpu git revision. The Linux visual tests pass on it.
7. Workarounds and copies (none to undo). `crates/torchsnap-ui/src/a11y.rs` (lines 118 to 147) writes accesskit flags (`aria_modal`, live region) that GPUI has no setter for, and still has none in 0.3.0. `crates/torchsnap-platform/src/macos/window.rs` makes AppKit calls GPUI has no API for. `crates/torchsnap-ui/src/text/text_field.rs` follows `crates/gpui/examples/input.rs` of Zed (`THIRD-PARTY-NOTICES` names Zed revision `faf8f0b6`; that stays true, the file was only copied from). Transforms exist only for SVG, as before (see `01M7ME9C455Y1K199KRNWRF8P4-let-the-launcher-drop-in-from-slightly-above-and-grow-into-place.md`, "check at each GPUI pin raise"). `crates/torchsnap-ui/src/test_support/quads.rs` (line 7) and `motion/window_tests.rs` (line 100) cite Zed `be07e43ea0`; nothing to change.
8. Docs, CI and records (small). `.github/workflows/ci.yml` (around line 59) says the cache holds the git checkouts of `gpui`; the git checkouts of wgpu, font-kit, oo7, scap and wasm_thread are all gone with this move. `docs/development.md` (around line 557). `CHANGELOG.md` "Changed" entry (the pin raise of 2026-12-04 is the model). ADR 0033 says "Torchsnap pins GPUI to a Zed git revision": a new ADR amends it (`EDITOR=true adrs new`, link both ways). ADR 0051 and ADR 0065 name the old crates and the old `build.rs` path as history; leave them.

## Lockfile and licences

The trial `Cargo.lock` has 56 added and 50 removed packages and no git source left (the old lockfile has 35 git entries: Zed 18, wgpu 13, font-kit, oo7, scap, wasm_thread). Checked with `cargo metadata` (`license` field), all 56 added packages:

- Apache-2.0: the 19 GPUI crates above.
- MIT OR Apache-2.0: `aes` 0.9.4, `block-buffer` 0.12.2, `block-padding` 0.4.2, `cbc` 0.2.1, `cipher` 0.5.2, `cmov` 0.5.4, `const-oid` 0.10.3, `cpubits` 0.1.1, `crypto-common` 0.2.2, `ctutils` 0.4.9, `digest` 0.11.3, `hkdf` 0.13.0, `hmac` 0.13.0, `hybrid-array` 0.4.16, `inout` 0.2.6, `md-5` 0.11.0, `pbkdf2` 0.13.0, `sha2` 0.11.3, `naga` and `naga-types` 31.0.1, `wgpu` 31.0.1 with `wgpu-core`, `wgpu-core-deps-*`, `wgpu-hal`, `wgpu-naga-bridge`, `wgpu-sync`, `wgpu-types`, and `zed-font-kit` 0.3.0.
- MIT: `ashpd` 0.14.3, `oo7` 0.7.3, `zed-scap` 0.3.0, `zgvariant` 2.0.0, `zgvariant_derive` 2.0.0.

No copyleft and no package without a licence. The MPL-2.0 packages in the lockfile (`cssparser`, `dwrote`, `nucleo-matcher`, `option-ext`, `cbindgen` and others) were there before. The Apple crates need `core-text` 21, `objc2-core-text` 0.3.2 and `pathfinder_geometry` 0.5.1, all permissive and resolved for `aarch64-apple-darwin`. Repeat the check on the final lockfile of the real change, since CLAUDE.md asks for the exact versions that land.

## Design of the asynchronous open (decided 2026-12-09)

Why upstream changed it: Zed PR #66285 made window creation asynchronous so that a window opened from a window callback no longer sees the window stack in a reentrant, wrong state, and so creation can later move off the main thread. The PR names the cost itself: "singleton windows now require the caller to track a pending request". GPUI offers no helper for that; Zed adds one `Pending*` global per window (settings, about, profiler). In 0.3.0, `App::open_window` only spawns a task on the foreground executor that calls the crate-private `open_window_sync` on its next turn.

Ways considered:

- Patch or fork GPUI to make `open_window_sync` public: rejected. It is the kind of API hack the project does not do, and it would drop the upstream reentrancy fix.
- One pending global per window, as Zed does: rejected. It repeats the same logic in every window.
- One "opening" state in our registry: chosen. Every window already opens through `registry::open`, so this is solved once for all windows.

The design Jakob agreed to:

- The registry gets a third state per window id beside `open` and `closing`: `opening`, which holds the task of the pending open.
- The build closure puts the handle into `open` (`window.window_handle()` is available there). It runs synchronously inside the creation, so either the creation never happened or the window is in the registry in the same update. No window can exist that the registry does not know.
- A second `open` of an id that is `opening` creates no window. It keeps the parameters; the latest request wins (decided). Once the window exists they are applied through `reopen`, the path an already open window takes today.
- `close` of an id that is `opening` removes the entry, which drops the task; GPUI cancels a dropped pending request, so no window appears.
- A quit while opening: GPUI refuses the request ("app is quitting"); the registry logs it and clears the entry.
- What follows the creation (activate the app, bring the window forward, `show_panel`, `sync_close_button`, `count_creation`, `count_shown`) runs in the task's continuation and checks `is_open_window` first, as `present_panel` already does.
- The control channel's `window_open` (`adapters/control_host.rs`, around line 325) gets a oneshot receiver from the registry and waits on it on the control thread, so it answers only after the window exists or the open failed. The main thread does not block.
- All other callers keep `open(request, cx) -> Result<(), ShellError>` and fire and forget. Errors known at once (`NotRegistered`, `Unavailable`, `WrongRequest`) stay synchronous; `OpenFailed` is logged by the registry.
- The control channel's window list does not show an `opening` window as open (decided); `window_open` waits anyway.
- Tests: an `open` helper in `shell/testing.rs` that opens and parks the executor, so the existing tests change in one place. New tests for a double open while opening, a close while opening, a quit while opening and the control channel waiting.

## Plan

1. Switch `Cargo.toml` and the manifests, apply the renames, regenerate `Cargo.lock`, repeat the licence check. On Linux, a stub for the open (as in the trial) keeps the tree compiling while step 2 is written.
2. Make the window open in `registry.rs` asynchronous as described in "Design of the asynchronous open". Write the new tests first, then move the existing tests to the parking `open` helper.
3. Docs: `Cargo.toml` comment, `docs/development.md`, `ci.yml` comment, `CHANGELOG.md`, the new ADR amending ADR 0033.
4. `just fullcycle` on Linux, then everything in "On the Mac".

Estimate: step 1 half a day, step 2 two days (the design of pending opens, the callers, the test helper), step 3 half a day, step 4 half a day on the Mac. About 3 working days.

## On the Mac

Nothing of the Apple code could be built on Linux. To do there:

- Build `gpui_platform_apple` and `gpui_platform_macos` from crates.io. The build script of `gpui_platform_apple` finds the `gpui` sources for the Metal shaders either as a sibling directory or through `cargo metadata`; in the registry there is no sibling `../gpui`, so the second path runs. Check that it works in `just bundle`, in `just fullcycle` and offline (`cargo build --offline` with a warm cache), and in CI.
- `just fullcycle` and `just test-visual` with the macOS references. The Linux references did not move, so the macOS ones may not either, but the glyph cache (#67917), `zed-font-kit` from crates.io, and the Metal changes can shift pixels. If a reference moves, review the PNGs before `just test-visual-update`, as with the pin raise of 2026-12-04.
- `just bundle`, `just sign-bundle` and a notarization smoke test, the docs gallery (`just docs-gallery`), `just test-control` (feature `window-screenshot`, macOS only).
- By hand: the launcher panel (hotkey, show and dismiss, no title bar flash, since the panel is prepared inside the build closure), settings, welcome, update and console windows, tray, a second display, text field IME composition and a click during it (#67975), VoiceOver on the text field.
- Raise nothing about the minimum macOS: the build script still passes `-mmacosx-version-min=12.0` (ADR 0065).

## Risks

- The async open changes ordering at run time: a hotkey pressed twice, a close or quit while a window is pending, a control request that returns before the window exists. The design above answers each case; the new registry tests are the guard and come first.
- macOS pixels and build script are unverified (see above).
- crates.io may lag `main`. A fix that only `main` has needs `[patch.crates-io]` entries for all GPUI crates together, since they pin each other with `=0.3.0`; the repository's workspace version is 0.3.0, so such a patch resolves. The release cadence of the standalone repository is unknown; `gpui` 0.2.2 on crates.io dates from 2025-10-22 and is an older snapshot.
- Rust: the trial built with `rust-toolchain.toml` as it is (1.100.0).

## Open question

Use the crates.io release 0.3.0 or a git pin of the new repository? Recommendation: crates.io 0.3.0.

- For crates.io: it has everything we use, it removes every git dependency from the lockfile (Zed, wgpu, font-kit, oo7, scap, wasm_thread), `cargo add` and offline builds work, and the licence check runs on published, immutable versions. `main` is only 9 commits ahead and none of them is relevant to Linux or macOS.
- For a git pin: fixes arrive before a release. The `[patch.crates-io]` route above covers that case later at no extra cost, so it needs no decision now.
- Against crates.io: the release rhythm of a repository that is a few hours old is unknown.

## Done when

- `Cargo.toml` names the standalone GPUI, `Cargo.lock` has no `zed-industries/zed` source, and `just fullcycle` is green on Linux and on the Mac.
- A window open that is still pending cannot produce a second window, and the control API answers only after the window exists.
- The docs, the CHANGELOG entry and the amending ADR are in.

## Relations

- Relates to: [Run and check on the Mac what the work on Linux left for it](01M8EG6PGT2RKZMHCR8B1DE307-run-and-check-on-the-mac-what-the-work-on-linux-left-for-it.md), the Mac part of this move belongs in the same Mac session
