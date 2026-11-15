---
title: "Remove Tauri and the React frontend and cut over the repository"
kind: chore
component: project
status: blocked
origin: discussion
tags: [gpui-rewrite, migration, ci]
---
# Remove Tauri and the React frontend and cut over the repository

After parity is signed off the Tauri app, the React frontend and everything that only served them are deleted, and the build, gates, CI and tools are switched to the GPUI workspace. One agent does both parts back to back because the deletion must remove gate recipes in the same commits to keep the gates green. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG (T1, R9, X3, X4), REL (sections 11 and 14), DOCS (sections 1, 2, 5) are the plan files named in the plan todo. Hotfix releases of 0.16.x are built from `main`, never from the rewrite branch.

## Scope

- T1 removal: delete `src-tauri/`, `src/`, the five HTML entries, `vite/`, `vite.config.ts`, `vitest.config.ts`, `tsconfig*.json`, `eslint.config.js`, the host `package.json` and `bun.lock`, `packages/gadget-sdk` (the TypeScript SDK), all six gadget `frontend/` directories and their `[frontend]` tables in the bundled gadgets (the manifest parser keeps accepting and ignoring them), the old `stats`, `clear_history`, `refresh` message handlers, the symlinks and the experiment crate if anything is left. The gadget template keeps a manifest without `[frontend]` and gains a settings-page example; the build-gadget frontend branch and bun go. ADR 0078 "Custom gadget views are out of scope until their UI is designed" (supersedes 0013, 0016 frontend half, 0022, 0028; amends 0021, 0036, 0056). Doc note `gadget-views-removed`. The bun-based gates and install recipes of deleted code go in the same commits; `just fullcycle` is green without bun for the host and the GPUI app runs from a fresh clone (`just install`, `just start`).
- R9 cutover: the new `fullcycle`, `.github/workflows/ci.yml`, `just/{build,release,quality,install,start,maintenance,doctor}.just`, `tools/bench-memory` and `tools/memsnap` paths, `tools/tests/test_build_recipe.py`, `test_build_environment.py`, `test_host_crate_types.py`, `just/assets.just` simplification, the tray icon's tracked home, README sections "Signing macOS builds" and "Releasing". Release builds then use the new bundle recipes of the packaging step.
- X4 mascot move (ledger: runs in this wave, not early): `git mv` the mascot WebP files and the two JSON files to `assets/mascot/`, also `src/derived/timezone-coordinates.json` (generated locally from `zone.tab`, not exported; `just/assets.just` around line 210 and the README row change), update the path constants in the loader and the resources manifest, run the export tool of `../torchsnap-mascot` with its `--layout assets` flag (X3) and require no diff, ADR 0081 (amends 0057, 0058, 0059), the "Mascots" section of `CLAUDE.md`. The default of the export flips once the rewrite is on `main`.
- Linux: the Fedora howto is replaced by a Linux build todo later (kind feature, tag `linux`); not part of this step.

## Done when

`just fullcycle` green; fresh clone builds and starts; no reference to Tauri, Vite or bun remains except history and the ignored manifest tables; `rg -i tauri` is accounted for; the release builds a signed DMG with the new recipes.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Verify parity, accessibility and memory before the GPUI release](01M7G9E68SQ72EDHV9V0TR3BHP-verify-parity-accessibility-and-memory-before-the-gpui-release.md)
