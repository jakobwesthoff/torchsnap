---
title: "List only the crates a gadget compiles in the gadget licence part"
kind: bug
component: project
impact: low
origin: review
tags: [gpui-rewrite, dependencies, tooling]
---
# List only the crates a gadget compiles in the gadget licence part

Found by the sqlfake review (finding 5, 2026-11-21), pre-existing at `d0a643f4` and also on main as long as the tool is the same. Part 2 of the notices from `tools/generate-licences` (the gadgets) lists `rusqlite`, `libsqlite3-sys`, `toml` and `url`, which no gadget compiles into its wasm. The notices are wrong about what ships.

## Problem

`gadgets/gadget-sdk/Cargo.toml` has the feature `testing = ["dep:rusqlite", "dep:toml", "dep:url", ...]`. Every gadget enables it through its dev-dependency (`torchsnap-gadget-sdk = { path = "../gadget-sdk", features = ["testing"] }`, for example `gadgets/hello-world/Cargo.toml`). `cargo-about` drops dev edges but keeps the features they unified, so the optional crates stay in the graph it reads. `tools/generate-licences` runs `cargo about` once per workspace manifest.

Evidence: `cargo tree --target wasm32-wasip2 -e normal -i rusqlite --workspace` in `gadgets/` prints nothing, and the test `test_sqlite_is_listed_with_the_app_only`, written on the sqlfake branch for `tools/tests/test_generate_licences.py` (it is not in this tree yet), failed with "rusqlite in the gadget part" (logbook `plans/sqlfake-red-licences.log`, 2026-11-21). That test is the guard for the right outcome: SQLite belongs to the app part only.

## Impact

The shipped licence texts name crates the gadgets do not contain. Low: the extra entries are permissive licences, and the app part lists the same crates anyway.

## Suggested fix

A feature-resolved pass without dev edges: resolve the gadgets workspace for the normal edges of the shipped target (`cargo metadata --filter-platform wasm32-wasip2` with the features of the release build, or `cargo tree -e normal`), and give `cargo about` that crate list instead of letting it read the graph itself. Check what `cargo-about` offers for feature selection first (the pinned version is in `packaging/licences/cargo-about-version`). Use that test as the regression test and extend it with `toml` and `url`.
