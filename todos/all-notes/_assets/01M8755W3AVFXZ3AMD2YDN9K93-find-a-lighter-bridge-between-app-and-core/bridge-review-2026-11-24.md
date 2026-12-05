# Bridge review: app to core (2026-11-24)

Code: commit 758b2672, `crates/torchsnap-app/src`. Paths are relative to that. "Fact pack" is `archreview-bridge-facts.md`.

## 1. Summary

- The threading split is the smaller part of the weight. `bridge/` is 577 lines, and `call.rs` plus `pump.rs` (the tokio to GPUI crossing proper) are about 300 of them. Most of the 5 600 lines is translation, per-model state and test seams.
- Running core on GPUI's executor would not remove the blocking pool, the image pool or tokio. Core needs a tokio reactor (reqwest, wasmtime `async`, `tokio::process`/`net`), and gadget code must not run where a panic aborts the app (ADR 0102). Option (b) saves little and costs much.
- Recommendation: keep the architecture and trim it (a, plus the mirror-type cut in (c)). Effort M in total, about 600 to 900 lines fewer by my estimate (not measured). Re-check (b) only if core drops reqwest/tokio, which nothing suggests.
- Leaving GPUI stays cheap today: `bridge/` is the only module that names `gpui::Task` for core calls. Keep it that way.

## 2. What crosses the bridge

| traffic | carried by | files |
|---|---|---|
| UI to core, async work (futures) | `runtime::spawn` on tokio, awaited by a GPUI `Task` that aborts it on drop | `bridge/call.rs:99-108` (`call`, `AbortOnDrop` at :20) |
| UI to core, blocking calls (port methods, gadget code) | `runtime::spawn_blocking` through `BlockingPool::run`, same drop rule | `bridge/call.rs:110-119`, `BlockingPool` at :122; 8 model files call `pool.run` (models/install.rs:166,238,265,304; login_item.rs:112,136; gadgets.rs:348; maintenance.rs:99; update.rs:138,190; launcher_jobs.rs:121,143; opener_jobs.rs:114; settings.rs:540) |
| UI to core, untrusted image decode | `ImagePool` (own threads, per-source share), `DecodeJob` with probe | `bridge/call.rs:130-160`, ADR 0102 |
| core to UI, streams (settings changes, host events, console batches, install queue, update events) | tokio `broadcast`/`watch` turned into a `Stream`, drained by `pump` on the foreground | `bridge/pump.rs:20-80`; users: models/{settings:258,gadgets:127,install:80,update:72,shortcuts:27}.rs, adapters/{gadgets:166,settings:66,update:143,install:120-122,shortcuts:59}.rs |
| core to UI, search and view results | sync callback sinks (`SearchSink`, `ViewSink`); view messages arrive on a tokio `mpsc` and a spawned task calls the sink | adapters/launcher.rs:71-97, 598-607 |
| core to UI, sync calls that need an answer (`HostServices`, `ControlHost`) | `MainThread::ask` (2 s timeout, `block_on` in tests only) | bridge/main_thread.rs:160+; adapters/host_services.rs (7 sites), adapters/control_host.rs (11 sites) |
| core to UI, fire and forget | `MainThread::post` | same files |
| OS to app (open-file, reopen) | buffer then sink | bridge/open_intake.rs (103 lines, not threading), bridge/reopen.rs |
| hotkey press to gadget code | `spawn_blocking` | adapters/host_services.rs:53 |

No polling found; no production `block_on` on the foreground (`block_on` hits are in tests, bridge/main_thread.rs:243 is the test `Recorder`).

## 3. Where the weight comes from

Estimates come from reading heads and samples, not from a per-line audit. Line counts are from the fact pack.

| layer | lines | translation | threading | test seam | evidence |
|---|---|---|---|---|---|
| bridge | 577 | 0 | about 460 | about 100 | `call.rs` 243: `BlockingPool` carries 5 variants cfg-gated for tests (call.rs:140-175); `open_intake` 103 is OS buffering |
| ports | 488 | about 330 (types that mirror core) | 0 | about 150 (trait + errors) | ports/launcher.rs 298 is mostly types; `PortError` ports/mod.rs:28 |
| adapters | 2531 | about 1100 | about 250 | little in production | launcher.rs 589 (mirrors and real logic mixed); host_services 229, control_host 249, discovery 102, bundle_swap 93, console 216 are real platform or crash-note work, not glue |
| models | 1990 | about 150 | about 350 | about 100 (`BlockingPool`, `with_pool`, clock args) | most of it is view state and wording; `settings.rs` 542 carries the echo protocol |
| start.rs, app_state | 347 | 0 | 0 | about 270 (`StartSteps` 21 methods, start.rs:33) | one method per start step so a test can run the order |

