---
title: "Resolve the resource directory and the compile helper in a Linux install layout"
kind: feature
component: platform
origin: discussion
---
# Resolve the resource directory and the compile helper in a Linux install layout

On Linux, `Resources::resource_dir` returns `None` (`crates/torchsnap-platform/src/unsupported/resources.rs`) and a release build has no checkout to fall back to, so the bundled gadgets, the mascot pack and the licence files are not found. The compile helper is looked up next to the executable by `Helper::bundled` (`crates/torchsnap-base/src/helper/program.rs`), from `current_exe()` alone. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`). The AppImage and the tarball of the first Linux release share one layout, which this todo defines.

## Goal

A Linux install layout and the lookup that goes with it: where the resource directory lies relative to the executable, where the helper lies, and how a debug build outside an install still finds the checkout. The macOS lookup (`Contents/Resources`, `TORCHSNAP_RESOURCE_DIR`, the debug checkout) is the model.

## Proposal

- A Linux `Resources` implementation in `crates/torchsnap-platform`.
- A layout such as `bin/` next to `share/torchsnap/`. The survey names this as an example, not a decision.
- A test that installs a fake layout in a temporary directory and resolves the resources and the helper from it.

## Open questions

- The layout itself. It has to work unchanged inside an AppImage and from an unpacked tarball.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
