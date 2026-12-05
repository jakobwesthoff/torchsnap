---
title: "Build the test fixture wasm files the same in every worktree"
kind: chore
component: project
impact: low
origin: implementation
tags: [gpui-rewrite, testing, tooling]
---
# Build the test fixture wasm files the same in every worktree

Found on 2026-11-22 in the u5rest analysis (logbook `plans/u5rest-fixtures-8c509fb1.log`). The committed fixture modules under `crates/torchsnap-gadget-runtime/tests/fixtures/*/*.wasm` are rebuilt by `just build-test-fixtures` (`just/gadgets.just`). When the recipe runs in a checkout at another absolute path, every fixture that links `gadget-sdk` comes out different, so each rebuild in a worktree shows all SDK fixtures as changed in `git status` and in review.

## Problem

Each fixture is a crate outside any workspace that depends on `gadgets/gadget-sdk` by path. Cargo derives `-C metadata` from the package id, and the package id of a path dependency holds its absolute path. The metadata changes the crate disambiguators and the `.llvm.<hash>` suffixes in the wasm name section, so the bytes differ although the code is the same. Read from the log of the u5rest run (2026-11-22); the build output there names `.../torchsnap-rw-u5rest/gadgets/gadget-sdk`. Seen again on 2026-11-24 (logbook `plans/rw-u7-check-afb49ca6.log`, "git status after builds"): a rebuild in a detached worktree under a scratchpad path changed eight committed fixtures, while the same rebuild in the worktree that built them left `git status` clean.

## Impact

A diff of the fixtures is noise in every worktree, and a reviewer cannot tell a real fixture change from a path change. Lead gates that check "fixtures are up to date" would fail in a worktree.

## Suggested fix

One of:

- Build the fixtures from one fixed path, for example in a copy staged under a fixed directory, so the package id never varies.
- Strip the name section (`wasm-tools strip`) from the fixtures that need none. The u5rest analysis found two tests that need it (its item C11; not re-checked), so those two keep it and stay path-dependent, or they get their own recipe with the fixed path.
- Pass `--remap-path-prefix` and a fixed `-C metadata`; check first that cargo accepts a fixed metadata for a path dependency without name clashes.

Measure the candidates by building one SDK fixture in two worktrees and comparing the bytes.

## Done when

Building the fixtures in two checkouts at different paths gives byte-identical files, pinned by a check in `just fullcycle` or a documented manual check.
