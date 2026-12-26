---
title: "Drop the per-window binding parse tests that the keymap's table test already covers"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Drop the per-window binding parse tests that the keymap's table test already covers

The update and settings windows each have a test `the_bindings_parse` that builds the window's key bindings and asserts their count. Building them is the check, since `KeyBinding::new` panics on a keystroke it cannot parse. `keymap_tests.rs` builds the same bindings in `every_binding_of_the_table_parses_on_every_system`, because `keymap::all_bindings` collects every window's table. The per-window copies add a hand-kept count, which fails on every added or removed binding and checks nothing else.

## Finding

- `crates/torchsnap-app/src/windows/update/tests.rs` : `the_bindings_parse` asserts that `keys().bindings(gpui::OperatingSystem::Mac).len()` is 4, with the comment "`KeyBinding::new` panics on a keystroke it cannot parse."
- `crates/torchsnap-app/src/windows/settings/tests.rs`: the same with 2.
- `crates/torchsnap-app/src/keymap.rs`, `all_bindings(os, cx)`: the app and text field keys and those of the launcher, console, settings, welcome and update windows and the modal. `crates/torchsnap-app/src/keymap_tests.rs`, `every_binding_of_the_table_parses_on_every_system`, builds it for macOS and Linux, and `no_two_bindings_share_a_keystroke_and_context_on_any_system` walks it.
- The neighbouring window-contract tests are a different kind and stay: `every_binding_has_a_handler` (each window, with its focus handle, through `shell::testing::assert_bindings_have_handlers`) and `a_closed_window_releases_its_root`.

## Why it is worth less than it costs

A keystroke that does not parse already fails `every_binding_of_the_table_parses_on_every_system`, and the window's `every_binding_has_a_handler` builds the table too. What the two tests add is the count, a second copy of how many bindings the window has.

## Proposal

Delete both `the_bindings_parse` tests.

What would be lost: nothing checked. A window whose keys are dropped from `all_bindings` would lose the parse check from the table test, but its `every_binding_has_a_handler` still builds the bindings.

## Effort and risk

Small: two tests in two files.

## To assess

- Is the count meant as a guard against a binding lost by accident? If so, the handler test could assert the window's actions by name instead, which says which one went missing.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. `every_binding_has_a_handler` exists for update and settings, which is what the deletion relies on.
