---
title: "Support Windows"
kind: plan
component: project
horizon: someday
origin: discussion
tags: [windows]
---
# Support Windows

Torchsnap builds for macOS and Linux only (ADR 0078). The library crates are still checked for Windows in CI and by `just check-portable`, but the app does not run there: `crates/torchsnap-platform/src/unsupported/` refuses every call, and the app branches for `cfg(target_os = "macos")` and `cfg(target_os = "linux")` only. The maintainer decided on 2026-12-11 to leave out everything platform-specific for Windows for now, to file what is already known as todos tagged `windows`, and to keep this plan as the entry list for the day Windows support starts. The todos hold what the repository already shows, without research beyond reading it.

## Goal

Torchsnap runs on Windows 10 and 11 with the same launcher, gadgets, settings and update path as on the other two systems, built and tested in CI.

## Steps

The Windows todos are the steps; find them with `search -n "text:<this plan's ulid>"` or `tag:windows`. A sensible order once work starts: the platform services and the app directories first, then the single instance and the launcher display, then key labels, fonts and file-system hygiene, then CI, the gadget runtime checks, packaging and last the update install. Command confinement has to be decided before the `command` capability is offered on Windows.

## Revisit when

When Windows support starts.
