---
title: "Rebuild the just recipes as a few generic recipes that compose by dependencies"
kind: refactor
component: project
status: needs-discussion
impact: high
horizon: next
origin: request
tags: [tooling, simplification, gpui-rewrite]
---
# Rebuild the just recipes as a few generic recipes that compose by dependencies

The Justfile has grown to 77 public recipes in 15 files under `just/` (2026-12-04). Jakob's view (chat, 2026-12-04): many of them are very specific tasks or intermediate scripts that grew during development, where a few generic recipes that combine would serve better. He wants this done before the release.

## The example that started it

To hand out a signed beta DMG, the lead proposed a `beta-dmg` recipe. Jakob's point: what we want is "a DMG" and "a signed DMG". `just dmg` exists (`just/dmg.just`); a recipe that builds a signed DMG should depend on it and then sign, instead of a new special-purpose recipe. Today the signing and notarizing of the DMG live only inside `release-build` (`just/release.just:394-401`), which refuses to run anywhere but on `main` equal to `origin/main` (`just/release.just:144-148`), while the app's signing and notarizing are their own recipes (`sign-bundle`, `notarize-app` in `just/sign.just`).

## The work

1. Inventory every recipe: what it does, who calls it (other recipes, `fullcycle`, CI, docs, tools/tests), whether it is a building block, a composition, or a leftover of one piece of work.
2. Propose a set of generic recipes whose dependencies express the order (for example bundle → signed bundle → notarized bundle → DMG → signed DMG → notarized DMG), with `release-build` reduced to its checks plus those recipes.
3. Find the recipes that should be scripts in `tools/` or nothing at all, and the ones that only one past task used.
4. Discuss the proposal with Jakob, then rebuild, keeping `just doctor`, the docs (README, `docs/development.md`) and the recipe tests in `tools/tests/` in step.

## Relations

- Relates to: [Drop just check from fullcycle, since the builds and lints after it compile the same](01M8MKT87E0RFKFFPS0RYVWH2S-drop-just-check-from-fullcycle-since-the-builds-and-lints-after-it.md)
- Relates to: [Replace the release-profile clippy pass with a pass that shares the debug build](01M8MK7G032REYY6MHD2GC2REH-replace-the-release-profile-clippy-pass-with-a-pass-that-shares-the.md)
- Relates to: [Drop the shell-command walker that checks just doctor against everything fullcycle calls](01M8MK41EEX8XDJEZM8NWZDWVJ-drop-the-shell-command-walker-that-checks-just-doctor-against.md)
