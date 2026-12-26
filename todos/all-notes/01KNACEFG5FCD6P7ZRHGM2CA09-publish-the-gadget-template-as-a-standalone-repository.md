---
title: "Publish the gadget template as a standalone repository"
kind: feature
component: gadgets
status: blocked
---
# Publish the gadget template as a standalone repository

Gadget authors outside this repository need a template they can start from without cloning the monorepo. The in-tree starting point exists: `gadgets/com-example-template/` is a complete gadget (Rust crate, `manifest.toml`, SQL migrations, a settings page declared in the manifest, its `tpl:` prefix in `Gadget::PREFIXES` and, since step R3, a task that shows the async pattern with a timer) that the gadget guide tells authors to copy. A copy builds in any directory: the template carries its own `.cargo/config.toml` with the `wasm32-wasip2` target and the release profile, and a copy takes the SDK by git at the Torchsnap release tag, which a comment in its `Cargo.toml` names in place of the `path` the repository uses. An author still copies it out of the monorepo and edits the two SDK lines. What remains is a template repository that stands alone.

Until 1.0 every new minor of the two WIT packages (0.17.0 on 2026-12-26) refuses the gadgets built for the minor before. A standalone template published now would break with each of them, so it waits for the 1.0.0 packages and their additive-only promise.

## Context

The template reflects patterns proven in a real migration: the calculator gadget's WASM conversion (`gadgets/app-torchsnap-calculator/`) is done and serves that role. The official template is written in Rust and is a project of its own, not a member of a cargo workspace.

The template keeps `path` inside the repository because a git dependency there does not work: with the git line in `gadgets/com-example-template/Cargo.toml` and a `[patch."https://github.com/jakobwesthoff/torchsnap"]` in `gadgets/Cargo.toml` pointing at `gadget-sdk`, builds against the committed lockfile passed, but every re-resolution loaded the git source: `cargo update`, `cargo add` to the template and the version bump of the SDK crates at an API minor. Tried on 2026-12-08, when all three failed because the tag did not exist yet.

## Proposal

The standalone template should include:

- the crate as `gadgets/com-example-template/` has it: plain `cargo build --release`, its own `.cargo/config.toml`, the SDK as a dependency from outside the repository,
- `just` recipes for build, bundle and dev, modelled on `build-gadget` and `bundle-gadget` in `just/gadgets.just`. They call `cargo torchsnap build`, which stamps the manifest's `api`, and `cargo torchsnap bundle`, which also writes the `.torchsnap` archive (`tools/cargo-torchsnap`),
- the SDK's `testing` feature as a dev-dependency, as `gadgets/com-example-template/Cargo.toml` has it, so the template's tests run natively.

## Open questions

- The SDK comes by git at the release tag until 1.0 and from crates.io with 1.0 (the crates.io list is in the 1.0 todo below). Whether the standalone repository waits for crates.io or starts with the git dependency.
- Whether `gadgets/com-example-template/` stays as the source of truth and the standalone repository is generated from it, or the other way round.

## Relations

- Depends on: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
