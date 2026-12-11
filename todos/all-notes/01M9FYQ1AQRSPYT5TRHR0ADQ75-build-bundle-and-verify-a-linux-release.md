---
title: "Build, bundle and verify a Linux release"
kind: feature
component: project
origin: discussion
tags: [linux]
---
# Build, bundle and verify a Linux release

macOS has a release path: `just bundle`, signing, notarization, the DMG, `release-build` and `release-publish`, all `[macos]` recipes (`just/macos.just`, `just/release.just`), and a feed `release.json` with one platform, `darwin-aarch64` (`tools/release-feed`). Linux has none of it. This todo is the packaging of the first Linux release and the last piece of work of the plan. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`, section 3).

## Decisions

- 2026-12-10, Jakob: the formats are an AppImage plus a tarball of the same layout. The first beta tester may get a hand-assembled tarball before this todo is done.
- 2026-12-10, Jakob: x86_64 first.
- 2026-12-10, Jakob: no promise for any distribution.
- 2026-12-11, Jakob (asqr 01M9JFY9G8): the release is built locally on mother in a container, and the local release step signs the feed entry as on macOS. CI may later build the artifact only. Keep the container setup able to run on a Mac in an emergency (podman or Docker there); not a priority, but it should steer choices such as the base image and the tool downloads.
- 2026-12-11, Jakob: the build container is Debian 12 (glibc 2.36). First check that GPUI and the workspace build there; if not, discuss again. Check that the result runs as it should on Fedora (the GNOME VM).
- 2026-12-11, Jakob: the AppImage bundles no system libraries, only Torchsnap's own files. The libraries the binary needs (`ldd`) are listed on the docs install page.
- 2026-12-11, Jakob: the AppImage is built with `appimagetool` of the AppImage project, at a pinned version with a checked hash, in the build container.
- 2026-12-11, Jakob: the app id is `app.torchsnap`: the desktop file `app.torchsnap.desktop`, the Wayland app id and the X11 `WM_CLASS`, as the macOS bundle id.
- 2026-12-11, Jakob: the tarball carries `install.sh` and `uninstall.sh`, which install into `~/.local` in the ADR 78 layout with the desktop file, the icon and the MIME type, without root. The AppImage does not register itself in the first release; the docs install page names Gear Lever and AppImageLauncher.
- 2026-12-11, Jakob: no hand-assembled beta tarball; the first tarball comes from the new recipe. The rebuild of the just recipes is discussed first (a soft order, not a blocker).
- 2026-12-11, Jakob: the docs get a section on building Torchsnap from source, for Linux in particular, where users may compile it themselves.
- 2026-12-11, Jakob (asqr 01M9JRG190): the Linux release files are built on a Linux machine in the container (`release-build-linux`), staged with their version, commit and checksums, and copied to the Mac, whose `release-build` checks them and writes one feed with both platforms; nothing is public before both platforms' files exist. The README gets a short, general section on this order, not one about a particular machine. A build in a container on the Mac may replace it later.
- 2026-12-11, Jakob: the updater key signs the AppImage inside the container; only `release-build-linux` mounts the release file and the key, read-only, and `tools/with-release-env` hands the password to the signing command only.
- 2026-12-11, Jakob: asset names carry no version: `Torchsnap-x86_64.AppImage`, `Torchsnap-x86_64.tar.gz`.
- 2026-12-11, Jakob: the Noto Color Emoji licence goes into `ACKNOWLEDGEMENTS.txt` on every platform.
- 2026-12-11, Jakob: accepted in the build container: appimagetool 1.9.x (MIT), the type2-runtime (MIT; statically links libfuse3 under LGPL-2.1, squashfuse and zstd, and ships inside every AppImage as a separate program; gets a `THIRD-PARTY-NOTICES` entry with a link to its source), `jq`, `file` and `desktop-file-utils`. Every download is pinned by version and checked by SHA-256.

## Goal

A recipe that builds the release binary and assembles the Linux layout, from it the AppImage and the tarball, a `verify-bundle` variant, and the feed entry for Linux.

## Scope

- The layout of ADR 78: the executable and the `torchsnap-helper-compile` helper in `bin/`, the resource directory `share/torchsnap/` with the names the files have in `Contents/Resources`. In it the same resource list as the macOS manifest without `.icns` and `Assets.car`; next to it a `.desktop` file, the icon from the icon todo, a MIME XML for the `.torchsnap` file type.
- A Linux list of the required files, the counterpart of `packaging/macos/required-resources.txt`, for the Linux `verify-bundle`. `REQUIRED_RESOURCES` in `crates/torchsnap-platform/src/resource_name.rs` stays the list of the macOS bundle (decided 2026-12-10).
- The recipes have their Linux seams: `just/linux.just` holds a `[linux] bundle-smoke` placeholder that `fullcycle` runs and that only prints a skip; the Linux bundle replaces its body. `bundle-resources` (`just/bundle.just`) stages the gadgets, the mascot pack and the licence texts for every platform; the Linux `bundle` is to depend on it as the macOS one does. The planned chain is `[linux] bundle`, `appimage` and `tarball` on `bundle`, and `update-archive` on `appimage`, with the same names as on macOS, since an unmarked recipe that depends on a `[macos]` one breaks the justfile on Linux.
- `tools/verify-bundle` and `tools/bundle-app` build Mach-O stubs in their tests. They need Linux variants.
- The build container is `packaging/linux/Containerfile` (Debian 12, glibc 2.36). The release binary and the compile helper built there unchanged on 2026-12-11: `torchsnap` links `libxkbcommon`, `libxkbcommon-x11`, `libxcb`, `libgcc_s`, `libm` and `libc` and needs at most `GLIBC_2.35`; Wayland, GPU and fontconfig libraries are not linked and are likely loaded at run time. On 2026-12-11 that build ran in the Fedora GNOME VM like the development build (launcher, search, app launch, emoji, settings) and failed to load no library. Still to do in the container: the `--remap-path-prefix` flags of the macOS bundle and the `bundle-resources` steps.
- A signed `linux-x86_64` entry in the feed written by `tools/release-feed`: the AppImage of the version and its minisign signature with the update key. macOS and Linux release in lockstep, every version for both. The client reads the entry and links to the version's release page (ADR 86); a feed without the entry is no update on Linux.
- The licences: `THIRD-PARTY-NOTICES` and the Noto Color Emoji notice (OFL-1.1) travel with the package, and the Linux target must add no crate outside the accepted licences.
- The glibc a release links against is set by the build machine.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
