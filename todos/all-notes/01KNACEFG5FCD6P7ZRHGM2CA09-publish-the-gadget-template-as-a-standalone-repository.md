---
title: "Publish the gadget template as a standalone repository"
kind: feature
component: gadgets
status: blocked
---
# Publish the gadget template as a standalone repository

Gadget authors outside this repository need a template they can start from without cloning the monorepo. The in-tree starting point exists: `gadgets/template/` is a complete gadget (Rust crate, `manifest.toml`, SQL migrations, a settings page declared in the manifest, its `tpl:` prefix in `Gadget::PREFIXES` and, since step R3, a task that shows the async pattern with a timer) that the gadget guide tells authors to copy. It cannot be used from outside the monorepo: its crate depends on `../gadget-sdk` by path, the SDK in turn on the model crate `../gadget-ui` by path, and it builds with the `gadgets/` workspace's `.cargo/config.toml`. What remains is turning it into a template repository that stands alone.

Until step U7 of the gadget API plan no gadget from outside the repository needs to keep running (Q31): every 0.x minor of the two WIT packages breaks built gadgets and is rebuilt in lockstep inside the repository. A standalone template published before U7 would break with each of those minors, so it waits for U7's 1.0.0 packages and their additive-only promise.

## Context

The template reflects patterns proven in a real migration: the calculator gadget's WASM conversion (`gadgets/calculator/`) is done and serves that role. The official template targets Rust as the primary language (strategy doc §7.1). Strategy doc references: §8.5 milestone 7, §7.1 (gadget author build pipeline), §8.4 (no cargo workspace; gadgets are standalone projects). The strategy doc's §7.2 (TypeScript SDK package) is obsolete since the TypeScript SDK was deleted.

## Proposal

The standalone template should include:

- a Rust crate that builds with plain `cargo build --release`, with the `wasm32-wasip2` target set in its own `.cargo/config.toml` as in `gadgets/`,
- `just` recipes for build, package and dev (the monorepo's `build-gadget` and `package-gadget` recipes in `just/gadgets.just` are the model, including `cargo torchsnap build` (`tools/gadget-tool`), which stamps the manifest's `api`),
- a packaging script that produces the final `.torchsnap` zip,
- the SDK's `testing` feature as a dev-dependency, as `gadgets/template/Cargo.toml` has it, so the template's tests run natively.

## Open questions

- Where the WIT, the Rust SDK crate and the model crate `torchsnap-gadget-ui` come from for an outside author (published crates, git dependencies or a vendored copy), as the path dependencies do not work outside the monorepo.
- Whether `gadgets/template/` stays as the source of truth and the standalone repository is generated from it, or the other way round.

## Relations

- Depends on: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
