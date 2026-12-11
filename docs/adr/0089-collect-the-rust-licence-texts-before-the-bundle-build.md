# 89. Collect the Rust licence texts before the bundle build

Date: 2026-12-11

## Status

Accepted

Amends [42. Ship the Rust crates' licence texts with cargo-about](0042-ship-the-rust-crates-licence-texts-with-cargo-about.md)

## Context

ADR 42 ran `tools/generate-licences` after the builds of `just bundle`
and `just bundle-smoke`, offline, on the cargo registry the builds had
filled. The just recipes were rebuilt so that each recipe names what it
needs as dependencies, and just runs dependencies before the recipe's
body. The resources a bundle takes besides the binary (staged gadgets,
mascot pack, licence texts, acknowledgements) became one private recipe,
`bundle-resources`, which `bundle` and `bundle-smoke` list as their
dependency. So the licence texts are collected before the build.

## Decision

- `stage-rust-licences` runs before the bundle build, as part of
  `bundle-resources`.
- It runs `cargo fetch --locked` for the root workspace and for
  `gadgets/` first, so the offline cargo-about runs find every crate
  without a build having filled the registry. The fetch takes every
  platform's crates, which cargo-about reads before it filters by target.
- Everything else of ADR 42 stays.

## Consequences

- A crate with a licence outside the allow-list stops the bundle before
  the release build instead of after it.
- On a cold cargo registry the fetch downloads the crates before the
  build would; on a warm one it is a no-op.
