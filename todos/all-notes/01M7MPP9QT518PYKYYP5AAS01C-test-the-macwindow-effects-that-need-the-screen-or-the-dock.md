---
title: "Test the MacWindow effects that need the screen or the Dock"
kind: chore
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, rewrite-review, macos, testing]
---
# Test the MacWindow effects that need the screen or the Dock

`crates/torchsnap-platform/tests/panel.rs` checks every `MacWindow` method on unshown AppKit windows: the shadow, animation and deactivation flags, the three hidden buttons, both collection-behaviour flags, the `set_frame` round trip, the close button, the Accessory policy, the two `ns_window` errors, screens, scale and cursor. Removing the matching line from `window.rs` fails the matching check (mutation run on 2026-11-18).

Three effects stay without an unattended check, because each shows something on screen while Jakob may be at the machine.

## What remains

- `set_regular_activation(true)`: the Regular policy puts a Dock icon up. The check `set_regular_activation_true_selects_regular` exists but is manual. With the Regular arm turned into Accessory, every automatic check stays green.
- `show_without_activation`: needs a window ordered front. The check `show_without_activation_orders_front_and_leaves_the_app_inactive` exists but is manual.
- `deactivate_app`: an inactive app has nothing to give up, and activating the app takes focus. The automatic check only proves the call returns and that `deactivate` exists on this macOS. With the call removed, every check stays green.

Run the manual checks by hand, with nothing else in front:

    TORCHSNAP_MANUAL_WINDOW=1 cargo test -p torchsnap-platform --test panel -- --ignored

## Open decision

Whether the Dock icon shown for an instant by the Regular flip is acceptable in an automatic check. If it is, `set_regular_activation_true_selects_regular` moves into the automatic set.
