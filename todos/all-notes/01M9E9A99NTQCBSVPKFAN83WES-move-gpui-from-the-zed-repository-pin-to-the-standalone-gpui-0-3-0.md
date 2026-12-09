---
title: "Move GPUI from the Zed repository pin to the standalone gpui 0.3.0"
kind: refactor
component: ui
horizon: next
origin: request
tags: [dependencies, migration]
---
# Move GPUI from the Zed repository pin to the standalone gpui 0.3.0

Jakob (2026-12-09) wants to leave the pin in Zed's repository (`Cargo.toml`, `[workspace.dependencies]`, around lines 44 to 51: `gpui`, `gpui_platform`, `gpui_apple`, `gpui_wgpu` at Zed revision `2ef6b6b4`) for the standalone GPUI as soon as possible. This todo holds the analysis of 2026-12-09 and the plan, which went through an adversarial review on 2026-12-09. It was made from a trial in a worktree on Linux: the dependencies pointed at crates.io 0.3.0, the minimum was patched to compile, and the workspace was checked, linted and tested. The trial was thrown away; nothing of it is committed. macOS code could not be compiled there and is judged by reading.

Verdict: no blocker. The one piece of real work is that window creation became asynchronous. Everything else is renames and docs. About one day of agent work plus a Mac session (see the estimate under "Plan").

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

Why upstream changed it: Zed PR #66285 made window creation asynchronous so that a window opened from a window callback no longer sees the window stack in a reentrant, wrong state, and so creation can later move off the main thread. The PR names the cost itself: "singleton windows now require the caller to track a pending request". GPUI offers no helper for that; Zed adds one `Pending*` global per window (settings, about, profiler). In 0.3.0, `App::open_window` only spawns a task on the foreground executor that calls the crate-private `open_window_sync` when it runs.

Ways considered:

- Patch or fork GPUI to make `open_window_sync` public: rejected. It is the kind of API hack the project does not do, and it would drop the upstream reentrancy fix.
- One pending global per window, as Zed does: rejected. It repeats the same logic in every window.
- One "opening" state in our registry: chosen. Every window already opens through `registry::open`, so this is solved once for all windows.

The design Jakob agreed to:

- The registry gets a third state per window id beside `open` and `closing`: `opening`, which holds the pending open.
- The build closure puts the handle into `open` (`window.window_handle()` is available there). It runs synchronously inside the creation, so either the creation never happened or the window is in the registry in the same update. No window can exist that the registry does not know.
- A second `open` of an id that is `opening` creates no window. It keeps the parameters; the latest request wins (decided). Once the window exists they are applied through `reopen`, the path an already open window takes today.
- `close` of an id that is `opening` removes the entry and drops GPUI's creation task before it runs, so no window appears.
- A quit while opening: the shutdown runs `force_close_all` before `cx.quit()`, which drops every pending open. GPUI's own refusal ("app is quitting") is practically unreachable, since `quitting` is set only inside `App::quit`.
- What follows the creation (activate the app, bring the window forward, the panel show, `sync_close_button`, `count_creation`, `count_shown`) runs in the continuation and checks `is_open_window` first, as `present_panel` already does.
- The control channel's `window_open` (`adapters/control_host.rs`, around line 325) waits on a oneshot reply on the control thread, so it answers only after the window is shown or the open failed. The main thread does not block.
- All other callers keep `open(request, cx) -> Result<(), ShellError>` and fire and forget. Errors known at once (`NotRegistered`, `Unavailable`, `WrongRequest`) stay synchronous; `OpenFailed` is logged by the registry.
- The control channel's window list does not show an `opening` window as open (decided); `window_open` waits anyway.
- Tests: an `open` helper in `shell/testing.rs` that opens and parks the executor, so the existing tests change in one place.

## Plan

Each step is one commit, test-first, `just fullcycle` green on Linux. Steps 1 to 4 run on the old pin; step 5 switches the dependency.

