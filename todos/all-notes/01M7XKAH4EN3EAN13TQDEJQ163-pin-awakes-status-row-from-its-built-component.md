---
title: "Pin awake's status row from its built component"
kind: chore
component: gadgets
status: blocked
origin: implementation
tags: [gpui-rewrite, testing]
---
# Pin awake's status row from its built component

Found while planning the search pins of the bundled gadgets (2026-11-20). Those pins test awake in `crates/torchsnap-core/tests/bundled_gadget_wasm.rs` only without a keep-awake backend: the harness gives awake a filesystem cap that permits nothing, so `select_backend` (`gadgets/awake/src/backend/mod.rs`, around lines 132-151) finds no Amphetamine and the gadget answers nothing. The row path is untested from the shipped component, and it is the only bundled use of the `app-icon` entry icon (`EntryIcon::AppIcon("com.if.Amphetamine")`), which a WIT change can break.

## Why the harness cannot reach the row

- `select_backend` checks `platform::current_os() == Macos` and `filesystem::file_exists("/Applications/Amphetamine.app/Contents/Info.plist")` once at start. `FilesystemCap::file_exists` resolves against the real disk (`crates/torchsnap-core/src/caps/filesystem.rs`, `FilesystemCap::new` and `resolve_request`), and no root or backend can be injected. Granting the manifest's pattern would let the test machine's `/Applications` decide the answer, and with Amphetamine installed the probe would run the real `osascript` against the running app, where an Automation prompt opens a window. That is why the search pins grant nothing.
- With a backend, the first keyword search answers nothing and starts the status probe task (`gadgets/awake/src/lib.rs`, around 436-446). It runs `osascript -e <status script>` through `command::run_async` (`gadgets/awake/src/backend/amphetamine.rs`, around 218), stores the answer, and `Cmd::refresh_search()` asks for a new search (around 457-467), which shows the status row.
- `CommandCap::with_search_path` (`crates/torchsnap-core/src/caps/command.rs`, around 328-332) would let a test put a fake `osascript` on `PATH`, but it is `#[cfg(all(test, unix))] pub(crate)`, out of reach of an integration test.

## Proposal

Two test seams, both behind core's `test-support` feature:

- `FilesystemCap`: a way to make awake's fixed absolute probe path exist in a test, for example a constructor that resolves guest paths below a test root. It changes `compile_fs_patterns` and `resolve_request`, the code that enforces the allowlist, so it needs a security look.
- `CommandCap::with_search_path` widened to `#[cfg(all(unix, any(test, feature = "test-support")))] pub`, so a fake `osascript` script in a temp dir answers `not-running`. The command rule's binary is the bare name `osascript`.

The test installs a recording `GadgetEffectSink` (`crates/torchsnap-core/src/gadgets/mod.rs`, `Gadget::set_effect_sink`) and searches `awake`: no answer, and the probe task starts. It waits on the sink's channel with `recv_timeout` for `Effect::RefreshSearch`, searches again and pins the `Keep Mac awake` row: title, subtitle `No active session · starts an infinite session`, the `AppIcon` and the `Start` action (`gadgets/awake/src/lib.rs`, around 224-237). Then it runs the `Start` action and checks that the fake received the start script.

The feature is on in `cargo test --workspace`, since torchsnap-app's dev-dependency on core enables it (`crates/torchsnap-app/Cargo.toml`), but not in `cargo test -p torchsnap-core`. The test therefore needs `#[cfg(feature = "test-support")]` or a `required-features` entry.

## Done when

- The row test passes from the built component, and fails when the row's title, subtitle, icon or `Start` action changes in `gadgets/awake/src/lib.rs`.
- Neither seam is reachable without `test-support`, and the allowlist tests of `caps/filesystem.rs` and `caps/command.rs` still pass.

## Relations

- Depends on: [Test the search answers of every bundled gadget from its built component](01M7XFCSTSZ5G6YCRJKYKCVRT3-test-the-search-answers-of-every-bundled-gadget-from-its-built-component.md)
