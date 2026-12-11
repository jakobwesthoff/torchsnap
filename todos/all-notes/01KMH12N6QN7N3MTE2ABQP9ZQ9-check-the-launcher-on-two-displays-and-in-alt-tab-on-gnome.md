---
title: "Check the launcher on two displays and in Alt-Tab on GNOME"
kind: chore
component: platform
origin: discussion
tags: [linux, testing]
---
# Check the launcher on two displays and in Alt-Tab on GNOME

On GNOME on Wayland the launcher works since 2026-12-11 (ADR 83): it opens as a `WindowKind::Dialog` window without a parent (`DialogOverlay` in `crates/torchsnap-platform/src/linux/overlay.rs`), which Mutter centres and gives the focus, and it closes on focus loss. The GNOME checks of 2026-12-11 (one display, scale 1, 1.5 and 2, a full-screen app below, the shortcut, Settings and Quit) passed, and the user docs name the limits and the shortcut setup (torchsnap-docs, branch `next`, `start/linux.mdx`). Two checks were left that the VM could not do.

## Decisions

- 2026-12-10, Jakob: GNOME chooses the position, so the placement of ADR 0011 (the card at a quarter of the work area, on the monitor under the cursor) does not hold there. This is named in the user docs.
- 2026-12-11, Jakob: place the launcher on X11 and give it client decorations on Linux (ADR 0088).
- 2026-12-10, Jakob: layer-shell for KDE Plasma and the other compositors that offer it comes after the first Linux test build, in "Show the launcher through layer-shell where the compositor offers it".

## Checks

- **Two displays.** The VM has one output (`virtio-vga` in `tools/linux-vm/vm`), so the refit was not tried: the first fit takes the tallest display, and the registry places the dialog again when the window's display has a lower work area (`refit_when_the_display_shrinks` in `crates/torchsnap-app/src/shell/registry.rs`, tested only through `refit_panel`). Also open: on which monitor Mutter centres the dialog. The docs say only that GNOME picks the screen.
- **Alt-Tab.** Whether the dialog shows in Alt-Tab was not checked: `vm key alt+tab` releases the keys after the 100 ms QEMU holds them by default, before a screenshot can show the switcher. `keydown` and `keyup` of the VM tool (`552e8a9ba`) hold keys now.

## Done when

The launcher on two displays and in Alt-Tab is checked and the result recorded in the user docs where it differs from what they say.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
