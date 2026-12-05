---
title: "Finish the error-handling refactor"
kind: refactor
component: backend
horizon: next
origin: discussion
tags: [gpui-rewrite, error-handling]
---
# Finish the error-handling refactor

The error-handling refactor of the GPUI rewrite landed in part on 2026-11-16 (gpui-rewrite d614b723): ADR 0095 (`docs/adr/0095-errors-thiserror-at-crate-boundaries-anyhow-with-context-inside.md`), the core `error` module (`Chain`, `Cause`, `find_source`, `SharedError`), `PlatformError` with its OS cause as `source`, context for tray, hotkey and opener errors, the reported (no longer panicking) built-in gadget registration (D5), and on 2026-11-16 (rw-errors, part 2) plan commits 5 to 7: context for single-instance, login item, bundle install, discovery and mascot store errors (platform crate done, `MascotStoreError` is thiserror). Plan commit 8 landed too (rw-errors, part 3): the update errors (`FeedError`, `VerifyError`, `DownloadError`, `ExtractError`, `SetupError`, `SwapError`, `CheckError`, `InstallError`) derive thiserror and keep their causes, `sentence()` and `updates::failure_sentence`/`failure_detail` word the window text, `Phase::Failed { step, error: SharedError }`. Plan commit 9 landed in three parts (rw-errors, parts 4 and 5): the core ports have their own error types (`HostError`, `AppDiscoveryError`, `SettingsDiscoveryError`, `SettingsStoreError`), and `ShortcutProblem::Rejected` holds a `SharedError` (`HostServices::register_shortcuts` returns one per refused key; Settings shows only the OS reason, as before). `LoadFailure` keeps its error as a `SharedError` with `reason()` applying the old rule (a838ddb3). Plan commit 10 landed (rw-errors, part 6, d0f8bd08): the clipboard, opener, http, filesystem and command capability errors keep their sources, and each has a `guest_message()` that rebuilds the text a gadget saw before, so the WIT payloads are unchanged. Plan commits 11 to 14 landed too (rw-errors, part 7): `PathError`, `CompileError` and `FetchError` no longer print their cause in `Display` (the command capability's `guest_message()` renders a `PathError` source through `Chain`, so the gadget text is unchanged), `ControlError`, `LookupError` and `GadgetMessage` derive thiserror, wasmtime errors convert through `wasm::runtime::into_anyhow` and carry `.context()` instead of `anyhow!("..{e}")`, and clipboard storage, website cache, install, registration and loader errors name the step and the gadget. What remains is commits 15 to 18 and 20 to 25. The agents stopped for budget, not for a blocker. A platform log capture for tests exists now (`crates/torchsnap-platform/src/log_capture.rs`, macOS test builds only). Run `just check-portable` before committing platform changes: a test-only helper that is unused off macOS fails it. ADR 0095 states the rules for the whole codebase, so until this todo is done the code only partly follows its own ADR.

## Where the plan lives

The full plan with file lists, test plan and risks is in the logbook of the rewrite, `~/playground/2026_11_15_torchsnap-gpui-launcher-experiment/plans/rw-errors-plan.md` (section 4.1 the commits, 4.1a done and not done, 4.2 tests, 4.3 risks), reviewed adversarially by three models (ledger `plans/rw-errors-review-ledger.md` there). Jakob's binding decisions (asqr 2026-11-16, logbook `decisions.md`): thiserror at crate boundaries, anyhow with `.context()` inside, sources kept; D1 an own error type per core port; D2 view state holds `Arc<anyhow::Error>` (as `SharedError`); D3 update sentences split from `Display`; D4 path-carrying validation errors; D5 done; D6 lints `let_underscore_must_use`, `map_err_ignore` and (lead's extension) `unused_result_ok`, intended sites with `#[expect(.., reason)]`.

## Remaining commits (plan numbering)

- 11 to 14: done. Deliberately left without new context, because the text is user visible and must stay: `gadgets/system_commands/*` (footer shows `{error:#}`), `gadget_status`, `gadget_host` `execute` and `handle_message` dispatch, `caps/command.rs` (install review shows `{e:#}`), `wasm/bridge.rs` and `wasm/runtime/cached_component.rs` (steps are named by `op.try_time` and `acquire_or_explain`), `wasm/source.rs` path validation (the guest sees it). The `anyhow!("..{e}")` sites of `wasm/manifest/*`, `wasm/manifest/permissions/*` and the two located messages in `caps/filesystem.rs` `compile_fs_patterns` are left for 15 and 16: a context there would make the root cause, which `LoadFailure.reason()` shows, lose the location. `row.get(n)?` in SQL mapper closures and pass-throughs of an anyhow whose callee names the operation keep no extra context.
- 15, 16: located validator errors (D4), single-level so `LoadFailure.reason` keeps the location.
- 17, 18 (17 includes `let _ = store.save()` in `settings/mod.rs`, now a `SettingsStoreError`): log the swallowed errors (14 sites), say why each `expect` cannot fail.
- 20 to 22: app errors, `PortError` with `Detail::{Text, Error}`, app context, the mascot files (`shared/launcher_parts/mascot.rs`, `windows/launcher/mascot_data.rs`).
- 23: the ui font registration error keeps its cause.
- 24: the three lints in every crate, the 94 `.ok();` sites classified (handle, log, or expect with reason).
  Known sites found on the way (2026-11-16): `entries.flatten()` in `crates/torchsnap-platform/src/macos/settings_discovery.rs` `panes()` swallows per-entry directory read errors; `fs::remove_file(..).ok()` in `MacSingleInstance::drop` and `UnixStream::connect(..).ok()` in `release` (`macos/single_instance.rs`) drop their results.
- 25: CHANGELOG and docs.

## Also

- Capability errors are not logged with their chain on the host side (the WIT conversions have no console access); a small follow-up if wanted.

- Assert the D5 console record in a test (the record goes through the console handle; no assertion yet).
- Decide whether Settings shows the full chain of a refused shortcut or only the OS reason.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
