---
title: "Update global-hotkey to 0.11 and check its new modifier and registration rules on the Mac"
kind: refactor
component: platform
origin: implementation
tags: [dependencies, macos, gpui-rewrite]
---
# Update global-hotkey to 0.11 and check its new modifier and registration rules on the Mac

global-hotkey 0.11 and tray-icon 0.29 are in the workspace (2026-12-26). The
macOS code was not compiled or run when they landed, so what is left is the
check on the Mac.

## To check on the Mac

- The workspace builds and its tests pass, with `macos/hotkeys_tests.rs` and
  `macos/tray.rs`.
- A shortcut opens the launcher, and each further press opens or closes it
  again. 0.11 drops a press that no release came before.
- A changed shortcut registers again and the old one stops working.
- A shortcut with a media key.
- A shortcut another app holds. Since 0.10 the registration is exclusive: an
  app that holds the combination exclusively makes it fail, and Settings says
  "the shortcut is already registered". An app with a shared registration
  does not block it and gets no key press while Torchsnap holds it. Both
  statements come from the crate's source and upstream pull request 229, and
  `CHANGELOG.md` repeats them.
- The tray icon shows, and its menu and click work.

## Done when

The points above were tried on the Mac.