### Facts the plan rests on

- Dropping a `Task` only marks it closed; its future is dropped without being polled when its runnable runs next (async-task 4.8.0 `task.rs:302-345`, `raw.rs:238-259`). Dropping GPUI's creation task before it runs creates no window (upstream test `test_dropped_open_window_task_does_not_create_window`, gpui `window.rs:9966`). Tests against gpui 0.3.0 on the test scheduler and on the real Linux headless dispatcher (2026-12-09) confirm three cases: the creation task dropped before it runs builds nothing; a wrapper task that owns it, dropped instead, does not stop the creation (the build runs, one window); after the creation ran, no drop removes the window.
- Foreground tasks of one app run in the order they were spawned: the test scheduler (`gpui_scheduler` `test_scheduler.rs:346-368`), the macOS main queue (`gpui_platform_apple` `dispatcher.rs:51-56`), and on Linux one queue at one priority. GPUI's creation task is spawned before the registry's continuation and so always runs first. Dropping only the continuation would not stop the creation, so the cancel drops the creation task itself.
- `open_window_sync` (gpui `app.rs:1786-1827`) runs the build closure inside one `App::update`, draws once, and only then puts the window into `cx.windows`; the creation finishes in that one run. Inside the build closure the window is not reachable through its handle.
- The old pin's `App::open_window` (Zed `2ef6b6b`, `crates/gpui/src/app.rs:1773`) is synchronous with the same body as `open_window_sync`. A local `create_window` with the shape of 0.3.0's (`cx.spawn(async move |cx| cx.update(|cx| cx.open_window(options, build)))`) makes the old pin behave as 0.3.0 does, so steps 1 to 4 build and stay green before the switch.
- `on_window_closed` observers run synchronously when a window is removed (gpui `app.rs:3561-3582`) and get the closed `WindowId`.
- Test contexts: `TestAppContext::add_window` and `open_window` stay synchronous; `TestAppContext::update(|cx| ..)` hands an `App`, whose `open_window` is the asynchronous one. The test scheduler runs foreground tasks of one app in order and picks randomly among background tasks; `tick` runs one task. `run_until_parked` runs tasks until none is runnable and does not advance the clock (the doc comment at gpui `executor.rs:224-230` says it does, the code does not), so the parking helper does not rely on timers.
- Production code that reads the window in the same turn as the open, besides `registry.rs`: `windows/launcher/view_stack.rs:80-104` `show_with_view` (`session::show` then `session::launcher_window`; with an asynchronous open a gadget shortcut that opens a view in a hidden launcher opens nothing), `windows/launcher/mod.rs:1953-1970` `show_on_start` (developer hook `TORCHSNAP_GPUI_SHOW` with `TORCHSNAP_GPUI_QUERY`, the query is lost), `adapters/control_host.rs:323-327` `window_open`.
- `MainThread::ask` (`bridge/main_thread.rs:176-213`) is the one place allowed to block on `recv_timeout` (`crates/torchsnap-app/clippy.toml`); control handlers run on the blocking pool; `ASK_TIMEOUT` is 2 s. `shell_error` (`control_host.rs:207-220`) maps `OpenFailed` and `NotShown` to `-3` and `NotOpen` to `-1`; a timed out ask is `-4`.

### Registry state and API

```rust
/// Called once with the outcome of an open.
type Waiter = Box<dyn FnOnce(&Result<(), ShellError>, &mut App)>;

/// A window GPUI has not created yet, or whose presentation has not run.
struct Opening {
    /// The continuation. Dropping it stops a continuation that has not
    /// taken its entry yet.
    task: Task<()>,
    /// Takes GPUI's creation task out of its slot and drops it.
    cancel: Box<dyn FnOnce()>,
    /// The latest request that came in meanwhile.
    latest: Option<OpenRequest>,
    waiters: Vec<Waiter>,
}
// Registry gains `opening: BTreeMap<WindowId, Opening>`.

pub fn open(request: OpenRequest, cx: &mut App) -> Result<(), ShellError>; // unchanged

pub fn open_then(
    request: OpenRequest,
    done: impl FnOnce(&Result<(), ShellError>, &mut App) + 'static,
    cx: &mut App,
) {
    let id = request.window_id();
    let result = open(request, cx);
    match registry(cx).opening.get_mut(&id) {
        Some(opening) if result.is_ok() => opening.waiters.push(Box::new(done)),
        _ => done(&result, cx),
    }
}
```

