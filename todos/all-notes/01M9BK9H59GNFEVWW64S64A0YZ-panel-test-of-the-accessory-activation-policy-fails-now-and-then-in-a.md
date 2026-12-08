---
title: "Panel test of the Accessory activation policy fails now and then in a GUI session"
kind: bug
component: platform
origin: incident
tags: [testing, macos]
---
# Panel test of the Accessory activation policy fails now and then in a GUI session

On 2026-12-08, Jakob's first `just release-build 0.17.0-beta.5` on the Mac
stopped in its fullcycle: 9521 tests run, 9520 passed, one failed,
`torchsnap-platform::panel set_regular_activation_false_selects_accessory`.
The second run passed. The same test passed the same evening in a
fullcycle started over ssh, and the code under test did not change since
0.17.0-beta.4, whose release build passed.

## Problem

`crates/torchsnap-platform/tests/panel.rs`,
`set_regular_activation_false_selects_accessory`, sets the shared
`NSApplication` to `Prohibited`, calls `MacWindow::set_regular_activation(false)`
(`crates/torchsnap-platform/src/macos/window.rs`, which calls
`setActivationPolicy(Accessory)`) and asserts that `activationPolicy()`
reads back `Accessory`. The panic message of the failed run was not kept.
Not reproduced yet. The guesses to check: the checks of `panel.rs` share one
process and one `NSApplication`, so an earlier check (for example
`set_regular_activation_true_selects_regular` or the deactivation checks)
may leave state behind; or, in a logged-in GUI session (Jakob's terminal),
the window server applies the policy change asynchronously or refuses it
at times, which a session over ssh does not show.

## Impact

A release build can stop on a test that is not related to the change being
released, and has to be run again.

## Suggested fix

Reproduce first: run `cargo nextest run -p torchsnap-platform --test panel`
in a GUI terminal on the Mac many times in a loop, and also the check
alone, and record the panic message. Then fix the cause, for example by
waiting for the policy to settle, by resetting the shared state between
checks, or by moving the check to the manual checks if AppKit gives no
reliable answer.
