---
title: "Give the core crates a shortcut type without system libraries"
kind: refactor
component: gadget-host
horizon: someday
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
`HotKey` as `Shortcut`. With `global-hotkey` 0.11.0 come `objc2-app-kit` on
macOS and `x11rb` on Linux (`cargo tree -p global-hotkey --target all`,
2026-12-26). ADR 33 wants system frameworks to come in through
`torchsnap-platform` and the app only. The architecture test does not see
this case, as it bans `objc2*` for the core family as a direct dependency
only.

## Solutions compared

Worked out and reviewed on 2026-12-22. Line counts are estimates. None of
them changes anything for the user.

1. **The app checks, core compares** (about 50 lines or a little more, the
   favourite of the reviews). A new method of `HostServices` takes a stored
   combination and returns its uniform spelling, or nothing if it is invalid.
   The app uses the parser and `Display` of `HotKey` for it, off the main
   thread and on Linux too. `plan_shortcuts` compares the texts and keeps its
   collision rules. A variant returns `HotKey::id()` instead of the text.
   Every key name of 0.8.0 and 0.11.0 parses back to the same key. The fake
   host in the tests must not grow a parser of its own.
2. **Planning moves to the app** (about 250 lines move). The collision rule
   leaves core, and Settings cannot name an invalid or taken shortcut while
   the main thread does not answer.
3. **A type and parser in core itself** (about 250 lines), also on top of
   `keyboard-types`. Both copy the grammar of `global-hotkey`, 193 spellings
   for 117 keys, and a forgotten one breaks a working shortcut.

On macOS `security-framework` and `core-foundation` stay in core through
`reqwest` with each of them.

## Decisions

- 2026-12-22, Jakob: the shortcut type stays as it is for now, as the change
  gains little more than a stricter rule (ADR 76). A cleaner solution stays an
  option for the future and is built when we find one that needs little code.

## Revisit when

A clean solution with little code turns up, or
`01KPV9HWX9RS2HRDBJCVH1YPWP` (shortcuts through the Wayland portal) changes
this code anyway.

## Relations

- Relates to: [Update global-hotkey to 0.11 and check its new modifier and registration rules on the Mac](01M90NZHVPFF2QR1WQ8DT283BR-update-global-hotkey-to-0-11-and-check-its-new-modifier-and.md)
