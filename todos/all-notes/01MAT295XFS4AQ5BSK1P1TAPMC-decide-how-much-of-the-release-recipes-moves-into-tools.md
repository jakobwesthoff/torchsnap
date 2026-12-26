---
title: "Decide how much of the release recipes moves into tools"
kind: refactor
component: project
status: needs-discussion
impact: low
origin: review
tags: [cleanup, tooling]
---
# Decide how much of the release recipes moves into tools

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

`just/release.just` (628 lines) holds the release checks as bash in recipes, with Python inside bash for the version comparison. `tools/lint-shell` does not check recipes (its header says so). The app version is looked up with `cargo metadata | jq` seven times in `release.just`, `macos.just` and `linux.just`. The version pattern appears three times in `release.just` and once more in `tools/release-feed`.

Already in `tools/`: the feed (`release-feed`), signing of the update archive (`sign-update`), notarizing (`notarize`, `check-notarized`), the bundle checks (`verify-bundle`), the credentials (`with-release-env`), the Linux container and the DMG. What is left in the recipes is the order of the steps and the checks of git state, version, CHANGELOG, live feed, gadget API, staged files and the published release.

ADR 0024 decides that releases are made locally by two recipes in `just/release.just`. It gives no reason for keeping the checks inside them, and `docs/releasing.md` only describes the recipes. Moving code into tools that the recipes call changes neither.

## To decide

1. Only share the repeated parts: a `tools/app-version` that the recipes call, and one version check beside the one in `release-feed`. Small, about 20 lines fewer.
2. A Python `tools/release` with `check-version`, `check-tree`, `check-live-feed` and `publish`, each recipe one call. Functions that tests call directly, linted like other code. Roughly 300 lines of recipes become 250 of Python. The tests (`test_release_recipe.py`, 1,379 lines, and `test_release_linux.py`) have to be ported first and kept green.
3. Keep the recipes and teach `lint-shell` to check recipe bodies.

Recommendation: 1. This is the signing and publishing path, a mistake shows at release time, releases are rare and the recipes read from top to bottom. Take 2 when a release check next needs real logic, or when the duration of the recipe tests on the Mac becomes the problem to solve.

Effort: large.

## Relations

- Relates to: [Make the Python tests of tools/ faster and their output quiet](01MAJ9197RPJNESRH0RHP2K6S1-make-the-python-tests-of-tools-faster-and-their-output-quiet.md)
