---
title: "Trigger gadget shortcuts on Linux through a command-line option"
kind: feature
component: platform
status: blocked
origin: discussion
tags: [linux]
---
# Trigger gadget shortcuts on Linux through a command-line option

The first Linux release registers no global shortcut in the app: the user defines a keyboard shortcut in the desktop that runs `torchsnap`, and a second start toggles the launcher. Gadget shortcuts need the same path. Today the only gadget in the bundle that declares one is the built-in clipboard history ("Open Clipboard History", id `open-clipboard`, gadget `clipboard-manager`, default `CmdOrCtrl+Shift+V`, in `crates/torchsnap-builtin-gadgets/src/clipboard/mod.rs`); the WASM gadgets declare none. Decided with Jakob on 2026-12-10.

## Proposal

- The desktop shortcut runs `torchsnap --shortcut <gadget-id>/<shortcut-id>`, for example `torchsnap --shortcut clipboard-manager/open-clipboard`. Both ids exist already (the gadget id and `GadgetShortcut::id`), so no new names are needed.
- The second start forwards its arguments through the single-instance socket as every start does. `route` in `crates/torchsnap-app/src/single_instance.rs` gets a fourth outcome next to toggle, `--show-launcher` and paths: `Shortcut { gadget, shortcut }`.
- The app hands it to the gadget host, which takes the path of a key press: `dispatch_shortcut` with `ShortcutTarget::Gadget` in `crates/torchsnap-gadget-host/src/lib.rs` (`handle_shortcut_stamped` with the interaction stamp).
- An unknown or inactive gadget or an unknown shortcut id writes one console line and does nothing else.
- On Linux the gadget's settings page shows, in place of the recorder, the command to copy, worded like the launcher's shortcut explanation on the General page.
- When the GlobalShortcuts portal comes, it replaces these commands with shortcuts registered in the app.

## Decisions

- 2026-12-10, Jakob: this scheme, built together with the Linux clipboard, since before that no gadget shortcut does anything on Linux. Until then the gadget recorders stay hidden on Linux ("Hide the settings rows of features a platform lacks").

## Relations

- Depends on: [Guard the single instance on Linux and forward the launch](01M9FYQ0X8AW8P8DVCND87Z4WS-guard-the-single-instance-on-linux-and-forward-the-launch.md)
- Depends on: [Watch Wayland clipboards natively in the clipboard gadget on Linux](01KPV8Y2MB5HT7SP63DGEY3NHG-watch-wayland-clipboards-natively-in-the-clipboard-gadget-on-linux.md)
- Relates to: [Hide the settings rows of features a platform lacks](01M9GEQ5FB65QZJK92TQW67JE6-hide-the-settings-rows-of-features-a-platform-lacks.md), which hides the gadget recorders until this lands
- Relates to: [Register the global shortcut on Wayland through the GlobalShortcuts portal](01KPV9HWX9RS2HRDBJCVH1YPWP-register-the-global-shortcut-on-wayland-through-the-globalshortcuts.md), which later replaces the commands
