---
title: "Check the repository cutover on a fresh clone, a signed DMG and CI"
kind: chore
component: project
status: needs-discussion
origin: discussion
tags: [gpui-rewrite, migration]
---
# Check the repository cutover on a fresh clone, a signed DMG and CI

The removal of Tauri and the React frontend (T1), the recipe cutover (R9) and the mascot move into `assets/mascot/` (X4) are on the integration branch. R9 is `174e830a`, `76d62dac`, `f96bfa56`, `246ac753` and `9c6e317a`, X4 is `bbf79ea0`. `just fullcycle` ends in `just bundle-smoke`, and the README sections on setup, building, signing and releasing describe the new recipes. What is left needs a person or a runner, and one decision of Jakob's. The logbook with the state is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`.

## Remaining

- A fresh clone builds and starts: clone, `just doctor`, `just install`, `just fullcycle`, `just start`.
- A release builds a signed and notarized DMG with the new recipes (`just release-build <version>`).
- CI runs for the first time on a runner (`.github/workflows/ci.yml`), including its Metal toolchain step, which downloads the component only when `xcrun metal` fails. Nothing of the workflow has run on a runner yet.
- Before the integration branch merges into `main`: decide whether the `[profile.dev]` block of `.cargo/config.toml` (`debug = "line-tables-only"`, `opt-level = 1`, `incremental = false`) stays tracked.

## Done when

The three checks above passed, the `[profile.dev]` question is answered, and `rg -i tauri` is accounted for (history, the ignored `[frontend]` manifest tables, ADRs).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
