---
title: "Write the log file below the XDG state directory on Linux"
kind: bug
component: backend
origin: discussion
tags: [logging, linux]
---
# Write the log file below the XDG state directory on Linux

`AppDirs` sets the log directory to `~/Library/Logs/Torchsnap` on every operating system (`crates/torchsnap-base/src/app_dirs.rs`, `log_dir: home_dir.join("Library/Logs/Torchsnap")`), so a Linux start would write its log into a `Library` folder in the home directory. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`).

## Problem

Read in the code on 2026-12-10, not run on Linux.

## Impact

A Linux user finds the log in a macOS-style path, and the Developer settings page shows that path.

## Suggested fix

Use `$XDG_STATE_HOME`, falling back to `~/.local/state`, with a `torchsnap` folder below it. Fix the doc comment at the top of `crates/torchsnap-app/src/file_log.rs`, which names the macOS path. `paths.rs` of the same crate (around lines 117 to 120) already treats `/Library/` as foreign. The regression test asks `AppDirs` for the Linux log directory and fails on the macOS path.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
