---
title: "Replace the release-profile clippy pass with a pass that shares the debug build"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling, performance]
---
# Replace the release-profile clippy pass with a pass that shares the debug build

`just lint` checks the whole dependency graph a second time in the release profile (153 s cold on the Linux machine) so that clippy sees code under `#[cfg(not(debug_assertions))]`. Two places in the workspace have such code. If those two used `cfg!(debug_assertions)` in an `if`, both branches would compile in every profile and the release pass would have nothing left that a debug pass cannot see.

## Finding

- `just/workspace.just`, `lint-workspace-release`: `cargo clippy --workspace --release -- -D warnings`, part of `lint-workspace` and so of `fullcycle`.
- `docs/development.md` ("Lints") gives its two purposes: code and imports under `#[cfg(debug_assertions)]` or its negation ("Three places in the workspace have such code": `torchsnap-gadget-services/src/gadget_source/discovery.rs`, `torchsnap-platform/src/macos/resources.rs` and its tests), and linting the libraries without the test features that `--all-targets` turns on. It names the price: "It checks the whole dependency graph in the release profile, the first time on a machine cold (153 s on that Linux machine)", and allows gates to skip it when no changed file names `debug_assertions`.
- The sites today (`rg debug_assertions crates gadgets`):
  - `crates/torchsnap-platform/src/macos/resources.rs` lines 19 and 26: two definitions of `checkout_root()`, the release one returns `None`.
  - `crates/torchsnap-gadget-services/src/gadget_source/discovery.rs`: a block that adds the repository's `gadgets/` as a source root.
  - `crates/torchsnap-platform/src/macos/resources_tests.rs` line 154: `#[cfg(not(debug_assertions))] #[test] fn a_release_build_has_no_checkout_place`. No recipe runs tests in the release profile, so this test never runs.
  - Every other use is already `cfg!(debug_assertions)` as an expression (`torchsnap-app/src/log.rs`, `file_log.rs`, `torchsnap-base/src/console/collector.rs`), which compiles both sides in both profiles.
- The gate-savings todo `01M8AF42Z9NQCB0A08BPD0290C` records the workaround (skip the pass by the diff) for the Linux and the Mac gate scripts, each with its own rule to maintain.

## Why it is worth less than it costs

The release profile is a second build universe: its check artifacts for gpui, wasmtime and the rest share nothing with the debug ones, in time and in disk. It is kept for two attributes and for the "no test features" view of the libraries. The second purpose does not need the release profile: `cargo clippy --workspace -- -D warnings` in the debug profile lints the same libraries and binaries without dev-dependencies' features, and it shares its dependency artifacts with `just bundle-smoke`, which builds the debug binary anyway.

## Proposal

1. Write the two sites as `if cfg!(debug_assertions) { ... }`. Both branches then type-check and lint in every build.
2. Change `lint-workspace-release` to the debug profile (and rename it, for example `lint-workspace-plain`): libraries and binaries, no test targets, no test features.
3. Delete `a_release_build_has_no_checkout_place`, which no run executes, and the skip rule for the release lint in the gate scripts and in `docs/development.md`.

What would be lost: with `#[cfg]` the release binary provably holds no trace of the developer-only code; with `cfg!` the optimiser removes the dead branch, including the `CARGO_MANIFEST_DIR` string, but that is the optimiser's doing. `tools/verify-bundle --check-paths` already fails a release bundle that contains a path of the build machine, so a leak would stop the release. If that is not enough for `resources.rs` (its comment says "the binary carries no path of the machine that built it"), keep the attribute there and accept that the one-line `None` function is only compiled by `just bundle`.

Also lost: clippy lints that fire only on release-profile code paths. With no `#[cfg(not(debug_assertions))]` code left there are none.

## Effort and risk

Small. Two code sites (product code, behaviour unchanged), one recipe, one docs paragraph, `tools/tests/test_cutover_recipes.py::ReleaseLintTest`. Check with `strings` on a release binary that the checkout path is gone, and that `verify-bundle --check-paths` still passes.

## To assess

- Is the guarantee by attribute wanted for the checkout path, or is the bundle's path check the guard?
- Does the plain debug clippy pass really reuse the artifacts `bundle-smoke` builds (same features, same profile)? Measure once: cold `just lint` plus `just bundle-smoke` before and after.

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. `discovery.rs:72` uses `env!("CARGO_MANIFEST_DIR")`; with `cfg!` the string stays until the optimiser drops it, the same as `resources.rs`. Keep the attribute on `resources.rs` if the path guarantee should not rest on the optimiser, as the todo offers; `verify-bundle --check-paths` guards the release either way.
