---
title: "Ship a first Linux release"
kind: plan
component: project
origin: discussion
tags: [linux]
---
# Ship a first Linux release

This plan coordinates the work for a first Linux release for a first beta tester. The release is out: the betas from 0.18.0-beta.2 ship an AppImage and a tarball (2026-12-26, Jakob: the beta counts as the first Linux release). What is left are the checks and the improvement named in the steps below; the plan closes with them.

## Goal

A beta tester on Fedora with GNOME on Wayland on x86_64 can install Torchsnap from an AppImage or a tarball, open the launcher with a keyboard shortcut defined in GNOME that runs the app, search and start apps, open links and paths, reach Settings and Quit through launcher commands, see emoji, and be told about new versions. The windows work at scale 1, at scale 2 and at a fractional scale.

## Decisions

- 2026-12-10, Jakob: test desktop is a QEMU/KVM VM on mother with a Fedora Workstation guest (GNOME) installed by kickstart, images on `/data`. KDE and XFCE images follow later.
- 2026-12-10, Jakob: no promise for any distribution, best effort. Development and the first beta tester are on Fedora.
- 2026-12-10, Jakob: Wayland first. X11 gets no work of its own in this release and is tested with XFCE later.
- 2026-12-10, Jakob: no tray in this release. Settings and Quit are launcher commands, and a further start of the app opens the launcher and brings it to the front.
- 2026-12-10, Jakob: package formats are an AppImage plus a tarball of the same layout. Packaging is the last piece of work. The first beta tester may get a hand-assembled tarball earlier.
- 2026-12-10, Jakob: the first Linux release checks for updates and notifies with a download link. It installs nothing.
- 2026-12-10, Jakob: x86_64 first.
- 2026-12-10, Jakob: the Awake gadget is hidden on Linux in this release.
- 2026-12-10, Jakob: this release keeps the macOS wording (Dock, menu bar, Finder). The todos "Decide how labels that name Finder read on Linux" and "Show the macOS-only wording per platform" are no longer part of it.
- 2026-12-10, Jakob: HiDPI is part of the release: scale 2 and a fractional scale are tested in the VM.
- 2026-12-10, Jakob: no in-app global shortcut in this release. The user defines a keyboard shortcut in the desktop that runs the executable, a second start toggles the launcher, and the settings explain the setup in place of the recorder. The GlobalShortcuts portal and layer-shell come after the first Linux test build.

## Steps

The order of work:

1. The test VMs come first, so every later step can be tried on GNOME. The VM is built outside the todo list. The development recipe (`just start`) and the build guide (torchsnap-docs, `start/building-from-source.mdx`) are done.
2. The small foundations are done: the XDG directories, the Linux install layout, the single instance guard with the control socket, and the hidden settings rows of features Linux lacks (`Features` in `crates/torchsnap-platform/src/lib.rs`).
3. The windows and keys: the auxiliary windows draw their own title bar (ADR 67); "Check the drawn title bar on KDE Plasma in a test VM" can run on the KDE image (`bc98241a9`). The keys have their Linux column (ADR 34), tried on the GNOME VM in the launcher, the console and a settings field, with Ctrl in the hints. The launcher window works on GNOME on Wayland (ADR 68): a dialog that Mutter centres and gives the focus, opened and closed by the desktop's keyboard shortcut, with Settings and Quit as launcher commands and the app running on without windows. The user docs for it are written (torchsnap-docs `next`). Two displays are checked; "Check the launcher in Alt-Tab on GNOME" keeps the last check.
4. App discovery and the opener are done: the launcher lists the apps of the `.desktop` files with the icon theme's icons and starts them through `gio launch`, gadgets open links and paths and reveal them in the file manager, and the System Settings gadget lists and opens GNOME's settings panes. Bringing an already running app to the front when the launcher starts it remains ("Bring an already running app to the front when the launcher starts it on Linux").
5. The rest of the must-have list: the emoji font ships (ADR 65) and the running app draws emoji in colour at scale 1, and "Show emoji on Linux, where GPUI draws no COLRv1 glyphs" keeps the check at scale 2. Hiding the Awake gadget (ADR 69), the update notice with a download link (ADR 25) and gadget programs on Linux (ADR 21) are done.
6. Packaging is done: the Linux icon, the bundle, the AppImage and the tarball, and the feed entry (ADR 70).