Per window id the registry holds at most one `Opening`, one `open` handle and one `closing` window. `open` and `opening` overlap only between the creation and its continuation, which is queued right behind it. `is_open`, `list`, `window_handle`, `active_window`, `snapshot` and `screenshot` read only `open`. `Opener` and `register_opener` stay as they are.

`open_spec::<W>(request, cx)` takes the `OpenRequest` (it is `Clone`):

1. `W::params(request.clone())`, else `WrongRequest`; `W::unavailable`, else `Unavailable`.
2. An `Opening` for `W::ID` exists: `latest = Some(request)`, return `Ok`. No `before_open`; the replay through `open` runs it.
3. `W::before_open`, `finish_close(W::ID, End::Forced)`; an open handle takes the `reopen` path as today.
4. Create (options and centring as today; `platform` cloned into the `move`, `'static` build closure):

   ```rust
   let creation = Rc::new(RefCell::new(Some(create_window(options, move |window, cx| {
       registry(cx).open.insert(W::ID, window.window_handle());
       // prepare_panel or prepare_auxiliary, fade::opened, follow_appearance
       cx.new(|cx| W::build(params, window, cx))
   }, cx))));
   let cancel = Box::new({
       let creation = creation.clone();
       move || drop(creation.borrow_mut().take())
   });
   let task = cx.spawn(async move |cx| {
       // An empty slot means the open was cancelled; the entry under the
       // id may already belong to a newer open.
       let Some(creation) = creation.borrow_mut().take() else { return };
       finish_open::<W>(creation.await, platform, cx);
   });
   registry(cx).opening.insert(W::ID, Opening { task, cancel, latest: None, waiters: Vec::new() });
   ```

The continuation `finish_open::<W>(created, platform, cx: &mut AsyncApp)`:

1. Take `opening[W::ID]` with `expect`: a filled slot means `cancel_opening` never ran for this open, and it is the only other code that removes the entry. If a later GPUI ever suspends the `await`, `cancel_opening` drops `task` and the continuation never resumes. Detach the entry's `task` (dropping it would cancel the running code, as with `finish_close` and `End::Timer`); keep `latest` and `waiters`.
2. Outcome: `Err` is `OpenFailed` (nothing registered). For `Ok(handle)`, first for both presentations, `!is_open_window(handle)` is `NotOpen`. `Activate`: `sync_close_button`, `activate_app`, `activate_window`, `count_creation`, `count_shown`, `Ok`. `Panel`: today's `show_panel` and `present_panel` as one sequence here (the continuation has no update under way, which is why `show_panel` spawned a task, so that task goes): frame inside `cx.update` (none: `force_close`, `NotShown`); the two native calls outside any update with the raw handle taken afresh; then not the open window any more, `NotOpen`; refused, `force_close` and `NotShown`; else `fade::shown`, `count_creation`, `count_shown`, `Ok`.
3. Log an `Err` outcome. When `latest` is set, `open(latest, cx)` whatever the outcome (on an open window the `reopen` path, otherwise a new open). Then call every waiter with this open's outcome, after the replay.

Close and quit:

