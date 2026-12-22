---
title: "Give the core crates a shortcut type without system libraries"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
---
# Give the core crates a shortcut type without system libraries

`torchsnap-gadget-services` uses `global_hotkey::hotkey::HotKey` as its type
for a keyboard shortcut. The crate `global-hotkey` also registers shortcuts
with the system, so the core crates pull in system libraries for a type that
is only a key and its modifiers. Found on 2026-12-22 while the clipboard
libraries were taken out of the core crates.

## Problem

`crates/torchsnap-gadget-services/src/host_api/shortcuts.rs` re-exports
`HotKey` as `Shortcut`. With `global-hotkey` 0.8.0 come `objc2-app-kit` on
macOS and `x11rb` on Linux (`cargo tree -p global-hotkey --target all`,
2026-12-22). ADR 33 wants system frameworks to come in through
`torchsnap-platform` and the app only. The architecture test does not see
this case, as it bans `objc2*` for the core family as a direct dependency
only.

## Decisions

- 2026-12-22, Jakob: the core crates should not pull in system libraries. For
  the clipboard types the core crates get types of their own, and the
  adapters of the app convert. For the shortcut type the possible solutions
  are discussed with Jakob before one is built.

## Relations

- Relates to: [Update global-hotkey to 0.11 and check its new modifier and registration rules on the Mac](01M90NZHVPFF2QR1WQ8DT283BR-update-global-hotkey-to-0-11-and-check-its-new-modifier-and.md)
