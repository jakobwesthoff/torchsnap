---
title: "Check the repository cutover on a fresh clone, a signed DMG and CI"
kind: chore
component: project
status: blocked
origin: discussion
tags: [gpui-rewrite, migration]
---
# Check the repository cutover on a fresh clone, a signed DMG and CI

The removal of Tauri and the React frontend (T1), the recipe cutover (R9) and the mascot move into `assets/mascot/` (X4) are on the integration branch. R9 is `174e830a`, `76d62dac`, `f96bfa56`, `246ac753` and `9c6e317a`, X4 is `bbf79ea0`. `just fullcycle` ends in `just bundle-smoke`, and the README sections on setup, building, signing and releasing describe the new recipes. What is left needs a person or a runner, and Jakob's timing. The logbook with the state is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`.

## Remaining

- A fresh clone starts: `just start` (the build part passed on 2026-11-17: a cold clone of 2299f1bb ran `just doctor`, `just install` and `just fullcycle` with exit 0, 17 min 50 s with 4 jobs; log in the rewrite logbook, `plans/fresh-clone-check-2026-11-17.md`). Two wording nits it found: `just install` prints "Bang data: done (0 lines)" because `bang.json` is one minified line (`just/bangs.just` line 20 counts lines), and the README says `just install` "makes the tray icon" although the icon is tracked and reported "up to date".
- A release builds a signed and notarized DMG with the new recipes (`just release-build <version>`).
- CI runs for the first time on a runner (`.github/workflows/ci.yml`), including its Metal toolchain step, which downloads the component only when `xcrun metal` fails. Nothing of the workflow has run on a runner yet.

## Done when

The checks above passed, and `rg -i tauri` is accounted for (history, the ignored `[frontend]` manifest tables, ADRs).

## Decisions

- 2026-11-16, Jakob: the `[profile.dev]` block of `.cargo/config.toml` stays tracked.
- 2026-11-17, Jakob (asqr 01M7MNTJ7JJGAFGSMY1KR35S8R): `gpui-rewrite` merges into `main` only when the rewrite is ready for release, so `main` can still ship a 0.16.x fix until then. No push and no draft PR for a first CI run yet. A trial run of the signed and notarized DMG comes before the release, not on release day, but not soon either: the rewrite is far from that point.

## Relations

- Blocked by: Jakob's go for the first CI run and the signed DMG trial, both later in the release preparation
- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
