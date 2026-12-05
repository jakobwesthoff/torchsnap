---
title: "Windows run gadget code and untrusted decoding on GPUI's background threads"
kind: bug
component: ui
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, concurrency, error-handling]
---
# Windows run gadget code and untrusted decoding on GPUI's background threads

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O1-6, at `542da996`). The layering rule bans `crate::bridge` from windows, so windows have no sanctioned way onto core's blocking pool and run blocking port calls on GPUI's background executor instead, including gadget code (launcher execute) and the decoding of untrusted icon bytes. A panic there aborts the whole app, and the work runs outside ADR 0090's model, where a failed job becomes `BridgeError::TaskFailed`.

## Problem

- `crates/torchsnap-app/src/windows/launcher/mod.rs` (around lines 458-462): `cx.background_spawn(async move { backend.execute(&source, &id, slot) })`; `CoreLauncher::execute` calls `self.host.execute(…)` synchronously (`adapters/launcher.rs`, around 87-97). Around 848-860: `background_spawn` around `backend.icon_bytes(..)` and `icons::decode_icon`. `windows/welcome/model.rs` (around 151 and 173) does the same for login item calls.
- `crates/torchsnap-app/tests/architecture.rs` (around 327-345) forbids `crate::bridge` in every window file, so `BlockingPool` and `call_blocking` (`bridge/call.rs`, around 48-79) are out of reach.
- GPUI's mac dispatcher runs background runnables in `extern "C" fn trampoline` (Zed `faf8f0b6`, `crates/gpui_apple/src/dispatcher.rs`, around 192-200) with no catch, so a panic aborts.

Read in the code (2026-11-17).

## Impact

- A bug in a native gadget's execute, or a host-side panic on the execute path, kills Torchsnap with the launcher open. On core's pool the same panic is caught and the footer shows the failure. The favicon todo filed in the same review is one concrete panic on the icon path.
- Gadget code runs on two different pools depending on the entry point: shortcuts on core's blocking pool (`host_services.rs`, around 48), launcher actions on GCD threads. Any per-thread assumption in core (tokio context, the thread names of the crash-rule todo) breaks for one of them.
- Models cancel calls by dropping their tasks (ADR 0090); these detached background tasks have no owner.

## Suggested fix

Blocking port calls that can run gadget code or decode untrusted bytes move into a model that holds a `BlockingPool` (a launcher session or launcher model, the way `SettingsModel` and `UpdateModel` do; the welcome's login item goes through `LoginItemModel`, see that todo). Add a source scan to `architecture.rs`: no `background_spawn` in `windows/` outside an allowlist. Record in ADR 0090: every port call that can run gadget or untrusted-input code runs on core's blocking pool, and windows reach threads only through models.

## Test

Launcher test with a mock port whose execute panics: the app context survives and the footer shows "<title> failed: …". Today this cannot be tested under a GPUI test without aborting, which shows the gap.

## Relations

- Relates to: [A gadget's favicon icon URL can crash Torchsnap or read any image on disk](01M7MPXYAVGVN3B5FET7QFHG4F-a-gadgets-favicon-icon-url-can-crash-torchsnap-or-read-any-image-on-disk.md), a concrete panic on this path
- Relates to: [The panic hook reports recovered panics as crashes and overwrites the real one](01M7MPRS6DA7D2819431SX2HSF-the-panic-hook-reports-recovered-panics-as-crashes-and-overwrites-the.md), same thread classes
- Relates to: [Keep a panicking gadget from aborting the whole search and execute pipeline](01KWG1PH0QCDQTARA5JCW7ABYK-keep-a-panicking-gadget-from-aborting-the-whole-search-and-execute.md), the search side of gadget panics