- `cancel_opening(id)`: remove `opening[id]`, run `cancel`, drop `task`, answer each waiter `NotOpen(id)`.
- `force_close(id)` removes the open handle and its window, ends a fading close, then runs `cancel_opening(id)`.
- `close(id)` checks `open` before `opening`. An open handle (also one created whose continuation has not run yet): `may_close` as today, then `force_close`. A close that `may_close` refuses leaves the entry alone, and the continuation presents the window as usual. An `opening` entry and no open handle: `cancel_opening`, `true`.
- A close between the creation and the continuation is thereby the normal close of an open window: `force_close` removes the window, and its `cancel_opening` drops the continuation and the entry with its `latest`, so a request that came before the close is not replayed and one that comes after it opens anew. No presentation, no count, the waiters hear `NotOpen`. Once the creation has run, dropping a task cannot remove the window; only this normal path does. A continuation that runs finds its entry, since every path that removes the entry also drops the continuation. A close from a native callback during the continuation's panel show finds the entry already taken; the continuation then sees `!is_open_window(handle)` and ends with `NotOpen`. `force_close_all` covers the ids of `open`, `closing` and `opening`.
- A cancel while the creation itself runs (a build that defers `force_close`, `windows/console/mod.rs:231-235`) is harmless: dropping a running task only marks it closed, and `force_close` already removed the window.
- `watch_closes` retains by the closed `WindowId` instead of comparing with `cx.windows()`, which does not yet hold a window under construction. Same for `closing`.

Callers:

- `view_stack::show_with_view`: `open_then(OpenRequest::Launcher, ..)`; on `Ok` today's body from `launcher_window` on.
- `launcher::show_on_start`: `session::show` then `session::set_query`; without a window the session keeps the query (`session.rs:217-231`) and `Launcher::build` takes it.
- `GpuiControl::window_open`: `main_thread.ask_deferred(move |cx, reply| registry::open_then(request, move |outcome, _| reply.send(outcome.as_ref().map(|_| ()).map_err(shell_error)), cx))`; `shell_error` takes `&ShellError`.
- `MainThread::ask_deferred<T: Send>(f: impl FnOnce(&mut App, Reply<T>) + Send + 'static) -> Result<T, BridgeError>`; `Reply<T>` wraps the sender and has `send(self, value)`; `ask` is built on it, so the one `recv_timeout` stays in one place. A reply dropped unsent is `ShuttingDown`.
- Every other caller keeps `open` and fires and forgets.

### Step 1: `MainThread::ask_deferred`

`bridge/main_thread.rs`: `Reply<T>`, `ask_deferred`, `ask` on top. Tests first in `bridge/main_thread_tests.rs`: `a_deferred_ask_answers_with_a_reply_sent_on_a_later_turn`, `a_deferred_ask_whose_reply_comes_after_the_timeout_times_out`, `a_deferred_ask_whose_reply_is_dropped_unsent_reports_shutting_down`. The existing `ask` tests cover `ask` on the new body.

### Step 2: the parking `open` helper, existing tests moved to it

`shell/testing.rs`: `pub fn open(request, cx: &mut TestAppContext) -> Result<(), ShellError>` (`cx.update(|cx| registry::open(..))`, `cx.run_until_parked()`, the result); `assert_released_after_close` uses it. Test first: `open_returns_with_the_window_open_and_its_tasks_run`. Moved (open is still synchronous, so they stay green):

- Window helpers: `windows/settings/tests.rs` `open_at` (call at line 83), `windows/welcome/tests.rs` `open` (line 99), `windows/update/tests.rs` `open` (line 115), `windows/console/tests.rs` `open`, `windows/launcher/tests.rs` `open_launcher`, `windows/launcher/view_session_tests.rs` `shown_launcher`, `windows/launcher/jobs_tests.rs` `open`. The second opens at `settings/tests.rs:141`, `welcome/tests.rs:1005` and `update/tests.rs:800` hit an open window and stay.
- Direct calls in `windows/launcher/session_tests.rs`, `windows/settings/routes_tests.rs`, `windows/settings/pages/gadgets_tests.rs` (4), `windows/settings/pages/gadget_tests.rs`, `windows/settings/install/tests.rs`, `welcome_tests.rs` (2), `app_state_tests.rs`, `models/settings_tests.rs`, `actions_tests.rs` (3), `adapters/control_host_tests.rs` (including `the_shown_count_follows_the_launcher_window_being_shown`, parked between open, close and open). An `open` inside a larger `cx.update` splits the block.
- `shell/registry_tests.rs`: the tests that do not depend on the turn, calling `testing::open` by path.

