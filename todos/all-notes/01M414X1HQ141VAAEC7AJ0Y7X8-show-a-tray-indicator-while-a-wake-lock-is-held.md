---
title: "Show a tray indicator while a wake lock is held"
kind: feature
component: platform
horizon: someday
origin: discussion
tags: [ux, macos]
---
# Show a tray indicator while a wake lock is held

Show in the tray icon that Torchsnap is keeping the Mac awake. The user
liked the idea on 2026-10-03 but kept it out of the first native
keep-awake version (`docs/research/native-keep-awake.md`, section 9,
compartment C9). It depends on the `power` host service, which does not
exist yet.

## Revisit when

The `power` host service proposed in `docs/research/native-keep-awake.md`
(section 7.3) exists.

## Today

- The tray is the platform's `Tray` trait (`crates/torchsnap-platform/src/lib.rs`, macOS implementation in `crates/torchsnap-platform/src/macos/tray.rs`). `crates/torchsnap-app/src/tray.rs` owns the menu content and builds it once with the template image `assets/tray-icon/tray-icon-template.png`.
- `Tray::show(icon_png, menu)` replaces any earlier icon and menu, and `set_label` and `set_visible` change single items. The app uses the setters for the "Check for Updates..." label, for the visibility of "Developer Tools..." and, at quit, to hide every menu item (`deactivate`). No code swaps the icon after the first `show`, so an indicator is a second `show` with another template image, or a new setter on the trait.

## Discussed shape

The indicator follows the host's wake-lock table, not the awake gadget:
it is on while any gadget holds a lock through the `power` interface
proposed in the research doc (section 7.3), so a lock taken by another
gadget lights it up too.

Scope options discussed, none chosen:

- Icon only: a second template image, for example the torch with a dot,
  swapped in while the lock table is non-empty.
- Icon plus a tooltip or disabled menu line naming the holder and the
  end time.
- Icon, line and a "Stop keeping awake" menu item. The host then ends
  gadget-held locks on its own, which the awake gadget's status has to
  cope with.

Vorssaint, a reference tool in the research, has a menu bar icon with a
selectable symbol and tint and an optional countdown.
