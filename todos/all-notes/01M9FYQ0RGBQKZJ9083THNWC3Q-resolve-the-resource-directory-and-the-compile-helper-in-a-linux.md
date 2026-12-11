---
title: "Resolve the resource directory and the compile helper in a Linux install layout"
kind: feature
component: platform
status: needs-discussion
origin: discussion
---
# Resolve the resource directory and the compile helper in a Linux install layout

On Linux, `Resources::resource_dir` returns `None` (`crates/torchsnap-platform/src/unsupported/resources.rs`) and a release build has no checkout to fall back to, so the bundled gadgets, the mascot pack and the licence files are not found. The compile helper is looked up next to the executable by `Helper::bundled` (`crates/torchsnap-base/src/helper/program.rs`), from `current_exe()` alone. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`). The AppImage and the tarball of the first Linux release share one layout, which this todo defines.

## Goal

A Linux install layout and the lookup that goes with it: where the resource directory lies relative to the executable, where the helper lies, and how a debug build outside an install still finds the checkout. The macOS lookup (`Contents/Resources`, `TORCHSNAP_RESOURCE_DIR`, the debug checkout) is the model.

## Proposal

- The resource directory is `../share/torchsnap` relative to the executable's directory, accepted when it is a directory. Inside an AppImage `/proc/self/exe` points into the mounted image, so no `$APPDIR` is needed (standard AppImage behaviour, not tried yet).
- The helper needs no change: `locate` in `crates/torchsnap-base/src/helper/program.rs` finds it next to the executable.
- The macOS lookup (`crates/torchsnap-platform/src/macos/resources.rs`) differs only in how it derives the bundle directory. One shared implementation with a per-system bundle directory, not a second copy. `REQUIRED_RESOURCES` (`resource_name.rs`) names `icon.icns` and `Assets.car`, which are macOS only, so the check needs a list per system.
- A test that installs a fake layout in a temporary directory and resolves the resources and the helper from it.

## Decisions

- 2026-12-10, Jakob: `bin/` plus `share/torchsnap/`, resolved relative to the executable, for AppImage, tarball and later distro packages.
- 2026-12-10, Jakob: before implementing, he reviews how it is structured, so the lookup does not turn into many `cfg` branches.

## Open questions

- Whether the first AppImage build finds the resources in extract-and-run mode too.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
