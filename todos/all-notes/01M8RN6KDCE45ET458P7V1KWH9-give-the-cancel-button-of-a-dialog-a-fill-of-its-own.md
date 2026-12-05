---
title: "Give the cancel button of a dialog a fill of its own"
kind: improvement
component: ui
status: needs-discussion
horizon: next
origin: request
tags: [ux, gpui-rewrite]
---
# Give the cancel button of a dialog a fill of its own

Jakob, 2026-12-01, on the Mac: the Dismiss button of the overlay dialog in the settings (the install review when a file cannot be installed) is completely clear and shows a background only on hover. It should be a button with the default background.

## Today (read 2026-12-01)

- The install review modal draws its cancel button ("Cancel", or "Dismiss" when there is nothing to confirm) as `ButtonKind::Quiet` (`crates/torchsnap-app/src/windows/settings/install/modal.rs`, ~line 110). Quiet: no fill until the pointer is on it (`crates/torchsnap-ui/src/controls/button.rs`, ~line 170).
- Every dialog does the same with its cancel: the kit's dialog (`gadgets/ui-kit/src/components/controls.rs`, ~line 368, used by the launcher's confirmation) and the host's `ConfirmButton` (`crates/torchsnap-ui/src/controls/confirm_button.rs`, ~line 157). References: `settings-install-review-command-limits-*`, `launcher-view-confirm-*`, `launcher-row-confirm-*`.
- The kit's default kind is `Outline` ("an action with a border, the plain button").

## To decide

Whether only the install modal's cancel changes, or every dialog's cancel (kit dialog, `ConfirmButton`, install modal), and which kind it becomes: `Outline` (the default) or a filled neutral step.

## Decisions

- Jakob, 2026-12-01 (chat): the Dismiss button should have a default background, not be clear until hover.
