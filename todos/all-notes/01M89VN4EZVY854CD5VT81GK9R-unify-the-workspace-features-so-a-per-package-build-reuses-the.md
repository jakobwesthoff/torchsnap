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

## Spike results (2026-11-25)

Measured on branch `rw-hakari` (base `bc9feb4c`) with cargo-hakari 0.9.39, the machine otherwise idle, `CARGO_BUILD_JOBS=4`. Branch commits: `edb9cfbd0` variant A (hakari's default settings), `5dfcb4d88` variant B (A plus `final-excludes`), `c08bd4cc6` (`license = "MPL-2.0"` on the hack crate, which `cargo-about` in `just bundle-smoke` requires). The branch was deleted afterwards; this section keeps what it showed.

Licence: cargo-hakari 0.9.39 is MIT OR Apache-2.0; its 164 resolved packages are all permissive (`r-efi` adds an LGPL option beside MIT and Apache-2.0 and is UEFI-only). It is a tool installed with `cargo install`; nothing of it ships. The hack crate names only dependencies the workspace already has.

What was generated: `crates/torchsnap-workspace-hack`, `.config/hakari.toml` with `platforms = ["aarch64-apple-darwin"]`, and a dependency line in each of the other 24 members (`manage-deps`).

**Variant A leaks test-only features into production.** With default settings hakari unions the features of builds with and without dev-dependencies, and every member depends on the hack as a normal dependency. `cargo tree -p torchsnap-app --edges normal` then shows `test-support` on `gpui` (plus `proptest`), `gpui_platform`, `gpui_apple`, `gpui_macos`, `collections` and `http_client`, and `test-util` on `tokio`, none of which the production tree had before. Variant B excludes exactly these seven crates (`final-excludes`; the git crates need `{ name, git = "https://github.com/zed-industries/zed", rev }`) and the production tree has none of them. B still adds non-test features to the app's tree (`hyper` and `hyper-util` `server` with the new crate `httpdate`, `proc-macro2` `span-locations`, `serde_json` `unbounded_depth`, `tracing` `log`, `bytes` `serde`, `digest` features, `winnow` and `toml_*` features); binary size was not measured.

Compiling lines / GB written for `cargo test --locked --no-fail-fast -p <package>` over all 25 root packages after a `cargo test --workspace --no-run` (before = the state of `eedb3c8cb`):

| package | before | A pass 1 | A pass 2 | B pass 1 | B pass 2 |
| --- | --- | --- | --- | --- | --- |
| torchsnap-core | 168 / 0.40 | 0 / 0.01 | 0 / 0.01 | 0 / 0.01 | 0 / 0.01 |
| torchsnap-app | 163 / 4.69 | 7 / 3.71 | 0 / 0.30 | 16 / 3.79 | 0 / 0.30 |
| torchsnap-ui | 125 / 0.26 | 1 / 0.20 | 0 / 0.00 | 3 / 0.22 | 0 / 0.00 |
| torchsnap-caps | 82 / 0.22 | 6 / 0.13 | 0 / 0.02 | 24 / 0.34 | 0 / 0.01 |
| torchsnap-gadget-runtime | 45 / 1.49 | 5 / 0.92 | 0 / 0.49 | 8 / 0.99 | 0 / 0.50 |
| torchsnap-base | 28 / 0.01 | 0 / 0.00 | 0 / 0.00 | 24 / 0.87 | 0 / 0.00 |
| all 25 packages | 916 / 11.17 | 89 / 6.58 | 40 / 1.47 | 195 / 8.65 | 40 / 1.46 |

- The steady state (a second pass) needs no rebuild in either variant, and needed none before either: the second pass at `eedb3c8cb` without a hack compiled nothing and wrote 1.63 GB, which is the tests themselves. Cargo keeps the artifacts of every feature set it built in a target directory, so a per-package feature set costs its rebuild once per worktree.
- B cuts the first pass from 916 to 195 Compiling lines and from 11.17 to 8.65 GB. The rest comes from the excluded crates, which each package resolves on its own (`tokio` with `hyper`, `reqwest`, `tower`, and the objc2 stack). Most of the GB left is linking test binaries (torchsnap-app 3.7 GB for its 13 integration test binaries), which no feature setting changes.
- The `--workspace` test build after switching is cold once: A 255 Compiling, 307 s, 9.13 GB; B 25 Compiling, 175 s, 4.75 GB.
- A leaf crate's first `cargo clippy -p torchsnap-base` in a fresh worktree checks 166 (A) or 203 (B) crates instead of 51: 15 s and 0.30 to 0.37 GB instead of 3 s and 0.03 GB. A repeat takes 1 s. `cargo test -p torchsnap-base --lib` is unchanged.
- `just bundle-smoke` passes with B once the hack crate has a `license` field (warm 19 s, 0.53 GB).
- Gate: `cargo hakari verify` exits 1 in B (excluded crates are not unified by design); `cargo hakari generate --diff` and `cargo hakari manage-deps --dry-run` exit 0 and would be the check.
- `cargo test -p torchsnap-architecture` fails `dependencies::the_core_family_depends_only_downwards` and `dependencies::crates_depend_only_in_the_allowed_direction` with the hack crate present; adoption needs a change to those rules.
- The excluded crates have to follow every new dev-dependency feature by hand; `cargo tree -p torchsnap-app --edges normal` shows a leak.
- Gadgets workspace: no hack generated. One full per-package pass there costs at most 1.7 GB, 77 Compiling lines, at most 32 in one package; its tests build for the host while the gadgets build for `wasm32-wasip2`.
- Not measured: excluding only the GPUI family and not `tokio` (which would leave `tokio` `test-util` in the production build).
