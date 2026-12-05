---
title: "Check that just doctor lists every tool the full cycle calls"
kind: chore
component: project
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Check that just doctor lists every tool the full cycle calls

Left over from the review todo "Install cargo-about in the setup that just fullcycle needs", closed by rw-tooling on 2026-11-17 (gpui-rewrite db19edb2), which made `just install` install cargo-about and `just doctor` check its pinned version but did not build the guard the todo suggested: a test that every external command a recipe of `just fullcycle` calls is listed in `just doctor`, so a new tool cannot make a fresh checkout fail at the last step again.

The same agent also dropped the guard "every file under `tools/` is referenced somewhere" from the todo about the dead `tools/verify-bundle-plist`, as noisy: twelve or more tools have one or two references only, mostly in comments or ADRs. That one is not worth building.

## Suggested approach

Parse the recipes `just fullcycle` depends on (`just --dump --dump-format json` gives the recipe graph and bodies), collect the first word of each command line that is not a `just` recipe or a shell builtin, and compare with the tool list in the doctor recipe. A test in `tools/tests/`.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
