---
title: "Find the install layout and the app directories on Windows"
kind: feature
component: platform
horizon: someday
origin: discussion
tags: [windows]
---
# Find the install layout and the app directories on Windows

ADR 149 gave the resource lookup two layouts, `InstallLayout::APP_BUNDLE` and `InstallLayout::UNIX_PREFIX` (`crates/torchsnap-platform/src/resources.rs`), and left Windows out on purpose: it gets its own branch when it is supported (ADR 151). ADR 148 put the log, the crash report, the settings and the compile cache in the platform's directories, and records that on a system without a state directory (Windows) `AppDirs::resolve` fails (`crates/torchsnap-base/src/app_dirs.rs`).

## Scope

- A Windows install layout for the resource lookup, so a release build finds the bundled gadgets, the mascot pack and the acknowledgements. The compile helper is found next to the executable on every system (`Program::bundled`).
- A rule for each directory of `AppDirs`: config, data, cache, the log directory and the run directory of ADR 153. Which of the Windows known folders each takes is not decided.
- A Windows branch in `crates/torchsnap-app/src/app/platform.rs`.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
