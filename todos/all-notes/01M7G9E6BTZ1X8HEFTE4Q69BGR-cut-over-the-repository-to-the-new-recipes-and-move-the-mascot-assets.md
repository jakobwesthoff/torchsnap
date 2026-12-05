---
title: "Cut over the repository to the new recipes and move the mascot assets"
kind: chore
component: project
origin: discussion
tags: [gpui-rewrite, migration]
---
# Cut over the repository to the new recipes and move the mascot assets

The removal of Tauri and the React frontend is merged on the integration branch (T1: fa9fc5d9 removes the React frontend, the TypeScript SDK and the gadget frontends, d8ba646b the Tauri host, 1bad20c6 records ADR 0078; `just fullcycle` runs without bun). What is left of the step is the cutover recipes (R9) and the mascot asset move (X4), which run in their own worktrees. Jakob decided on 2026-11-16 (01:25) that the lead finishes them on the branch without his sign-off. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; its README has the state.

## Scope

- R9 cutover: the new `fullcycle`, `.github/workflows/ci.yml`, `just/{build,release,quality,install,start,maintenance,doctor}.just`, `tools/bench-memory` and `tools/memsnap` paths, `tools/tests/test_build_recipe.py`, `test_build_environment.py`, `test_host_crate_types.py`, `just/assets.just` simplification, the tray icon's tracked home, README sections "Signing macOS builds" and "Releasing". Release builds then use the new bundle recipes of the packaging step. The todos on CI and bench tools (`01KMH1WKMSRENPK98DBKHCQ3CC`, `01M7FY6C0R538EQ7HKJWQB85R2`, `01M7FY6C2YK314CNGEBW34DTYQ`, `01M5N2NGJ9X578SW47AS1NSPHV`) are rewritten to the R9 state when it lands.
- X4 mascot move: `git mv` the mascot WebP files and the two JSON files to `assets/mascot/`, also the time-zone table (generated locally from `zone.tab`, not exported; `just/assets.just` and the README row change), update the path constants in the loader and the resources manifest, run the export tool of `../torchsnap-mascot` with its `--layout assets` flag (X3) and require no diff, ADR 0081 (amends 0057, 0058, 0059; the mascot debug panel is not ported), the "Mascots" section of `CLAUDE.md`. The default of the export flips once the rewrite is on `main`. `01M3HRCNGF3QPW1PF3JF3K1YPJ` (mascot delivery as the roster grows) gets its paths then.
- Before R9 merges the integration branch into `main`: ask Jakob whether the `[profile.dev]` block of `.cargo/config.toml` (`debug = "line-tables-only"`, `opt-level = 1`, `incremental = false`) stays tracked.

## Done when

`just fullcycle` green; fresh clone builds and starts; `rg -i tauri` is accounted for (history, the ignored `[frontend]` manifest tables, ADRs); the release builds a signed DMG with the new recipes.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
