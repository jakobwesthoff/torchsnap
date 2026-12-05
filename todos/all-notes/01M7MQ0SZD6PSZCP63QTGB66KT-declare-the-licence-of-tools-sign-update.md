---
title: "Declare the licence of tools/sign-update"
kind: chore
component: project
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, dependencies]
---
# Declare the licence of tools/sign-update

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S3-4, at `542da996`). `torchsnap-sign-update` has no `license` field, although `docs/development.md` says a new crate in the workspaces declares its licence.

## Scope

`cargo metadata --offline --locked --format-version 1` lists `torchsnap-sign-update 0.1.0` with license and license_file None; it is the only licence-less package of 917, and the other four workspace crates say MPL-2.0. The crate is not shipped, so cargo-about is unaffected, but a licence audit over the whole workspace (cargo-deny, `cargo about --workspace`) fails on it.

## Done when

`tools/sign-update/Cargo.toml` has `license = "MPL-2.0"`, and a test (in `crates/torchsnap-app/tests/architecture.rs` or tools/tests) asserts that every workspace package in `cargo metadata` has a non-empty licence.
