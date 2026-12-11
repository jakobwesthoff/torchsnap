---
title: "System gadget root shadows Dev root in a debug binary that has a resource directory"
kind: bug
component: gadget-host
status: needs-discussion
impact: low
---
# System gadget root shadows Dev root in a debug binary that has a resource directory

When a debug binary finds a resource directory with a `gadgets/` folder, a bundled gadget loads from the staged archive (System root) instead of the live source under `gadgets/<id>/` (Dev root). Edits to the dev copy then seem to have no effect. The loader logs a collision warning, but the outcome is the opposite of what a developer iterating on a bundled gadget wants. The precedence for debug builds is undecided.

## Problem

Read in the code on 2026-11-16, not run; unchanged on 2026-11-20. `enumerate_search_roots` in `crates/torchsnap-gadget-services/src/gadget_source/discovery.rs` returns the roots in the order System, Dev, User, and `load_wasm_gadgets` in `crates/torchsnap-gadget-host/src/gadget_loader.rs` lets the first root that registers a gadget id win. The module comment and a test state this.

The System root exists only when the platform has a resource directory with a `gadgets/` folder (`gadget_resource_dir` in `crates/torchsnap-app/src/adapters/core.rs`). `ResourceLookup::resource_dir` (`crates/torchsnap-platform/src/resources.rs`) returns the directory `TORCHSNAP_RESOURCE_DIR` names, or the resource directory of the install: `Contents/Resources` when the binary sits in `Contents/MacOS`, `share/torchsnap` when it sits in `bin/`. The checkout fallback of that type serves `resolve`, not `resource_dir`.

So the problem does not occur under `just start` (`cargo run --package torchsnap-app --bin torchsnap`): no resource directory, no System root, and the Dev root loads from `gadgets/`. It occurs when a debug binary runs inside a bundle, such as the one `just bundle-smoke` assembles into `target/bundle-smoke/`, or when `TORCHSNAP_RESOURCE_DIR` points at a directory with `gadgets/`. There `calculator` and the other gadgets of `gadgets/bundled.toml` come from the staged archives in `target/bundled-gadgets/`, however stale.

## Impact

A confusing development loop in that setup only: stale bundled code wins over the working tree until the staged archive is rebuilt. No release impact, since a release build has no Dev root.

## Options

1. Order Dev before System in debug builds (a reorder under `cfg(debug_assertions)` in `enumerate_search_roots`).
2. Leave the order and accept it: the setup is rare, and `just stage-bundled-gadgets` refreshes the archives. Document it in `docs/development.md` next to `TORCHSNAP_RESOURCE_DIR`.

## Open questions

- Which precedence a debug binary in a bundle should have.
- Two entries of one root that declare the same gadget id: the winner depends on `read_dir` order, which is filesystem-dependent (`scan_gadget_entries` in `crates/torchsnap-gadget-services/src/gadget_source/discovery.rs`). The loader's id check (`loaded_ids`) skips the second entry with a warning, so the outcome is a warning plus an arbitrary winner. Decide whether to sort the entries.
