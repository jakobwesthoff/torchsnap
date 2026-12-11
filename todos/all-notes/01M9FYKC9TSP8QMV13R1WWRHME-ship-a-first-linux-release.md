---
title: "Ship a first Linux release"
kind: plan
component: project
origin: discussion
tags: [linux]
---
# Ship a first Linux release

Torchsnap runs on macOS only. On Linux the app compiles and its tests pass (since 2026-11-25), but every platform service answers `PlatformError::Unsupported`. This plan coordinates the work for a first Linux release for a first beta tester. `docs/linux-port/release-gap.md` holds the survey of what is missing, with sizes.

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

1. The test VMs come first, so every later step can be tried on GNOME. The VM is built outside the todo list. Next to it, "Build the GPUI app on Linux" brings the development recipe and the build guide.
2. The small foundations: "Call the platform crate only through its traits from the app" first, so the Linux work adds no `cfg` to the app; then "Put the log, settings and regenerable files in their XDG directories", "Resolve the resource directory and the compile helper in a Linux install layout", and "Guard the single instance on Linux and forward the launch", which also moves the control socket, and "Hide the settings rows of features a platform lacks".
3. The windows and keys: "Draw one title bar for the auxiliary windows on every platform" and "Bind the keys from one table per crate with a key for each system". Then the launcher window: "Make the launcher display work on Linux", with the desktop's keyboard shortcut as the global shortcut. The launcher todo also checks that the Settings and Quit commands, which exist already, work, and that a second start shows the launcher in front.
4. App discovery and the opener: "Discover and launch apps and read their icons from .desktop files on Linux" and "Open links and paths and reveal them in the file manager on Linux".
5. The rest of the must-have list: "Show emoji on Linux, where GPUI draws no COLRv1 glyphs", "Hide the Awake gadget on Linux", "Decide how command confinement works on Linux and Windows" and "Check for updates on Linux and notify with a download link".
6. Packaging last: "Choose and package the Linux app icon" and "Build, bundle and verify a Linux release".
