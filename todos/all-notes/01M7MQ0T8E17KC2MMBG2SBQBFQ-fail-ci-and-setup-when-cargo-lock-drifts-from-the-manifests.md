---
title: "Fail CI and setup when Cargo.lock drifts from the manifests"
kind: chore
component: project
origin: review
tags: [gpui-rewrite, rewrite-review, ci, dependencies]
---
# Fail CI and setup when Cargo.lock drifts from the manifests

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S3-7, at `542da996`). The `fullcycle` CI job never uses `--locked`, so a `Cargo.toml` change committed without its `Cargo.lock` change passes CI. Only the `portable` job passes `--locked`.

## Scope

`ci.yml` runs `just install`, which runs `cargo fetch --manifest-path Cargo.toml` and the same for `gadgets/Cargo.toml` without `--locked` (`just/install.just`, around lines 17-18), then `just fullcycle` (`cargo check/clippy/test --workspace` without `--locked`). Cargo silently rewrites the lock on the runner. The comment in `release.just` `release-check-version` ("`--locked` builds in CI would see a different tree") holds only for `portable`. The shipped graph is what cargo-about licence-checks and `cargo audit` reads, so CI then checks a different graph than the committed lock, and `portable` fails with a confusing message on the same push.

## Done when

`install-crates` uses `cargo fetch --locked` for both workspaces, so drift fails at `just install`, in CI and locally. Check: push a version bump in a `Cargo.toml` without the lock update; the job fails at `just install`.
