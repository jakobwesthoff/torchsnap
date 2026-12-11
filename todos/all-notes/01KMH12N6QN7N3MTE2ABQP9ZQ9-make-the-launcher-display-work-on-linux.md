---
title: "Make the launcher display work on Linux"
kind: improvement
component: platform
tags: [linux]
---
# Make the launcher display work on Linux

On GNOME on Wayland the launcher works since 2026-12-11 (ADR 83): it opens as a `WindowKind::Dialog` window without a parent (`DialogOverlay` in `crates/torchsnap-platform/src/linux/overlay.rs`), which Mutter centres and gives the focus, and it closes on focus loss. What remains is the user docs, two checks that the VM could not do, and the warnings the auxiliary windows log on Linux.

## Decisions

- 2026-12-10, Jakob: Wayland first, X11 gets no work of its own in the first Linux release and is tested with XFCE in step 2.
- 2026-12-10, Jakob: the first Linux release has no tray. Settings and Quit are launcher commands, and a further start of the app opens the launcher and brings it to the front.
- 2026-12-10, Jakob: the global shortcut in this release is a keyboard shortcut the user defines in the desktop, running `torchsnap`. A second start without arguments toggles the launcher. No in-app shortcut ("Register the global shortcut on Wayland through the GlobalShortcuts portal" is parked).
- 2026-12-10, Jakob: accepted on GNOME and named in the user docs: GNOME chooses the position, so the placement of ADR 0011 (the card at a quarter of the work area, on the monitor under the cursor) does not hold there; the launcher shows in Alt-Tab while it is open; it probably does not cover a full-screen app. Jakob expects GNOME to centre it on the active monitor; the VM checks below confirm or refute it.
- 2026-12-10, Jakob: layer-shell for KDE Plasma and the other compositors that offer it comes after the first Linux test build, in "Show the launcher through layer-shell where the compositor offers it", after an architecture discussion.

## Checked in the GNOME VM

GNOME Shell 51 on Fedora 45, one 1920x1080 display, 2026-12-11, with a debug build started as `docs/linux-port/vm.md` describes and the shortcut Super+Space running it:

- The window is centred horizontally; the card's top lies at y 320 with a notice row and at y 340 without (scale 1). Card and shadow show on the transparent window, nothing around it.
- Typed text lands in the search field, also when Text Editor had the focus before. Unlike the expectation in the decisions, the launcher also covers a full-screen Text Editor and takes the focus from it; after the launcher closes, the editor is still full screen and has the focus again.
- Opening another window closes the launcher; the process keeps running. Closing Settings, the last window, keeps it running too.
- The shortcut toggles the launcher. With no process running, the first press starts the app without a window and the second opens the launcher.
- A click on the "Settings" row opens Settings; "Quit Torchsnap" ends the process.
- At scale 2 and 1.5 the launcher is sharp and sized in logical pixels. GNOME's top bar is 32 logical pixels at scale 1, 1.5 and 2 (`TOP_BAR_HEIGHT`).

## What remains

- **User docs** (torchsnap-docs, branch `next`): the GNOME limits of the decisions above, and how to set up the shortcut in Settings > Keyboard > Custom Shortcuts with the command `torchsnap`. GNOME binds Super+Space to switching the input source by default, and a custom binding of it fails until that one is removed.
- **Two displays.** The VM has one output (`virtio-vga` in `tools/linux-vm/vm`), so the refit was not tried: the first fit takes the tallest display, and the registry places the dialog again when the window's display has a lower work area (`refit_when_the_display_shrinks` in `crates/torchsnap-app/src/shell/registry.rs`, tested only through `refit_panel`). Also open: on which monitor Mutter centres the dialog.
- **Alt-Tab.** Whether the dialog shows in Alt-Tab was not checked: `vm key alt+tab` releases the keys after the 100 ms QEMU holds them by default, before a screenshot can show the switcher.
- **Warnings.** `AuxiliaryWindow` is the unsupported one on Linux, so each titled window logs "`AuxiliaryWindow::set_collection_behavior` is not supported" and the same for `set_close_enabled` (`prepare_auxiliary` and `set_close_enabled` in `crates/torchsnap-app/src/shell/present.rs`).

## Done when

- The user docs name the GNOME limits and how to set up the shortcut.
- The launcher on two displays is checked and recorded here or in the docs.
- The auxiliary windows open on Linux without a warning.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
