---
title: "Update global-hotkey to 0.11 and check its new modifier and registration rules on the Mac"
kind: refactor
component: platform
origin: implementation
tags: [dependencies, macos, gpui-rewrite]
---
# Update global-hotkey to 0.11 and check its new modifier and registration rules on the Mac

The dependency check of 2026-12-04 kept global-hotkey at 0.8.0 (newest 0.11.0). Jakob asked for a todo for every kept-back update that is possible but needs work (asqr round 197).

## What changes in 0.9 to 0.11

- Since 0.9, `META` is the primary modifier and `HotKey::new` turns `SUPER` into `META` (it used to be the other way round). The hotkey ledger's SUPER/META handling (`crates/torchsnap-platform/src/hotkey_ledger.rs:68`) and its tests (`crates/torchsnap-platform/src/hotkey_ledger_tests.rs:97`, `crates/torchsnap-ui/src/keys_tests.rs:120,132`) follow the old rule.
- Since 0.10, macOS registers hotkeys exclusively and returns `AlreadyRegistered` when another app holds the combination. A shortcut another app already uses then fails to register; the Settings page's report of a taken shortcut has to show that case.
- `HotKey` has a new public `repeat` field (`crates/torchsnap-platform/src/hotkey_ledger_tests.rs:449`).

The code edits are small; the behaviour change is user-visible and can only be checked on macOS.

## Findings of the 2026-12-09 dependency survey

Applied in a throwaway worktree and checked with `cargo check` on Linux only. The macOS code (`crates/torchsnap-platform/src/macos/hotkeys.rs`, the real `GlobalHotKeyManager` calls) is cfg-gated and was not compiled.

- One compile error, in a test: `HotKey` has a new public `repeat` field and `HotKey::new_with_repeat`, so the `HotKey` literal at `crates/torchsnap-platform/src/hotkey_ledger_tests.rs:449` fails with E0063.
- Two deprecation warnings, and clippy runs with `-D warnings`: `Modifiers::SUPER` is deprecated since 0.9 (`keyboard-types` 0.7 to 0.8, `META` is the primary Super variant). Uses are `hotkey_ledger.rs:68` and `hotkey_ledger_tests.rs:97`; other uses of `SUPER` to move are `crates/torchsnap-platform/src/macos/hotkeys_tests.rs:13,16`, `crates/torchsnap-ui/src/keys_tests.rs:120,132` and `crates/torchsnap-gadget-host/src/tests.rs:1287`.
- macOS (0.10): registration is now exclusive and returns `Error::AlreadyRegistered` where it used to succeed silently, so a hotkey another app holds now fails to register. The ledger must report that to the user. The removed `Error` variants `UnrecognizedHotKeyCode`, `EmptyHotKeyToken` and `UnexpectedHotKeyFormat` are not named in our code.
- Manifests that pin `global-hotkey = "0.8"`: `torchsnap-platform`, `torchsnap-gadget-services`, `torchsnap-gadget-host` and the dev-dependencies of `torchsnap-ui`.

## Done when

global-hotkey 0.11 in the root workspace, the ledger's modifier rule matching the crate's, a taken shortcut reported as the Settings page expects, tried on the Mac (register, re-register after a change, a shortcut held by another app), all gates green, licence checked.