### Repeated boilerplate

1. **Mirror enums and structs between core and port.** `core_slot` / `ui_slot` (adapters/launcher.rs:372-393), `route` (:155-171, a field-for-field copy of `gadget_host::Route`, core gadget_host.rs:2836), `convert_refused` (:609-617), the `EndReason` and `UpdateEntry` matches inside `convert_view_message` (:631-686), `image_source` (:688). Each exists twice, once in core, once in `ports/launcher.rs`. Windows import core anyway (fact pack: windows use `gadget_install` 18, `settings` 17, `gadgets` 14 times), so the port layer's "plain data" rule is not what keeps core out of the windows. The reason the mirrors exist is not stated in ADR 0090; unknown whether it was meant to keep a UI crate free of core types.
2. **Clone the port, run it on the pool, spawn a task, flatten two Results.** models/install.rs:236-246, login_item.rs:110-125, gadgets.rs:340-362, maintenance.rs:93-105 (its own `call` helper). Each model rewrites the same shape and its own failure wording.
3. **Error wrapping.** About 11 sites wrap a core error as `PortError::caused_by("Could not ...", e)` (adapters and models).
4. **Port fakes and per-port globals.** Each model has `init`, `install`, `model(cx)` and a `test_support/*` fake (2 948 lines in `test_support/`, one file per port). models/maintenance.rs:128-150 shows the pattern. Small per model, linear in the number of models.
5. **Stream adapters.** `broadcast_stream` / `watch_stream` plus `Lagged` handling is written once (pump.rs:36-70) and used well. Not boilerplate.

### The one heavy piece that is not threading

`models/settings.rs` (542 production lines, 2 681 with tests) documents nine rules for the writer: 150 ms debounce, one drain at a time, remembered values to recognise echoes, quit flush, lost-drain handling (module doc, lines 1-60; ADR 0090). The echo logic exists because the store's announcement does not say who wrote the value. That is a core API property, not a threading one. Reason for the design beyond ADR 0090: unknown.

## 4. Options

| option | removes | costs | meets the constraint | effort |
|---|---|---|---|---|
| (a) keep, trim: one `BlockingPool::run_port(cx, failure, work) -> Task<Result<T, PortError>>` helper; drop the model-local `call`/`spawn_job` copies; helper for `caused_by` wrapping | the repeated shape in item 2, maybe 150 to 250 lines and a test-surface per model | none structural; touches 8 model files and their tests | unchanged: `gpui::Task` stays inside models and `bridge/` | S to M |
| (b) core on GPUI's executor behind an executor trait in core | `call.rs` wrapper (about 100 lines), `AbortOnDrop`, `Handle` access in adapters (launcher.rs:88, :602) | core has 63 non-test `tokio::time` sites and tokio in 45 files; reqwest, `tokio::process`, `net` (caps/command.rs, control/mod.rs, network/destination.rs) need a tokio reactor anyway, and wasmtime runs with the `async` feature. A trait over `spawn`/`sleep`/`spawn_blocking` does not cover I/O types. GPUI's background executor does not catch panics (ADR 0102), so gadget calls and the image pool keep their own pools. Net: both runtimes stay | satisfied in form (another trait impl) but the trait is leaky, so leaving GPUI would not be cheap in practice | L, low gain |
| (c1) delete the mirror types: the port returns core's `Route`, `Slot`, `OpenRefused`, `EndReason`, `UpdateEntry`, `StoreKey` directly | about 300 lines of port types and about 300 of adapter conversions; keep only the real conversions (`convert_effects` adapters/launcher.rs:407, `utf16_to_char_indices` :701, icon mapping) | windows name more core types; a future non-GPUI UI already uses core types in other places (see fact pack), so the extra coupling is to core, not to GPUI | improves it: coupling to GPUI is untouched, core stays UI-free | M |
| (c2) core API shaped for the UI: UTF-16 highlight offsets become char indices in core (core still returns UTF-16 offsets for the WebView; the WebView is gone in this app, but old Tauri code may still use it, so unknown whether core can change); settings announcements carry a writer token so `SettingsModel` drops its echo bookkeeping | the translation in adapters/launcher.rs:701; much of the settings echo protocol (models/settings.rs, estimate 150 to 250 lines) | changes core API and its roughly 99 000 lines of tests where they touch the changed types; Tauri build compatibility unknown | neutral | M |
| (c3) drop ports where no fake is needed: `MaintenancePort`, `WelcomePort`, `ShortcutsPort`, `SettingsPort` (3 to 6 methods each; ports 8 to 19 lines). Models take core stores; tests use tempdir stores as adapters/maintenance.rs tests already do | four port files, four adapters, four fakes: about 150 to 250 lines | models then name core handle types; ADR 0090 says adapters are the only place that does. An ADR amendment is needed | neutral | S to M |
| (c4) no change to `StartSteps` | nothing | nothing | n/a | n/a |

