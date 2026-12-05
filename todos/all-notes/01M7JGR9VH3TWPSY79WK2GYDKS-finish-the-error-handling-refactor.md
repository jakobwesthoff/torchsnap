---
title: "Finish the error-handling refactor"
kind: refactor
component: backend
origin: discussion
tags: [gpui-rewrite, error-handling]
---
# Finish the error-handling refactor

The error-handling refactor of the GPUI rewrite (ADR 0095, `docs/adr/0095-errors-thiserror-at-crate-boundaries-anyhow-with-context-inside.md`) is done for the 25 commits of its plan on branch rw-errors (2026-11-16): thiserror types at the crate boundaries, `.context()` inside, causes kept as sources, the located manifest and settings page errors (D4), the built-in gadget registration that reports instead of panicking (D5), the lints `let_underscore_must_use`, `map_err_ignore` and `unused_result_ok` in all four crates (D6) with the helpers `torchsnap_core::best_effort` and `torchsnap_ui::released`, the four expects that did not hold (clock, insecure TLS client, SQL parameters, resource table), and the CHANGELOG and `docs/development.md`. This todo keeps what the work left open.

Jakob's binding decision (asqr, 2026-11-16): user-visible error texts (system commands footer, install review, gadget-visible WIT errors, the launcher footer) keep their wording for good; context steps go only into logs and copied details, never into those texts.

## What remains

- Capability errors are not logged with their chain on the host side: the WIT conversions have no console access. A small follow-up if wanted.
- The D5 console record (a built-in gadget that fails to register) goes through the console handle, and no test asserts it yet.
- Local closures that build errors, against ADR 0095's "no local closure builds an error" (found by the whole-diff review of 2026-11-17): `wasm/manifest/settings_page.rs` (two), `wasm/manifest/api.rs`, `wasm/manifest/paths.rs`, `updates/engine.rs` and `updates/feed.rs` (`invalid`), and `macos/bundle.rs` (`staging_root_among`, `let found = || -> anyhow::Result<..>`). Move each shape to a constructor on the error type, or amend the rule.
- Context wording from the same review: the eight `calling gadget X()` contexts in `wasm/runtime/instance.rs` keep a gerund where the rule asks for an imperative, and `.context("too many open SQL handles")` in `wasm/runtime/host/sql.rs` is not a step (`"open a SQL handle"` would be). The regex above does not match either. The gerund contexts also end up in the launcher footer for a trap during `execute`, as `calling gadget execute(): <wasmtime outer>: <trap>`; before the refactor the footer showed only wasmtime's outer message (the backtrace header), so the trap reason is new text. Decide whether the footer keeps it.
- `CoreLauncher::execute` (`torchsnap-app/src/adapters/launcher.rs`) turns the host's error into a `SharedError` with no test: a test needs a real `GadgetHost` with a registered gadget. `test_support/mock_launcher.rs` `a_failed_action_keeps_the_platform_error_as_its_cause` tests only the mock.
- `adapters/host_services.rs` `a_refused_shortcut_reports_the_reason_of_the_os` uses the fake's single-level source, so the app side never sees the shared-manager shape; `macos/hotkeys.rs` `refuse_all` is tested in the platform crate.
- Two spawn failures reach the update window with a changed wording and no test: `.context("start codesign")` (`running_app_requirement`) and `.context("start osascript")` in `macos/bundle.rs` read `could not start codesign: <io>` and `could not start osascript: <io>` before the refactor. They need `/usr/bin/codesign` or `osascript` to be missing.
- Contexts that break the "imperative, no `while`, no `reading`" rule remain where the commits did not touch them (about 16 strings, found with `rg 'context\("(while|reading|resolving)'`).
- The lints do not see an `Option` dropped with `.ok()` or a result moved into a binding (`let _name = ...`); `rg '\.ok\(\);'` lists the six statements that remain on `Option`s, and a reviewer reads them.
- `PortError` keeps its `detail` text next to the new `cause`, so the text is made where the error is produced and not where the view draws. Moving it to the view needs the 23 `with_detail` literal sites to change with it.
- Platform best-effort logs added by the lint commit (kill and wait of a timed-out child, unregistering hotkeys, the single instance drop) have no test: they need an OS failure.

## Decisions

- 2026-11-17, Jakob: Settings shows only the OS reason for a refused shortcut; the chain stays in logs and copied details.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