### Step 3: `registry::open_then` and the callers that need the window

Still synchronous: `open_then` is `let result = open(request, cx); done(&result, cx)`. `show_with_view`, `show_on_start`, the control `window_open` with `ask_deferred`, `shell_error(&ShellError)`. Tests first: `open_then_answers_an_unregistered_window_at_once_with_the_error`, `open_then_answers_an_unavailable_window_at_once_with_the_error`, `open_then_on_an_open_window_answers_ok_after_its_reopen`. The existing `show_with_view` tests (`a_shortcuts_view_shows_the_launcher_on_it_with_its_argument_and_query`, `a_close_at_a_shortcut_view_dismisses_only_with_the_latest_stamp`) and the control `window_open` tests guard the moved callers.

### Step 4: the asynchronous open, on the old pin

`shell/registry.rs`: `Opening`, `opening`, `create_window`, `open_spec` with the creation slot, `finish_open`, `cancel_opening`, the waiter branch of `open_then`, `close`, `force_close`, `force_close_all`, `watch_closes`; `show_panel` and `present_panel` fold into `finish_open`.

Tests first. A private `run_until_created(id, cx)` in `registry_tests.rs` ticks until `is_open(id)` and fails when the scheduler runs dry; at that point the creation ran and the continuation, queued behind it, did not. New in `registry_tests.rs`:

- `a_window_is_created_on_a_later_turn_and_is_not_open_until_then`
- `a_second_open_while_opening_creates_one_window_and_applies_the_latest_request` (`Probe` section `a` then `b`: one window, `created_count` 1, section `b`)
- `a_close_while_opening_builds_no_window` (`close` returns `true`; the build never ran, `cx.windows()` empty, `created_count` 0)
- `force_close_all_drops_a_pending_open`
- `a_close_between_creation_and_presentation_closes_the_window_and_drops_the_earlier_request` (`open` `a`, `open` `b`, `cx.executor().tick()` once so only the creation runs, `close`, park: no window left, not shown, not counted, an `open_then` waiter hears `NotOpen`; a third `open` after the close is shown)
- `a_failed_creation_is_logged_and_its_waiters_hear_open_failed`: an `Opening` with a waiter inserted by hand (`Task::ready(())`, a no-op `cancel`), `finish_open::<Probe>(Err(anyhow!(..)), None, &mut cx.to_async())` without parking first; the log line, `OpenFailed` for the waiter, no entry left
- `open_then_answers_after_the_window_is_shown_not_before`, `open_then_waiting_on_an_open_that_is_closed_hears_not_open`, `every_waiter_of_a_pending_open_hears_the_outcome`
- `a_window_closed_while_another_is_built_leaves_the_new_one_registered`

Not tested on their own, decided 2026-12-09 (Jakob): the replay re-running `before_open` (it goes through the tested `open`), a forced close while opening (the same `cancel_opening` as a close), a request joining a failed creation (the replay is unconditional), a panel without a frame answering a waiter (covered by every waiter hearing the outcome), and the control channel joining an open that is already pending (each half is tested).

Control, `control_host_tests.rs`: `serve` parks every round, so these tests spawn the caller thread, run `cx.update(|cx| rig.recorder.run_next(cx))` (the ask starts the open), do the step under test, then the `serve` loop. `rig_with_timeout(cx, timeout)` beside `rig_at` sets the timeout.

- `window_open_does_not_answer_before_the_window_exists` (short timeout, only `run_next`, never parked: a correct `window_open` is `Unanswered`, a premature one answers `ok`)
- `window_open_of_a_window_closed_while_it_opens_is_a_state_error` (`run_next`, `force_close(Settings)`, the loop; `-1`)