## 5. Verdicts

| part | verdict | effort | evidence | note |
|---|---|---|---|---|
| `bridge/call.rs` (`call`, `call_blocking`) | keep | | call.rs:99-119 | thin; the cost is the pool, not the wrapper |
| `BlockingPool` test variants | simplify | S | call.rs:140-175 | five cfg-gated variants; check whether `TestExecutor` and `Failing` cover the cases |
| `bridge/pump.rs` | keep | | pump.rs:20-80 | 51 lines, one shape for every stream |
| `bridge/main_thread.rs` | keep | | ADR 0090, 0103 | needed while core calls sync `HostServices` from tokio threads |
| `bridge/open_intake.rs`, `reopen.rs` | keep | | open_intake.rs:1-10 | OS events, not part of the bridge problem; move out of `bridge/` for clarity (S) |
| image pool and `DecodeJob` | keep | | ADR 0102 | hostile input; not a threading choice we can drop |
| ports for launcher, gadgets, install, update, console | keep | | fact pack: 15, 12, 11, 7, 6 methods | fakes earn their place; async, streaming, fakes |
| ports for maintenance, welcome, shortcuts, settings | simplify | S to M | ports/maintenance.rs, adapters/maintenance.rs | (c3); decide with Jakob (ADR change) |
| mirror types in `ports/launcher.rs` and `adapters/launcher.rs` | simplify | M | launcher.rs:155-171, 372-393, 609-686 | (c1) |
| run-on-pool model boilerplate | simplify | S to M | install.rs:236, login_item.rs:110, gadgets.rs:340, maintenance.rs:93 | (a) |
| `models/settings.rs` echo protocol | simplify | M | settings.rs:1-60 | (c2); needs a core change and the reason for 150 ms and the echo rules checked |
| `adapters/host_services.rs`, `control_host.rs`, `discovery.rs`, `bundle_swap.rs`, `console.rs` | keep | | fact pack | real platform and crash-note logic, not glue |
| `start.rs` `StartSteps` | keep | | start.rs:33 | 21 methods but one line per step; not bridge weight |
| (b) core on GPUI's executor | replace: not recommended | L | section 4 | cost and leakage outweigh the lines saved |

## 6. Proposal

1. (a) add `run_port` and remove the four model-local copies. Needs nothing first. Do it test first per model.
2. (c1) delete mirrors, starting with the six small enums (`Slot`, `Route`, `OpenRefused`, `EndReason`, `UpdateEntry`, `StoreKey`). Needs Jakob's call on question 1 below.
3. (c3) drop the four thin ports, with an ADR 0090 amendment. Needs question 2.
4. (c2) settings writer token in core and the shrink of `SettingsModel`. Needs a read of why the 150 ms and echo rules exist (journal or ADR 0006/0026), then a core test for the token.
5. Leave (b) unless core drops tokio-only I/O. If Jakob wants the "leaving GPUI" guard, add an architecture test that only `bridge/` and `models/` import `gpui::Task` for core calls.

## 7. Open questions for Jakob

1. Windows already import core types. May ports return core types where the shape matches, instead of mirroring? Recommend yes: mirrors cost about 600 lines and add no isolation from GPUI.
2. May models of the thin ports (maintenance, welcome, shortcuts, settings) hold core stores directly and lose their port and fake? Recommend yes for maintenance and welcome, keep settings until (c2) is done.
3. Is the settings echo protocol (models/settings.rs) wanted as it stands, or may core change its announcements? Recommend asking core for a writer token.

## 8. Not checked

- Per-line classification into translation, threading and seam: layer shares above are estimates from heads and samples.
- `models/launcher_jobs.rs`, `models/gadgets.rs`, `models/install.rs` bodies beyond the call sites; `adapters/install.rs`, `update.rs`, `discovery.rs`, `shortcuts.rs`.
- `test_support/` content (2 948 lines) beyond its file list.
- Whether the Tauri build still consumes core's UTF-16 offsets or other types (c2).
- GPUI test scheduler constraints on option (b); no compile or run allowed.
