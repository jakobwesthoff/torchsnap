---
title: "Check the dependency rules for the Linux target as well"
kind: improvement
component: project
origin: review
tags: [testing, linux]
---
# Check the dependency rules for the Linux target as well

The architecture test resolves the crate graph only for the targets in `SHIPPED_TARGETS`, and that list names `aarch64-apple-darwin` alone (`crates/torchsnap-architecture/tests/architecture/dependencies.rs:19`). Torchsnap ships for Linux too (ADR 70), so a crate that only Linux pulls in is never checked against the layer rules. Found in the ADR consolidation review of 2026-12-15.

## Problem

`resolve_graph` runs `cargo metadata --filter-platform <target>` for each entry of `SHIPPED_TARGETS`, and the loop at `dependencies.rs:519` checks each graph. Linux-only dependencies, such as those of the platform crate's `linux/` implementations, do not appear in the macOS graph.

## Suggested fix

Add `x86_64-unknown-linux-gnu` to `SHIPPED_TARGETS` and update its doc comment, then fix or allow what the new graph reports. The comment's reason for resolving per target (GPUI pulls `tauri-winrt-notification` on Windows, which Torchsnap does not build for) stays true.

ADR 0033, Consequences, still calls `aarch64-apple-darwin` "the one shipped target"; correct that line with this change. `tools/draw-crates` has a `TARGET` of its own with a comment that refers to `SHIPPED_TARGETS`. The picture may stay on one target, but the comment has to say so.