Launcher, `session_tests.rs`: `a_query_set_while_the_launcher_is_being_created_is_in_the_new_window`.

Reworked rather than moved, about 15 in `registry_tests.rs`: `a_panel_shows_and_counts_only_after_the_next_turn`, `a_panel_removed_before_its_show_task_runs_is_not_shown`, `a_panel_that_starts_closing_before_its_show_task_runs_is_not_shown` (with `run_until_created`); `a_panel_opened_again_before_its_show_task_runs_is_shown_once` and `an_open_close_open_inside_one_turn_shows_only_the_last_window` keep assertions and names and now guard the cancel; `every_request_to_open_a_window_runs_its_before_open`, `a_window_without_a_fade_closes_at_once` and the other tests that open and assert in one `cx.update`. Outside the registry, tests that open through a production path (`actions_tests.rs`, `dock_tests.rs`, `tray_tests.rs`, launcher tests) and assert before parking get a park.

The 467 of the trial failed with the open stubbed out, so they count every test that opens a window, not every test the asynchronous open breaks. Step 2 moves the ones that open through a helper or a direct call; how many open through a production path and assert before parking is known after the first run of this step.

Docs in this commit: `docs/development.md` (around line 793: a window opens on a later turn, `open` returns once the request is taken, `open_then` calls back, tests open through `testing::open`); `docs/control-api.md` `window.open` (lines 425-446) for every window: the answer comes once the window is shown, `-1` when it was closed before it existed, `-3` when GPUI could not create it or the launcher's native show was refused, `-4` after 2 s while the window may still open; torchsnap-docs `src/content/docs/control-api/commands.mdx` (lines 313-338), the same; `CHANGELOG.md` "Changed": `window.open` answers once the window is shown, also for the launcher.

### Step 5: switch to gpui 0.3.0 from crates.io

