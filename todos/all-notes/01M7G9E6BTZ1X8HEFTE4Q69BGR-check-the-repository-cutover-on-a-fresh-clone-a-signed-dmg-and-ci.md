---
title: "Check the repository cutover on a fresh clone, a signed DMG and CI"
kind: chore
component: project
status: blocked
origin: discussion
tags: [gpui-rewrite, migration]
---
# Check the repository cutover on a fresh clone, a signed DMG and CI

The removal of Tauri and the React frontend (T1), the recipe cutover (R9) and the mascot move into `assets/mascot/` (X4) are on the integration branch. R9 is `2793aabb`, `39c8b936`, `34c3015d`, `121cfcce` and `482445fc`, X4 is `3f7f09a8`. `just fullcycle` ends in `just bundle-smoke`, and the README sections on setup, building, signing and releasing describe the new recipes. What is left needs a person or a runner, and Jakob's timing. The logbook with the state is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`.

## Remaining

- A fresh clone starts: `just start` (the build part passed on 2026-11-17: a cold clone of ebcd4e2e ran `just doctor`, `just install` and `just fullcycle` with exit 0, 17 min 50 s with 4 jobs; log in the rewrite logbook, `plans/fresh-clone-check-2026-11-17.md`).
- A release builds a signed and notarized DMG with the new recipes (`just release-build <version>`).
- CI runs for the first time on a runner (`.github/workflows/ci.yml`), including its Metal toolchain step, which downloads the component only when `xcrun metal` fails. Since 2026-12-05 `main` on GitHub is this branch, and the first run of the workflow on this code (run 47511929883, commit `5092a7102`) was still in progress when this todo was checked that day. Read its result, the Metal step in particular, and close this item or fix what failed.

## Done when

The checks above passed, and `rg -i tauri` is accounted for (history, the ignored `[frontend]` manifest tables, ADRs).

## Decisions

- 2026-11-16, Jakob: the `[profile.dev]` block of `.cargo/config.toml` stays tracked.
- 2026-11-17, Jakob (asqr 01M7MNTJ7JJGAFGSMY1KR35S8R): `gpui-rewrite` merges into `main` only when the rewrite is ready for release, so `main` can still ship a 0.16.x fix until then. No push and no draft PR for a first CI run yet. A trial run of the signed and notarized DMG comes before the release, not on release day, but not soon either: the rewrite is far from that point.
- 2026-12-05: `main` on GitHub became this branch (`main` was merged into it first, `5092a7102`), and the version is 0.17.0-beta.3 (`7f0d00ea5`; local tag `v0.17.0-beta.2`; no beta release is published on GitHub yet).

## Relations

- Blocked by: Jakob's go for the signed DMG trial (`just release-build`), later in the release preparation
- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
