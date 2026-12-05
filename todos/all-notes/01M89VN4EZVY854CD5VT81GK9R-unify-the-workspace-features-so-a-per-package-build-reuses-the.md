---
title: "Unify the workspace features so a per-package build reuses the workspace build"
kind: chore
component: project
origin: discussion
tags: [tooling, dependencies, gpui-rewrite]
---
# Unify the workspace features so a per-package build reuses the workspace build

`cargo test -p <package>` resolves the features of that package alone, so after a `cargo test --workspace` build it compiles large parts of the graph again: 163 crates for torchsnap-app, 82 for torchsnap-caps, 46 for torchsnap-install. Measured on 2026-11-25 at eedb3c8cb with the machine otherwise idle: one pass of `cargo test -p` over every package after a workspace build wrote 12.85 GB to the SSD, of which about 11.2 GB was this rebuild and 1.63 GB the tests themselves. The same rebuild happens whenever the `-p` set changes between two builds in one worktree: an agent's red/green runs after the lead's `--workspace` gates, or `-p a` after `-p a -p b`.

## Approach

A workspace-hack crate maintained by `cargo-hakari` makes every workspace member depend on one crate that enables the union of the features the workspace uses, so a build of any subset resolves the same features as the whole workspace and reuses its artifacts. Start with a spike that measures before anything is adopted:

1. Check the licence of `cargo-hakari` and what it pulls in (it is a developer tool, installed with `cargo install`, not a dependency the app ships; the generated workspace-hack crate only names dependencies the workspace already has).
2. In a worktree, generate the workspace-hack crate for the root workspace (and decide whether the gadgets workspace needs one too: its default target is `wasm32-wasip2`, and its host builds run with `--target <host>`).
3. Measure with `plans/tools/measure-test-writes.sh` from the GPUI rewrite logbook (or the same steps by hand): a `--workspace` test build, then `cargo test -p <package>` per package; count the "Compiling" lines and the GB written, before and after.
4. Check what it costs elsewhere: build time of a single-crate check, the release build (`just bundle-smoke`), and whether features that should stay off for a crate (test-support features enabled only by dev-dependencies) leak into its normal build. `hakari` has settings for that; a feature that turns on test-only code in a production build is a finding, not an accepted cost.
5. If the spike shows the rebuild gone without such leaks, adopt it: the crate, its check in the gates (`cargo hakari generate --diff` and `cargo hakari manage-deps --dry-run`, or the equivalent), the docs in `docs/development.md`, and an ADR for the decision.

## Done when

The spike's numbers are written down, and either the workspace-hack crate is in with its gate and ADR, or the reason not to adopt it is recorded.