`Cargo.toml` and the renames as in group 1; the `Cargo.toml` comment loses "written by hand" and says the GPUI crates of one version are listed once. Delete `create_window` and call `cx.open_window`; the step 4 tests guard it. The comments that name the pin say GPUI 0.3.0: `crates/torchsnap-app/src/windows/launcher/announce.rs:65`, `crates/torchsnap-app/src/windows/welcome/mod.rs:638`, `crates/torchsnap-ui/src/overlay/modal.rs:191`. Regenerate `Cargo.lock`, check that no git source is left, repeat the licence check for the versions that landed. `docs/development.md` "Adding a dependency" step 2, the `ci.yml` cache comment, `CHANGELOG.md` "Changed" (GPUI comes as release 0.3.0 from its own repository; the user-visible changes the Mac session confirms, such as #67975). ADR via `EDITOR=true adrs new "Take GPUI from its crates.io releases and open windows on a later turn"`, Accepted, amending ADR 0033 and ADR 0002 (`registry::open` answering once the show is scheduled). It records: the GPUI crates come from crates.io at one version; a fix only `main` has goes in through `[patch.crates-io]` for all GPUI crates together; GPUI is not patched or forked for the open; one `opening` state per window id; the latest request wins; a close drops the pending open; `window.open` answers once the window is shown or the open failed. 0033 and 0002 keep their bodies and gain `Amended by`.

### Step 6: todos

Through the ntropy-todos skill: merge "On the Mac" below into the `## On the Mac` of the Mac todo (its status stays blocked), then delete this todo and deal with every reference (`rg -i 01M9E9A99NTQCBSVPKFAN83WES . ../torchsnap-docs ../torchsnap-web`).

### Accepted gaps

- A launcher hide or dismiss that arrives while the launcher is being created does nothing and the launcher appears (`session::hide_window` returns without a window); only the control channel can send one in that turn.
- A second hotkey press while the launcher is being created shows it instead of toggling it off: `toggle` reads `is_visible`, which is false while opening.
- When the welcome window's creation fails after `maybe_open` got `Ok`, `welcome::is_pending` stays true and the first automatic update check waits until the next start.
- A control `window.open` whose window takes longer than 2 s to create and show answers `-4` while the window still opens.
- A caller that gets `Ok` from `open` for a window whose creation fails later learns it only from the log.

Estimate: about one day of agent work, much of it waiting for gates (`test-workspace` alone takes about 28 minutes on Linux), plus a Mac session. The open unknown is how many existing tests open through a production path and assert before parking; the first run of step 4 shows it.

## On the Mac

Nothing of the Apple code could be built on Linux. One session:

- `cargo build` of `gpui_platform_apple` and `gpui_platform_macos` from crates.io. The build script of `gpui_platform_apple` finds the `gpui` sources for the Metal shaders either as a sibling directory or through `cargo metadata`; in the registry there is no sibling `../gpui`, so the second path runs. Also offline (`cargo build --offline` with a warm cache) and in CI.
- `just fullcycle` and `just test-visual` with the macOS references. The Linux references did not move, but the glyph cache (#67917), `zed-font-kit` from crates.io and the Metal changes can shift pixels. A moved reference is reviewed as PNG before `just test-visual-update`.
- `just test-control` (feature `window-screenshot`); its `the_settings_window_opens_on_the_requested_section` asserts the section right after `window.open`, which the waiting `window_open` makes hold.
- `just bundle`, `just sign-bundle`, `just bundle-smoke`, `just notarize-app` (needs the notarization credentials), `just docs-gallery`.
- By hand: launcher hotkey show and dismiss with no title bar flash (the panel is prepared in the build closure), the launcher on a second display, settings, welcome, update and console windows, tray items, text field IME composition and a click during it (#67975), VoiceOver on the text field.
- By hand: a gadget shortcut that opens a view in the hidden launcher, also with Reduce motion on: no frame of the result list shows before the view. A flash becomes a follow-up todo.
- Minimum macOS unchanged: `packaging/macos/min-macos` (12.0) and the bundle's `LSMinimumSystemVersion` stay, since the build script of `gpui_platform_apple` still passes `-mmacosx-version-min=12.0` (`build.rs:171`, ADR 0065).

## Risks

- The async open changes ordering at run time: a hotkey pressed twice, a close or quit while a window is pending, a control request that returns before the window exists. The design above answers each case; the new registry tests are the guard and come first.
- The cancel and the `expect` in the continuation rest on GPUI running the creation before the continuation, an executor internal. PR #66285 announces that creation may move off the main thread; the `task` field keeps a suspended continuation from resuming into a cancelled open, but such a GPUI release needs the design checked again.
- macOS pixels and build script are unverified (see above).
- crates.io may lag `main`. A fix that only `main` has needs `[patch.crates-io]` entries for all GPUI crates together, since they pin each other with `=0.3.0`; the repository's workspace version is 0.3.0, so such a patch resolves. The release cadence of the standalone repository is unknown; `gpui` 0.2.2 on crates.io dates from 2025-10-22 and is an older snapshot.
- Rust: the trial built with `rust-toolchain.toml` as it is (1.100.0).

## Decisions

- 2026-12-09, Jakob: crates.io release 0.3.0, not a git pin of the new repository.

## Done when

- `Cargo.toml` names the standalone GPUI, `Cargo.lock` has no git source, and `just fullcycle` is green on Linux.
- A window open that is still pending cannot produce a second window, a close while it is pending creates no window, and the control API's `window.open` answers only after the window is shown or the open failed.
- The docs, the CHANGELOG entries and the amending ADR are in, and the Mac items are in the Mac todo.

## Relations

- Relates to: [Run and check on the Mac what the work on Linux left for it](01M8EG6PGT2RKZMHCR8B1DE307-run-and-check-on-the-mac-what-the-work-on-linux-left-for-it.md), the Mac part of this move belongs in the same Mac session
