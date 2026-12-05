---
title: "Install cargo-about in the setup that just fullcycle needs"
kind: chore
component: project
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Install cargo-about in the setup that just fullcycle needs

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S3-6, at `542da996`). `just doctor` files cargo-about under "Release (only `just release-build` and the DMG recipes need these)", but `just fullcycle` ends in `bundle-smoke`, which runs `stage-rust-licences` and needs the pinned cargo-about. README's setup steps never mention `just install-cargo-about`, and `just install` does not run it.

## Scope

`just/doctor.just` (around lines 103-105) label and its check message ("collect … in `just bundle`"). `fullcycle` → `bundle-smoke` → `stage-rust-licences` → `tools/generate-licences` `check_cargo_about`, which fails when cargo-about is missing or has another version. `ci.yml` has an explicit `just install-cargo-about` step; `README.md` (around lines 62-76, "Setting up a fresh checkout") does not. Doctor also does not compare the pinned version (`packaging/licences/cargo-about-version`). A contributor following README step 3 sees `just fullcycle` fail at the very end.

## Done when

`just install` runs `install-cargo-about` (or README step 2 names it), doctor labels cargo-about as needed by `bundle-smoke` in `fullcycle` and compares the pinned version. Optional guard: a tools/tests check that every external command a fullcycle recipe calls is listed in doctor outside its release-only section.
