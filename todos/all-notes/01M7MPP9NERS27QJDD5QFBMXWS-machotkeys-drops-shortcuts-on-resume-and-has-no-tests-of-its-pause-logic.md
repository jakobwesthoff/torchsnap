---
title: "MacHotkeys drops shortcuts on resume and has no tests of its pause logic"
kind: bug
component: platform
origin: review
tags: [gpui-rewrite, rewrite-review, macos, testing]
---
# MacHotkeys drops shortcuts on resume and has no tests of its pause logic

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings O2-4 and S4-6, at `542da996`). A `replace` that arrives while hotkeys are paused (a shortcut recording runs in Settings) stores every binding as registered without trying it; `resume` then stops at the first binding the OS refuses, so the rest stay unregistered while Settings says they work. None of this logic has a test, and the fake platform ignores the paused state, so app tests cannot see it either.

## Problem

- `crates/torchsnap-platform/src/macos/hotkeys.rs` (around lines 72-76): while paused, `replace` pushes each accelerator to `registered` and continues, returning no refusals. `resume` (around 106-109) calls `manager.register_all(&registered)`; global-hotkey 0.8.0 (`src/platform_impl/macos/mod.rs`, around 170-175) loops `self.register(*hotkey)?`, returning at the first error (for example `FailedToRegister("Unknown scancode")`). `key_source.rs` (around 58-63) only logs the resume error. Core reports problems from the `replace` return value only (`adapters/host_services.rs`, around 120-125). `pause` unregisters all in one call with the same all-or-nothing behaviour.
- Tests: `hotkeys.rs` has 2 tests (accelerator parsing and `refuse_all`); the e2e instance registers no shortcut (`platform.rs`, around line 59). `crates/torchsnap-platform/src/fake/hotkeys.rs` `replace` (around lines 12-33) overwrites `state.hotkeys` even while `hotkeys_paused`.

Read in the code (2026-11-17).

## Impact

Core re-registers from its own threads whenever a watched setting changes (a gadget enabled through install or the control channel), which can coincide with an open recorder. A refused gadget shortcut then shows no problem in Settings, and every shortcut ordered after it (launcher first, gadgets after, `shortcuts.rs` around line 80) is dead until the next re-registration. A regression such as `replace` registering while paused (a shortcut firing during recording) would pass every test.

## Suggested fix

Put the state logic behind a small trait over the manager (`register`, `unregister`), and keep the paused set as pending bindings. `resume` registers them one by one like `replace` (no early return), drops refused ones from `registered` and reports them back, so core re-registers or Settings shows them. `pause` unregisters per key. The Fake stores a replaced set while paused and reports it live only after resume.

## Test

With a recording manager double: `replace([a]); pause(); replace([b])` registers nothing; `resume()` registers b. `pause(); replace([a, bad, c]); resume()` leaves a and c registered and reports `bad` refused.
