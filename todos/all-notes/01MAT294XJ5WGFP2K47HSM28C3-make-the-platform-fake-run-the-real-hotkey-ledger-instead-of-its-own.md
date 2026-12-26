---
title: "Make the platform fake run the real hotkey ledger instead of its own rules"
kind: bug
component: platform
origin: review
tags: [cleanup, testing]
---
# Make the platform fake run the real hotkey ledger instead of its own rules

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

The rules of global shortcuts live in `HotkeyLedger` (`crates/torchsnap-platform/src/hotkey_ledger.rs`), which sits behind `HotkeyRegistrar` so that it runs without the OS. The fake (`crates/torchsnap-platform/src/fake/hotkeys.rs`) does not use it. It has a second implementation (`judge_hotkeys`, its own paused branch, its own "recovered" list), and the two differ, so app tests can pass where the Mac behaves differently.

## Rules in which the fake differs

1. **Repeated combination.** The ledger refuses the second binding with the same combination ("the combination is repeated in this registration"). The fake accepts both.
2. **Super and Meta.** The ledger's `same_combination` reads them as one modifier. The fake compares no combinations.
3. **What a refusal belongs to.** `refused_hotkeys` of the fake is keyed by the binding's name, so a key stays refused after its accelerator changed. The OS refuses a combination.
4. **A failed pause.** The ledger is paused even when an unregistration fails, and then returns the error. The fake returns the injected error before it sets `hotkeys_paused`, so it stays unpaused and the next `resume` does nothing.
5. **The operation of a repeated refusal.** A `replace` while paused repeats earlier refusals. The ledger keeps the operation that made them (`Hotkeys::resume` after a resume); the fake stamps all of them `Hotkeys::replace`.
6. **The accepted set while paused.** The ledger holds nothing live. The fake's `FakeState::hotkeys` keeps the set from before the pause; only `live_hotkeys()` answers correctly.

Not modelled at all: a manager that cannot start (every key refused with one shared cause). The same in both: a key refused before keeps its refusal through a paused `replace` while its accelerator is unchanged, `resume` without `pause` does nothing, and the recovered keys are those of the last judgement that now work.

## Proposal

- `FakeState` holds a `HotkeyLedger<FakeRegistrar>`. `replace`, `pause` and `resume` record the call and forward. An injected failure of `pause` is returned after forwarding, so the fake ends up paused. `resume` keeps returning an injected failure without forwarding.
- `FakeRegistrar` is a map from accelerator to reason. The fake refills it from `refused_hotkeys` and the wanted bindings before each `replace` and `resume`, since the tests script refusals by name and clear them between the two. The ledger needs a `registrar_mut` accessor for that. Return `global_hotkey::Error::OsError(std::io::Error::other(reason))`: it is transparent, so the message stays the bare reason that tests compare (`FailedToRegister` would prefix "Unable to register hotkey: ").
- `live_hotkeys()` and the fields the app's tests read (`hotkeys`, `hotkeys_wanted`, `hotkeys_paused`) come from the ledger.
- The ledger is `cfg(any(test, target_os = "macos"))` today. It has no OS calls and `global-hotkey` is a plain dependency, so the `cfg` goes, or follows the fake's feature once that exists. `HotkeyLedger` needs a `Debug` impl for `FakeState`.

About 60 lines fewer net. The fake's own tests of refusal and pause rules in `fake/tests.rs` can go, since `hotkey_ledger_tests.rs` covers them. Keep one test that a scripted refusal reaches the caller.

Watch: tests that relied on two bindings with one combination start to fail, which is the point. `key_source_tests.rs`, `host_services_tests.rs` and `platform_tests.rs` of the app hold the behaviour.

Against it: the fake gains a dependency on the ledger's types, and the registrar needs the name to accelerator mapping.

Effort: small.

## Relations

- Relates to: [Compile the platform fake only where tests use it](01M8MKGTYHZCZV7D5DYNGD2VAS-compile-the-platform-fake-only-where-tests-use-it.md), same files
- Relates to: [Update global-hotkey to 0.11 and check its new modifier and registration rules on the Mac](01M90NZHVPFF2QR1WQ8DT283BR-update-global-hotkey-to-0-11-and-check-its-new-modifier-and.md), which changes the ledger's modifier rule
