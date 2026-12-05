---
title: "Test every MacWindow method on the real AppKit window"
kind: chore
component: platform
origin: review
tags: [gpui-rewrite, rewrite-review, macos, testing]
---
# Test every MacWindow method on the real AppKit window

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-7, at `542da996`). The only test of `MacWindow` asserts three effects of `prepare_panel`; the rest of the window code, which the launcher's Spaces and full-screen behaviour depends on, has no test, and the fake only records calls.

## Scope

`crates/torchsnap-platform/tests/panel.rs` (around lines 44-62), a harness-less main on the real main thread, asserts `animationBehavior`, `hasShadow` and `hidesOnDeactivate`. Untested in `crates/torchsnap-platform/src/macos/window.rs` (around lines 70-163): the three hidden standard buttons in `prepare_panel`, `set_frame`, `set_collection_behavior` (MoveToActiveSpace, FullScreenPrimary), `set_close_enabled`, `show_without_activation`, `set_regular_activation`, `deactivate_app` and its `respondsToSelector` guard, `screens()`/`to_rect()`/`display_id`, and the two error paths of `ns_window` (non-AppKit handle, view without a window). `fake/window.rs` has no tests. A dropped MoveToActiveSpace (launcher opens on the wrong Space), a `set_frame` in the wrong coordinate space or reappearing traffic lights would pass every test.

## Done when

`tests/panel.rs` checks each method on its unshown window, each check failing when its line in `window.rs` is removed: buttons hidden, collection behaviour contains both flags, `set_frame` then `frame()` round-trips, `set_close_enabled(false)` disables the close button, `set_regular_activation(true/false)` sets the activation policy, `ns_window` errors for a non-AppKit handle and a detached view. No window is shown on screen.
